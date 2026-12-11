import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  enableFixture,
  isEnabledFixture,
  readMode,
  restrictFixture,
} from '../../apps/browser-extension/site-access.ts';

function fixture({ preference, granted = false, accept = true } = {}) {
  const state = { preference, granted, requests: 0, removals: 0 };
  const access = {
    async read() {
      return state.preference;
    },
    async write(mode) {
      state.preference = mode;
    },
    async hasGrant() {
      return state.granted;
    },
    async requestGrant() {
      state.requests += 1;
      if (accept) state.granted = true;
      return accept;
    },
    async removeGrant() {
      state.removals += 1;
      state.granted = false;
      return true;
    },
    serialize(change) {
      return change();
    },
  };
  return { state, access };
}

test('enables only the exact development fixture in the enabled state', () => {
  const url = 'http://127.0.0.1:4174/login';
  assert.equal(isEnabledFixture(url, 'enabled', true), true);
  assert.equal(isEnabledFixture(url, 'enabled', false), false);
  assert.equal(isEnabledFixture(url, 'disabled', true), false);
  assert.equal(isEnabledFixture(url, 'blocked', true), false);
  for (const unsupported of [
    'http://127.0.0.1:4175/login',
    'https://127.0.0.1:4174/login',
    'http://localhost:4174/login',
    'http://127.0.0.1:4174/other',
    'http://user@127.0.0.1:4174/login',
    'blob:http://127.0.0.1:4174/id',
    'garbage',
  ]) {
    assert.equal(
      isEnabledFixture(unsupported, 'enabled', true),
      false,
      unsupported,
    );
  }
});

test('requires both saved consent and current browser permission', async () => {
  for (const [preference, granted, mode] of [
    [undefined, false, 'disabled'],
    [undefined, true, 'disabled'],
    ['garbage', true, 'disabled'],
    ['enabled', false, 'disabled'],
    ['enabled', true, 'enabled'],
    ['blocked', true, 'blocked'],
  ]) {
    assert.equal(await readMode(fixture({ preference, granted }).access), mode);
  }
});

test('requests a grant only after enablement and does not save declined consent', async () => {
  const denied = fixture({ accept: false });
  assert.equal(await enableFixture(denied.access, 'disabled'), false);
  assert.equal(denied.state.requests, 1);
  assert.equal(await readMode(denied.access), 'disabled');

  const allowed = fixture();
  assert.equal(await enableFixture(allowed.access, 'disabled'), true);
  assert.equal(allowed.state.requests, 1);
  assert.equal(await readMode(allowed.access), 'enabled');
});

test('revokes permission on disable or block and requires fresh consent after unblocking', async () => {
  const { state, access } = fixture({ preference: 'enabled', granted: true });
  await restrictFixture(access, 'blocked');
  assert.equal(state.removals, 1);
  assert.equal(await readMode(access), 'blocked');
  assert.equal(await enableFixture(access, 'blocked'), false);
  assert.equal(state.requests, 0);
  await restrictFixture(access, 'disabled');
  assert.equal(await readMode(access), 'disabled');
  assert.equal(state.requests, 0);

  const retained = fixture({ preference: 'enabled', granted: true });
  retained.access.removeGrant = async () => false;
  await assert.rejects(restrictFixture(retained.access, 'blocked'), /retained/);
  assert.equal(await readMode(retained.access), 'blocked');
});

test('an intervening block wins over a grant and failed writes revoke a newly granted permission', async () => {
  const intervening = fixture();
  const request = intervening.access.requestGrant;
  intervening.access.requestGrant = async () => {
    intervening.state.preference = 'blocked';
    return request();
  };
  assert.equal(await enableFixture(intervening.access, 'disabled'), false);
  assert.equal(await readMode(intervening.access), 'blocked');
  assert.equal(intervening.state.granted, false);

  const failed = fixture();
  failed.access.write = async () => {
    throw new Error('Storage unavailable');
  };
  await assert.rejects(
    enableFixture(failed.access, 'disabled'),
    /Storage unavailable/,
  );
  assert.equal(failed.state.granted, false);
});
