import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  isFixtureLogin,
  isLocalAction,
  matchesApproval,
  selectPopupContext,
} from '../../apps/browser-extension/autofill/fill-policy.ts';

const url = 'http://127.0.0.1:4174/login';

test('requires a unique browser popup context when Edge omits the sender document ID', () => {
  const first = {
    contextId: 'popup-a',
    documentId: 'document-a',
    incognito: false,
  };
  const second = {
    contextId: 'popup-b',
    documentId: 'document-b',
    incognito: false,
  };
  assert.equal(selectPopupContext([first]), 'popup-a');
  assert.equal(selectPopupContext([first, second], 'document-b'), 'popup-b');
  assert.equal(selectPopupContext([first, second]), undefined);
  assert.equal(selectPopupContext([first], 'different-document'), undefined);
  assert.equal(selectPopupContext([{ ...first, incognito: true }]), undefined);
  assert.equal(selectPopupContext([]), undefined);
});

test('synthetic fill accepts only the exact login fixture', () => {
  assert.equal(isFixtureLogin(url), true);
  for (const other of [
    url.replace('4174', '4175'),
    url.replace('login', 'signup'),
    url.replace('http:', 'https:'),
    `${url}?next=1`,
    `${url}#changed`,
  ]) {
    assert.equal(isFixtureLogin(other), false);
  }
});

test('form destinations and submitter overrides must resolve unambiguously within the fixture origin', () => {
  for (const action of ['', '/login', url])
    assert.equal(isLocalAction(action, url), true);
  for (const action of [
    'https://example.invalid',
    '//127.0.0.1:4175/login',
    'javascript:void(0)',
    `blob:${url}`,
    'http://user@127.0.0.1:4174/login',
    'http://[',
  ]) {
    assert.equal(isLocalAction(action, url), false);
  }
});

test('approval binds the popup document, active tab, target document, URL and expiry', () => {
  const target = { tabId: 12, documentId: 'document-a', url };
  const approval = {
    ...target,
    id: 'sample-a',
    popupContextId: 'popup-a',
    expires: 1000,
  };
  assert.equal(
    matchesApproval(approval, target, 'popup-a', 'sample-a', 999),
    true,
  );
  for (const changed of [
    { tabId: 13 },
    { documentId: 'document-b' },
    { url: `${url}#other` },
  ]) {
    assert.equal(
      matchesApproval(
        approval,
        { ...target, ...changed },
        'popup-a',
        'sample-a',
        999,
      ),
      false,
    );
  }
  assert.equal(
    matchesApproval(approval, target, 'popup-b', 'sample-a', 999),
    false,
  );
  assert.equal(
    matchesApproval(approval, target, 'popup-a', 'sample-b', 999),
    false,
  );
  assert.equal(
    matchesApproval(approval, target, 'popup-a', 'sample-a', 1000),
    false,
  );
});
