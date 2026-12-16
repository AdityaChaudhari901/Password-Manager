import assert from 'node:assert/strict';
import test from 'node:test';
import { setImmediate } from 'node:timers/promises';
import {
  enrollmentPagePath,
  enrollmentPortName,
} from '../../apps/browser-extension/native-fixture/protocol.ts';

function event() {
  let listener;
  return {
    addListener(callback) {
      listener = callback;
    },
    emit(value) {
      listener(value);
    },
  };
}

function port() {
  return {
    onMessage: event(),
    onDisconnect: event(),
    messages: [],
    postMessage(message) {
      this.messages.push(message);
    },
    disconnect() {},
  };
}

test('status belongs only to the live approved native port', async (t) => {
  const native = port();
  const base = 'chrome-extension://fixture';
  const runtime = {
    id: 'fixture',
    getURL: (path) => base + path,
    onConnect: event(),
    connectNative: () => native,
  };
  globalThis.chrome = { runtime };
  t.after(() => {
    native.onDisconnect.emit();
    delete globalThis.chrome;
  });
  const { installFixtureEnrollment } = await import(
    '../../apps/browser-extension/native-fixture/connection.ts'
  );
  installFixtureEnrollment('fixture', () => {});
  const page = {
    ...port(),
    name: enrollmentPortName,
    sender: {
      id: runtime.id,
      url: base + enrollmentPagePath,
      frameId: 0,
      documentLifecycle: 'active',
      tab: { incognito: false },
    },
  };
  runtime.onConnect.emit(page);
  const pem =
    '-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n'.repeat(2);
  const pins = { leaf: 'a'.repeat(64), issuer: 'b'.repeat(64) };
  async function exchange(request, reply) {
    page.onMessage.emit(request);
    native.onMessage.emit(reply);
    await setImmediate();
    assert.deepEqual(page.messages.pop(), reply);
  }
  await exchange(
    { op: 'offer' },
    { kind: 'offer', role: 'adapter', pem, ...pins },
  );
  await exchange(
    { op: 'import', pem },
    { kind: 'review', role: 'service', ...pins },
  );
  await exchange({ op: 'approve', ...pins }, { kind: 'approved' });

  function replyUnlocked() {
    page.onMessage.emit({ op: 'status' });
    const { id, op, version } = native.messages.at(-1).request;
    assert.equal(op, 'status');
    native.onMessage.emit({
      kind: 'response',
      response: { version, id, op, ok: true, result: { state: 'unlocked' } },
    });
  }
  replyUnlocked();
  await setImmediate();
  assert.deepEqual(page.messages.pop(), { kind: 'unlocked' });

  replyUnlocked();
  // Retire the port before the worker resumes the pending status request.
  native.onDisconnect.emit();
  await setImmediate();
  assert.deepEqual(page.messages, [{ kind: 'closed' }]);
});
