import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { once } from 'node:events';
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';

async function waitFor(check, description) {
  const deadline = Date.now() + 15_000;
  while (Date.now() < deadline) {
    const result = check();
    if (result) return result;
    await delay(100);
  }
  throw new Error(`Timed out waiting for ${description}`);
}

async function evaluate(page, expression) {
  const signal = AbortSignal.timeout(10_000);
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  try {
    await once(socket, 'open', { signal });
    const reply = once(socket, 'message', { signal });
    socket.send(
      JSON.stringify({
        id: 1,
        method: 'Runtime.evaluate',
        params: { expression, awaitPromise: true, returnByValue: true },
      }),
    );
    const [event] = await reply;
    const { result, error } = JSON.parse(event.data);
    assert.ok(
      !error && !result.exceptionDetails,
      JSON.stringify(error ?? result.exceptionDetails),
    );
    return result.result.value;
  } finally {
    socket.close();
  }
}

async function waitForHostExit(pid) {
  await waitFor(() => {
    try {
      process.kill(pid, 0);
      return false;
    } catch (error) {
      if (error.code === 'ESRCH') return true;
      throw error;
    }
  }, 'the native host to exit');
}

function createExtension(root, name) {
  const directory = join(root, name);
  mkdirSync(directory);
  writeFileSync(
    join(directory, 'manifest.json'),
    JSON.stringify({
      manifest_version: 3,
      name,
      version: '1.0',
      permissions: ['nativeMessaging'],
    }),
  );
  writeFileSync(
    join(directory, 'probe.html'),
    '<!doctype html><title>Synthetic native messaging check</title>',
  );
  // Chromium derives the ID of an unpacked Windows extension from its UTF-16 path.
  const digest = createHash('sha256')
    .update(directory, 'utf16le')
    .digest('hex')
    .slice(0, 32);
  const id = Array.from(digest, (digit) =>
    String.fromCharCode(97 + Number.parseInt(digit, 16)),
  ).join('');
  return { directory, origin: `chrome-extension://${id}/` };
}

assert.equal(process.platform, 'win32');
const edge = join(
  process.env['ProgramFiles(x86)'],
  'Microsoft',
  'Edge',
  'Application',
  'msedge.exe',
);
const host = realpathSync(
  fileURLToPath(
    new URL('../../target/debug/native-messaging-probe.exe', import.meta.url),
  ),
);
const temp = realpathSync(tmpdir());
const root = mkdtempSync(join(temp, 'password-manager-native-probe-'));
const hostName = `dev.localfirst.passwordmanager.probe_${randomUUID().replaceAll('-', '')}`;
const registry = `HKCU\\SOFTWARE\\Microsoft\\Edge\\NativeMessagingHosts\\${hostName}`;
function reg(...args) {
  return execFileSync('reg.exe', args, { stdio: 'pipe', windowsHide: true });
}

