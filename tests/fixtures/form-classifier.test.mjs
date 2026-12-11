import assert from 'node:assert/strict';
import { test } from 'node:test';
import { classifyForm } from '../../apps/browser-extension/autofill/classifier.ts';

function field(type, autocomplete = '', label = '', usable = true) {
  return { type, autocomplete, label, usable };
}

const user = field('text', 'username');
const current = field('password', 'current-password');
const fresh = field('password', 'new-password');

test('recognizes login, registration and password change from field metadata', () => {
  assert.deepEqual(classifyForm([user, current]), {
    kind: 'login',
    passwordIndex: 1,
  });
  assert.deepEqual(classifyForm([user, fresh]), {
    kind: 'registration',
    passwordIndex: 1,
  });
  assert.deepEqual(classifyForm([current, fresh]), {
    kind: 'change-password',
    passwordIndex: 1,
  });
  assert.deepEqual(
    classifyForm([
      field('email', '', 'Email address'),
      field('password', '', 'Password'),
    ]),
    { kind: 'login', passwordIndex: 1 },
  );
});

test('skips hidden, unrelated, and ambiguous fields', () => {
  for (const fields of [
    [user, field('password', 'current-password', '', false)],
    [field('text', 'cc-number'), current],
    [user, field('password', 'one-time-code', 'Password')],
    [user, current, current],
    [user, fresh, fresh],
    [field('search', 'username'), current],
    [user, field('password', '', 'Payment passcode')],
    [current],
  ]) {
    assert.deepEqual(classifyForm(fields), {
      kind: 'unknown',
      passwordIndex: -1,
    });
  }
  assert.deepEqual(
    classifyForm([
      user,
      field('password', 'current-password', '', false),
      current,
    ]),
    { kind: 'login', passwordIndex: 2 },
  );
});
