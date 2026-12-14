import assert from 'node:assert/strict';
import test from 'node:test';
import {
  isContextId,
  isFixtureId,
  isFixtureSaveValues,
  isPublicChain,
  nativeRequest,
  parseNativeResponse,
  readEnrollmentReply,
} from './protocol.ts';

const id = 'b3533f4c-ce33-488d-bee2-1f81f2919593';
const choice = 'b731ad00-4a94-4e82-80f1-e2a11d82d443';
const response = (op, result) => ({
  kind: 'response',
  response: { version: 1, id, op, ok: true, result },
});

test('a native reply must match the live request and route', () => {
  const reply = response('fixture_candidates', {
    choices: [{ id: choice, label: 'Fixture login' }],
  });
  assert.deepEqual(parseNativeResponse(reply, id, 'fixture_candidates'), {
    ok: true,
    result: reply.response.result,
  });
  assert.equal(
    parseNativeResponse(reply, choice, 'fixture_candidates'),
    undefined,
  );
  assert.equal(parseNativeResponse(reply, id, 'status'), undefined);
  assert.equal(
    parseNativeResponse({ ...reply, extra: 0 }, id, 'fixture_candidates'),
    undefined,
  );
  assert.equal(
    parseNativeResponse(
      { ...reply, response: { ...reply.response, version: 2 } },
      id,
      'fixture_candidates',
    ),
    undefined,
  );
});

test('a native result must have the bounded route-specific shape', () => {
  for (const result of [
    { choices: [{ id: choice, label: '😀'.repeat(512) }] },
    { choices: [{ id: choice, label: 'One' }, { id: choice, label: 'Two' }] },
    { choices: [{ id: choice, label: 'One', password: 'fixture-value' }] },
  ]) {
    assert.equal(
      parseNativeResponse(
        response('fixture_candidates', result),
        id,
        'fixture_candidates',
      ),
      undefined,
    );
  }
  const release = response('fixture_release', {
    username: 'fixture-name',
    password: 'fixture-value',
    extra: true,
  });
  const authorization = response('fixture_authorize', { grant: 'arbitrary' });
  const status = response('status', { state: 'unlocked' });
  assert.equal(parseNativeResponse(release, id, 'fixture_release'), undefined);
  assert.equal(
    parseNativeResponse(authorization, id, 'fixture_authorize'),
    undefined,
  );
  assert.deepEqual(parseNativeResponse(status, id, 'status'), {
    ok: true,
    result: { state: 'unlocked' },
  });
});

test('application messages are bounded by their UTF-8 byte count', () => {
  const largestField = '\u{1f642}'.repeat(128);
  const context = {
    popupWindowId: 1,
    popupContextId: 'popup',
    tabId: 2,
    frameId: 0,
    documentId: 'document',
    url: 'http://127.0.0.1:4174/login',
    origin: 'http://127.0.0.1:4174',
  };
  const payload = { context };
  assert.equal(
    nativeRequest(id, 'fixture_candidates', payload).request.payload,
    payload,
  );
  assert.equal(
    nativeRequest(id, 'fixture_candidates', {
      context: { ...context, url: largestField.repeat(2) },
    }),
    undefined,
  );
  const release = response('fixture_release', {
    username: largestField,
    password: largestField,
  });
  assert.equal(parseNativeResponse(release, id, 'fixture_release'), undefined);
});

test('fixed native errors and certificate controls are strictly validated', () => {
  const locked = {
    kind: 'response',
    response: {
      version: 1,
      id,
      op: 'status',
      ok: false,
      error: {
        code: 'VAULT_LOCKED',
        message: 'Unlock the vault to continue.',
      },
    },
  };
  assert.deepEqual(parseNativeResponse(locked, id, 'status'), {
    ok: false,
    code: 'VAULT_LOCKED',
  });
  locked.response.error.message = 'Untrusted text';
  assert.equal(parseNativeResponse(locked, id, 'status'), undefined);

  const review = {
    kind: 'review',
    role: 'service',
    leaf: 'a'.repeat(64),
    issuer: 'b'.repeat(64),
  };
  assert.deepEqual(readEnrollmentReply(review, 'import'), review);
  assert.equal(readEnrollmentReply(review, 'offer'), undefined);
  assert.equal(
    readEnrollmentReply({ ...review, role: 'adapter' }, 'import'),
    undefined,
  );
  for (const leaf of ['A'.repeat(64), `${review.leaf}\n`]) {
    assert.equal(readEnrollmentReply({ ...review, leaf }, 'import'), undefined);
  }
  assert.equal(
    readEnrollmentReply({ kind: 'approved', extra: true }, 'approve'),
    undefined,
  );
});

test('identifiers and public chains reject trailing data', () => {
  assert.equal(isContextId(`${id}\n`), false);
  assert.equal(isFixtureId(`${id}\n`), false);
  const block = '-----BEGIN CERTIFICATE-----\nAQID\n-----END CERTIFICATE-----\n';
  const chain = block.repeat(2);
  assert.equal(isPublicChain(chain.replaceAll('\n', '\r\n')), true);
  assert.equal(isPublicChain(block), false);
  assert.equal(isPublicChain(`${chain}-----BEGIN PRIVATE KEY-----`), false);
});

test('capture accepts only the generated pair for the configured fixture run', () => {
  const marker = 'a'.repeat(32);
  const username = `synthetic-${marker}`;
  const password = `${username}-0123456789abcdef`;
  assert.equal(isFixtureSaveValues(null, marker), false);
  for (const value of [
    { username, password: [password] },
    { username, password: `${password}\n` },
    { username, password: `${password}0` },
    { username, password: password.toUpperCase() },
    { username, password: 'example-user-password' },
    { username: `${username}\n`, password },
    { username, password: `synthetic-${'b'.repeat(32)}-0123456789abcdef` },
    { username, password, extra: true },
  ]) {
    assert.equal(isFixtureSaveValues(value, marker), false);
  }
  assert.equal(isFixtureSaveValues({ username, password }, marker), true);
});

test('save preview, commit, and cancellation require action-only native results', () => {
  for (const [op, result] of [
    ['fixture_save_preview', { token: choice, action: 'save' }],
    ['fixture_save_commit', { action: 'update' }],
    ['fixture_save_cancel', { cancelled: true }],
  ]) {
    assert.deepEqual(parseNativeResponse(response(op, result), id, op), {
      ok: true,
      result,
    });
    assert.equal(
      parseNativeResponse(response(op, { ...result, password: 'unexpected' }), id, op),
      undefined,
    );
  }
  for (const result of [
    { token: choice, action: 'fill' },
    { token: 'other', action: 'save' },
    { action: 'save' },
  ]) {
    assert.equal(
      parseNativeResponse(response('fixture_save_preview', result), id, 'fixture_save_preview'),
      undefined,
    );
  }
  assert.equal(
    parseNativeResponse(response('fixture_save_cancel', { cancelled: false }), id, 'fixture_save_cancel'),
    undefined,
  );
});