let browser;
let registered = false;
try {
  const allowed = createExtension(root, 'Allowed probe');
  const denied = createExtension(root, 'Unlisted probe');
  const manifest = join(root, 'host.json');
  writeFileSync(
    manifest,
    JSON.stringify({
      name: hostName,
      description: 'Synthetic native messaging probe',
      path: host,
      type: 'stdio',
      allowed_origins: [allowed.origin],
    }),
  );
  reg('add', registry, '/ve', '/t', 'REG_SZ', '/d', manifest);
  registered = true;

  const profile = join(root, 'profile');
  const portFile = join(profile, 'DevToolsActivePort');
  async function launchEdge(previousDebugger) {
    browser = spawn(
      edge,
      [
        '--headless',
        '--no-first-run',
        '--disable-sync',
        '--disable-background-networking',
        '--host-resolver-rules=MAP * ~NOTFOUND',
        '--remote-debugging-address=127.0.0.1',
        '--remote-debugging-port=0',
        `--user-data-dir=${profile}`,
        `--load-extension=${allowed.directory},${denied.directory}`,
        'about:blank',
      ],
      { stdio: 'ignore', windowsHide: true },
    );
    await once(browser, 'spawn');
    return waitFor(() => {
      try {
        const descriptor = readFileSync(portFile, 'utf8');
        const [port, browserPath] = descriptor.split(/\r?\n/);
        if (
          descriptor !== previousDebugger &&
          /^\d{1,5}$/.test(port) &&
          Number(port) > 0 &&
          Number(port) <= 65535 &&
          /^\/devtools\/browser\/[a-f0-9-]+$/.test(browserPath)
        ) {
          return descriptor;
        }
      } catch (error) {
        if (error.code !== 'ENOENT') throw error;
      }
    }, 'the isolated Edge debugger');
  }

  let debuggerDescriptor = await launchEdge();

  function debuggerPort() {
    return Number(debuggerDescriptor.split('\n')[0]);
  }

  async function openPage(origin) {
    const url = `${origin}probe.html`;
    const response = await fetch(
      `http://127.0.0.1:${debuggerPort()}/json/new?${encodeURIComponent(url)}`,
      {
        method: 'PUT',
        signal: AbortSignal.timeout(10_000),
      },
    );
    assert.ok(response.ok);
    const page = await response.json();
    for (let attempt = 0; attempt < 30; attempt += 1) {
      if ((await evaluate(page, 'location.href')) === url) return page;
      await delay(100);
    }
    throw new Error('Synthetic extension page did not load');
  }

  async function connectProbe(page) {
    const messages = await evaluate(
      page,
      `new Promise((resolve, reject) => {
    const port = globalThis.probePort = chrome.runtime.connectNative(${JSON.stringify(hostName)});
    const replies = [];
    port.onDisconnect.addListener(() => reject(new Error(chrome.runtime.lastError?.message ?? 'Disconnected')));
    port.onMessage.addListener((message) => {
      replies.push(message);
      if (replies.length === 2) resolve(replies);
    });
    port.postMessage({ version: 1, id: 1, op: 'ping', payload: {} });
    port.postMessage({ version: 1, id: 2, op: 'status', payload: {} });
  })`,
    );
    const pid = messages[0].pid;
    assert.ok(Number.isInteger(pid) && pid > 0);
    assert.deepEqual(messages, [
      { version: 1, id: 1, ok: true, result: 'pong', pid },
      { version: 1, id: 2, ok: true, result: 'synthetic', pid },
    ]);
    process.kill(pid, 0);
    return pid;
  }

  async function closeEdge() {
    const signal = AbortSignal.timeout(10_000);
    const [, browserPath] = debuggerDescriptor.split(/\r?\n/);
    const socket = new WebSocket(
      `ws://127.0.0.1:${debuggerPort()}${browserPath}`,
    );
    try {
      await once(socket, 'open', { signal });
      const stopped = once(browser, 'exit', { signal });
      socket.send(JSON.stringify({ id: 1, method: 'Browser.close' }));
      await stopped;
    } finally {
      socket.close();
    }
  }

  const page = await openPage(allowed.origin);
  const pid = await connectProbe(page);
  await evaluate(page, 'globalThis.probePort.disconnect()');
  await waitForHostExit(pid);

  const beforeRestart = await connectProbe(page);
  await closeEdge();
  await waitForHostExit(beforeRestart);
  debuggerDescriptor = await launchEdge(debuggerDescriptor);
  const restartedPage = await openPage(allowed.origin);
  const afterRestart = await connectProbe(restartedPage);
  await evaluate(restartedPage, 'globalThis.probePort.disconnect()');
  await waitForHostExit(afterRestart);

  const sendPing = `new Promise((resolve) => {
    chrome.runtime.sendNativeMessage(${JSON.stringify(hostName)}, { version: 1, id: 1, op: 'ping', payload: {} },
      (response) => resolve({ message: chrome.runtime.lastError?.message ?? null, response: response ?? null }));
  })`;
  const deniedPage = await openPage(denied.origin);
  const rejection = await evaluate(deniedPage, sendPing);
  assert.equal(rejection.response, null);
  assert.match(rejection.message, /forbidden|not allowed/i);

  reg('delete', registry, '/f');
  registered = false;
  const unavailable = await evaluate(restartedPage, sendPing);
  assert.equal(unavailable.response, null);
  assert.match(unavailable.message, /not found|not registered/i);
  console.log(
    'Edge verified host exit on disconnect and browser shutdown, fresh connections after reconnect and restart, and denied unlisted or unregistered calls.',
  );
} finally {
  try {
    if (registered) reg('delete', registry, '/f');
  } finally {
    if (
      browser?.pid &&
      browser.exitCode === null &&
      browser.signalCode === null
    ) {
      const stopped = once(browser, 'exit', {
        signal: AbortSignal.timeout(10_000),
      });
      browser.kill();
      await stopped;
    }
    assert.equal(dirname(realpathSync(root)), temp);
    rmSync(root, { recursive: true, maxRetries: 10, retryDelay: 250 });
  }
}
