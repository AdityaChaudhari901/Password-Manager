import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { once } from 'node:events';
import {
  copyFileSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, isAbsolute, join } from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';

const deadlineMs = 10_000;
const fixtureName = 'Synthetic browser enrollment';

async function waitFor(check, description) {
  const deadline = Date.now() + 15_000;
  while (Date.now() < deadline) {
    const result = await check();
    if (result) return result;
    await delay(50);
  }
  throw new Error(`Timed out waiting for ${description}`);
}

function isRunning(child) {
  return child?.pid && child.exitCode === null && child.signalCode === null;
}

async function stopChild(child) {
  if (!isRunning(child)) return;
  const stopped = once(child, 'exit', {
    signal: AbortSignal.timeout(deadlineMs),
  });
  child.kill();
  await stopped;
}

function registerHost(...args) {
  execFileSync('reg.exe', args, {
    stdio: 'pipe',
    timeout: deadlineMs,
    windowsHide: true,
  });
}

function createExtension(root, hostName) {
  const directory = join(root, 'extension');
  mkdirSync(directory);
  writeFileSync(
    join(directory, 'manifest.json'),
    JSON.stringify({
      manifest_version: 3,
      name: fixtureName,
      version: '1.0',
      permissions: ['nativeMessaging'],
      content_security_policy: {
        extension_pages:
          "default-src 'none'; script-src 'self'; style-src 'self'; object-src 'none'",
      },
    }),
  );

  for (const file of ['enrollment.html', 'enrollment.css']) {
    copyFileSync(new URL(file, import.meta.url), join(directory, file));
  }
  const source = readFileSync(
    new URL('enrollment.js', import.meta.url),
    'utf8',
  );
  writeFileSync(
    join(directory, 'enrollment.js'),
    source.replace('__NATIVE_HOST_NAME__', hostName),
  );

  // Chromium derives the ID of an unpacked Windows extension from its UTF-16 path.
  const hash = createHash('sha256').update(directory, 'utf16le').digest();
  const id = Array.from(hash.subarray(0, 16), (byte) =>
    String.fromCharCode(97 + (byte >> 4), 97 + (byte & 15)),
  ).join('');
  return { directory, origin: `chrome-extension://${id}/` };
}

async function openDebugger(url) {
  const socket = new WebSocket(url);
  try {
    await once(socket, 'open', { signal: AbortSignal.timeout(deadlineMs) });
    return socket;
  } catch (error) {
    socket.close();
    throw error;
  }
}

let commandId = 0;
function command(socket, method, params) {
  commandId += 1;
  const id = commandId;
  return new Promise((resolve, reject) => {
    const signal = AbortSignal.timeout(deadlineMs);
    const listeners = new AbortController();
    const options = { signal: listeners.signal };
    signal.addEventListener(
      'abort',
      () => {
        listeners.abort();
        reject(new Error(`Debugger command timed out: ${method}`));
      },
      options,
    );
    socket.addEventListener(
      'close',
      () => {
        listeners.abort();
        reject(new Error(`Debugger closed during ${method}`));
      },
      options,
    );
    socket.addEventListener(
      'message',
      ({ data }) => {
        const message = JSON.parse(data);
        if (message.id !== id) return;
        listeners.abort();
        if (message.error) reject(new Error(message.error.message));
        else resolve(message.result);
      },
      options,
    );
    try {
      socket.send(JSON.stringify({ id, method, params }));
    } catch (error) {
      listeners.abort();
      reject(error);
    }
  });
}

async function evaluate(socket, expression) {
  const result = await command(socket, 'Runtime.evaluate', {
    expression,
    awaitPromise: true,
    returnByValue: true,
  });
  assert.ok(!result.exceptionDetails, 'Fixture page evaluation failed');
  return result.result.value;
}

function readResponse(socket) {
  return evaluate(
    socket,
    `(() => {
    const { replies, results, kind, result } =
      document.getElementById('feedback').dataset;
    return {
      replies: Number(replies ?? 0), results: Number(results ?? 0), kind, result,
    };
  })()`,
  );
}

async function click(socket, id, ...kinds) {
  const before = await readResponse(socket);
  const ready = await evaluate(
    socket,
    `(() => {
    const button = document.getElementById(${JSON.stringify(id)});
    if (button.disabled) return false;
    button.focus();
    return document.activeElement === button;
  })()`,
  );
  assert.ok(ready, `Expected an enabled ${id} button`);
  // Activate the focused control through the browser's keyboard path.
  for (const type of ['rawKeyDown', 'keyUp']) {
    await command(socket, 'Input.dispatchKeyEvent', {
      type,
      key: ' ',
      code: 'Space',
      windowsVirtualKeyCode: 32,
    });
  }
  const response = await waitFor(async () => {
    const reply = await readResponse(socket);
    return reply.replies > before.replies ? reply : undefined;
  }, `the browser response to ${id}`);
  assert.ok(kinds.includes(response.kind), `${id} returned ${response.kind}`);
  const expectedResults = before.results + (response.kind === 'result' ? 1 : 0);
  assert.equal(
    response.results,
    expectedResults,
    `Unexpected application response to ${id}`,
  );
  return response.result;
}

function supplyChain(socket, pem) {
  return evaluate(
    socket,
    `(() => {
    const field = document.getElementById('service-pem');
    field.value = ${JSON.stringify(pem)};
    field.dispatchEvent(new Event('input'));
  })()`,
  );
}

function fingerprints(socket, role) {
  return evaluate(
    socket,
    `(() => ({
    leaf: document.getElementById('${role}-leaf').textContent,
    issuer: document.getElementById('${role}-issuer').textContent,
  }))()`,
  );
}

function matchingFingerprints({ leaf, issuer }) {
  assert.match(leaf, /^[a-f0-9]{64}$/);
  assert.match(issuer, /^[a-f0-9]{64}$/);
  return { leaf, issuer };
}

function approval(review) {
  return { op: 'approve', ...matchingFingerprints(review) };
}

function rawRequest(socket, message) {
  return evaluate(
    socket,
    `new Promise((resolve, reject) => {
    const port = globalThis.staleApprovalPort;
    const receive = (reply) => {
      port.onMessage.removeListener(receive);
      port.onDisconnect.removeListener(closed);
      resolve(reply);
    };
    const closed = () => reject(new Error(chrome.runtime.lastError?.message ?? 'Disconnected'));
    port.onMessage.addListener(receive);
    port.onDisconnect.addListener(closed);
    port.postMessage(${JSON.stringify(message)});
  })`,
  );
}

assert.equal(process.platform, 'win32');
assert.ok(
  process.argv.length === 3 && isAbsolute(process.argv[2]),
  'Usage: node tests/native-ipc/browser/edge.mjs <absolute fixture executable>',
);
const host = realpathSync(process.argv[2]);
const chromeForTesting = process.env.PASSWORD_MANAGER_CHROME_FOR_TESTING;
if (chromeForTesting) assert.ok(isAbsolute(chromeForTesting));
const browserExecutable = realpathSync(
  chromeForTesting ??
    join(
      process.env['ProgramFiles(x86)'],
      'Microsoft',
      'Edge',
      'Application',
      'msedge.exe',
    ),
);
const browserName = chromeForTesting ? 'Chrome for Testing' : 'Edge';
const vendor = chromeForTesting ? 'Google\\Chrome' : 'Microsoft\\Edge';
const suffix = randomUUID().replaceAll('-', '');
const hostName = `dev.localfirst.passwordmanager.enrollment_${suffix}`;
const registry = `HKCU\\SOFTWARE\\${vendor}\\NativeMessagingHosts\\${hostName}`;
const pipe = `\\\\.\\pipe\\password-manager-synthetic-${suffix}`;
const temp = realpathSync(tmpdir());
const root = mkdtempSync(join(temp, 'password-manager-enrollment-'));
const profile = join(root, 'profile');

let browser;
let registered = false;
let debuggerDescriptor;

async function launchBrowser(extension) {
  const previous = debuggerDescriptor?.descriptor;
  debuggerDescriptor = undefined;
  browser = spawn(
    browserExecutable,
    [
      '--headless',
      '--no-first-run',
      '--disable-sync',
      '--disable-background-networking',
      '--disable-component-update',
      '--no-proxy-server',
      '--host-resolver-rules=MAP * ~NOTFOUND',
      '--remote-debugging-address=127.0.0.1',
      '--remote-debugging-port=0',
      `--user-data-dir=${profile}`,
      `--load-extension=${extension.directory}`,
      'about:blank',
    ],
    {
      env: {
        ...process.env,
        PASSWORD_MANAGER_FIXTURE_PIPE: pipe,
        PASSWORD_MANAGER_FIXTURE_ORIGIN: extension.origin,
      },
      stdio: 'ignore',
      windowsHide: true,
    },
  );
  await once(browser, 'spawn');
  debuggerDescriptor = await waitFor(() => {
    assert.ok(
      isRunning(browser),
      `${browserName} exited before the debugger was ready`,
    );
    try {
      const descriptor = readFileSync(
        join(profile, 'DevToolsActivePort'),
        'utf8',
      );
      const [port, path] = descriptor.split(/\r?\n/);
      if (
        descriptor !== previous &&
        /^\d{1,5}$/.test(port) &&
        Number(port) > 0 &&
        Number(port) <= 65_535 &&
        /^\/devtools\/browser\/[a-f0-9-]+$/.test(path)
      ) {
        return { descriptor, port, path };
      }
    } catch (error) {
      if (error.code !== 'ENOENT') throw error;
    }
  }, `the isolated ${browserName} debugger`);
}

async function closeBrowser() {
  const { port, path } = debuggerDescriptor;
  const socket = await openDebugger(`ws://127.0.0.1:${port}${path}`);
  try {
    const stopped = once(browser, 'exit', {
      signal: AbortSignal.timeout(deadlineMs),
    });
    socket.send(JSON.stringify({ id: 1, method: 'Browser.close' }));
    await stopped;
  } finally {
    socket.close();
  }
}

async function usePage(extension, exercise) {
  const { port } = debuggerDescriptor;
  const url = `${extension.origin}enrollment.html`;
  const response = await fetch(
    `http://127.0.0.1:${port}/json/new?${encodeURIComponent(url)}`,
    { method: 'PUT', signal: AbortSignal.timeout(deadlineMs) },
  );
  assert.ok(response.ok);
  const page = await response.json();
  const debuggerUrl = new URL(page.webSocketDebuggerUrl);
  assert.equal(debuggerUrl.origin, `ws://127.0.0.1:${port}`);
  assert.match(debuggerUrl.pathname, /^\/devtools\/page\/[a-f0-9-]+$/i);
  const socket = await openDebugger(debuggerUrl);
  try {
    await waitFor(
      () =>
        evaluate(
          socket,
          `location.href === ${JSON.stringify(url)} && document.readyState === 'complete'`,
        ),
      'the trusted extension page',
    );
    return await exercise(socket);
  } finally {
    socket.close();
  }
}

async function useDesktop(exercise) {
  const child = spawn(host, ['--browser-enrollment-desktop', pipe], {
    stdio: ['pipe', 'pipe', 'ignore'],
    windowsHide: true,
  });
  const replies = [];
  let failure;
  const lines = createInterface({ input: child.stdout });
  lines.on('line', (line) => {
    if (line.length > 8192 || replies.length >= 16) {
      failure = new Error('Desktop fixture output exceeded its bounds');
      return;
    }
    try {
      replies.push(JSON.parse(line));
    } catch {
      failure = new Error('Desktop fixture sent invalid JSON');
    }
  });
  child.stdin.on('error', (error) => {
    failure = error;
  });

  async function receive(kind) {
    const reply = await waitFor(() => {
      if (failure) throw failure;
      return replies.shift();
    }, `the desktop ${kind} response (exit ${child.exitCode})`);
    assert.equal(reply.kind, kind, 'Unexpected desktop response');
    return reply;
  }

  function request(message, kind) {
    child.stdin.write(`${JSON.stringify(message)}\n`);
    return receive(kind);
  }

  try {
    await once(child, 'spawn');
    const offer = await request({ op: 'offer' }, 'offer');
    assert.equal(offer.role, 'service');
    matchingFingerprints(offer);
    return await exercise({ offer, receive, request });
  } finally {
    try {
      await stopChild(child);
    } finally {
      lines.close();
    }
  }
}

async function exchange(socket, desktop) {
  await click(socket, 'connect', 'offer');
  const adapter = await fingerprints(socket, 'adapter');
  const pem = await evaluate(
    socket,
    "document.getElementById('adapter-pem').value",
  );
  const desktopReview = await desktop.request({ op: 'import', pem }, 'review');
  assert.equal(desktopReview.role, 'adapter');
  assert.deepEqual(matchingFingerprints(desktopReview), adapter);

  await supplyChain(socket, desktop.offer.pem);
  await click(socket, 'import', 'review');
  assert.deepEqual(
    await fingerprints(socket, 'service'),
    matchingFingerprints(desktop.offer),
  );
  return {
    desktopReview,
    adapterPem: pem,
    browserApproval: approval(desktop.offer),
  };
}

async function admit(socket, desktop) {
  await click(socket, 'approve', 'approved');
  assert.equal(await click(socket, 'ping', 'result'), 'pong');
  assert.equal(await click(socket, 'status', 'result'), 'synthetic');
  await desktop.receive('admitted');
}

try {
  const extension = createExtension(root, hostName);
  const manifest = join(root, 'host.json');
  writeFileSync(
    manifest,
    JSON.stringify({
      name: hostName,
      description: fixtureName,
      path: host,
      type: 'stdio',
      allowed_origins: [extension.origin],
    }),
  );
  registerHost('add', registry, '/ve', '/t', 'REG_SZ', '/d', manifest);
  registered = true;

  await launchBrowser(extension);

  await useDesktop((desktop) =>
    usePage(extension, async (socket) => {
      const { desktopReview } = await exchange(socket, desktop);
      await desktop.request(approval(desktopReview), 'approved');
      assert.equal(
        await evaluate(
          socket,
          `(() => {
        const approvalButton = document.getElementById('approve');
        approvalButton.click();
        return approvalButton.disabled;
      })()`,
        ),
        false,
        'A scripted click must not approve enrollment',
      );
      assert.equal(await click(socket, 'ping', 'denied'), '');
      await admit(socket, desktop);
      await command(socket, 'Page.navigate', { url: 'about:blank' });
      await desktop.receive('closed');
    }),
  );

  await useDesktop((desktop) =>
    usePage(extension, async (socket) => {
      const { adapterPem } = await exchange(socket, desktop);
      assert.equal(await click(socket, 'status', 'denied'), '');
      await supplyChain(socket, adapterPem);
      await click(socket, 'import', 'denied');
      await supplyChain(socket, 'invalid fixture certificate chain');
      await click(socket, 'import', 'denied');
      assert.equal(
        await evaluate(socket, "document.getElementById('approve').disabled"),
        true,
      );
      assert.equal(await click(socket, 'ping', 'denied'), '');
      await click(socket, 'cancel', 'cancelled');
    }),
  );

  await useDesktop((desktop) =>
    usePage(extension, async (socket) => {
      await exchange(socket, desktop);
      await click(socket, 'approve', 'approved');
      assert.equal(await click(socket, 'ping', 'denied', 'closed'), '');
      await desktop.request({ op: 'cancel' }, 'cancelled');
    }),
  );

  await useDesktop(async (desktop) => {
    const originalAdapterLeaf = await usePage(extension, async (socket) => {
      const { desktopReview } = await exchange(socket, desktop);
      await desktop.request(approval(desktopReview), 'approved');
      await click(socket, 'approve', 'approved');
      await command(socket, 'Page.navigate', { url: 'about:blank' });
      return desktopReview.leaf;
    });

    await usePage(extension, async (socket) => {
      await click(socket, 'connect', 'offer');
      assert.notEqual(
        (await fingerprints(socket, 'adapter')).leaf,
        originalAdapterLeaf,
      );
      await supplyChain(socket, desktop.offer.pem);
      await click(socket, 'import', 'review');
      assert.deepEqual(
        await fingerprints(socket, 'service'),
        matchingFingerprints(desktop.offer),
      );
      await click(socket, 'approve', 'approved');
      assert.equal(await click(socket, 'ping', 'denied', 'closed'), '');
      await desktop.receive('denied');
      await desktop.receive('closed');
    });
  });

  const staleApproval = await useDesktop((desktop) =>
    usePage(extension, async (socket) => {
      const { browserApproval, desktopReview } = await exchange(
        socket,
        desktop,
      );
      await desktop.request(approval(desktopReview), 'approved');
      await admit(socket, desktop);
      await closeBrowser();
      await desktop.receive('closed');
      return browserApproval;
    }),
  );

  const extensionManifest = join(extension.directory, 'manifest.json');
  const installedFixture = JSON.parse(readFileSync(extensionManifest, 'utf8'));
  writeFileSync(
    extensionManifest,
    JSON.stringify({ ...installedFixture, version: '1.1' }),
  );
  await launchBrowser(extension);

  await useDesktop((desktop) =>
    usePage(extension, async (socket) => {
      assert.equal(
        await evaluate(socket, 'chrome.runtime.getManifest().version'),
        '1.1',
      );
      // Replay requires a raw fixture command. It is unavailable from the consent page.
      await evaluate(
        socket,
        `(() => {
      globalThis.staleApprovalPort = chrome.runtime.connectNative(${JSON.stringify(hostName)});
    })()`,
      );
      const offer = await rawRequest(socket, { op: 'offer' });
      assert.equal(offer.kind, 'offer');
      assert.equal(offer.role, 'adapter');
      const review = await rawRequest(socket, {
        op: 'import',
        pem: desktop.offer.pem,
      });
      assert.equal(review.kind, 'review');
      assert.notEqual(review.leaf, staleApproval.leaf);
      assert.deepEqual(await rawRequest(socket, staleApproval), {
        kind: 'denied',
      });
      assert.deepEqual(await rawRequest(socket, { op: 'ping' }), {
        kind: 'denied',
      });
      assert.deepEqual(await rawRequest(socket, { op: 'cancel' }), {
        kind: 'cancelled',
      });
    }),
  );

  await useDesktop((desktop) =>
    usePage(extension, async (socket) => {
      const { desktopReview } = await exchange(socket, desktop);
      await desktop.request(approval(desktopReview), 'approved');
      await admit(socket, desktop);
      await desktop.request({ op: 'cancel' }, 'cancelled');
      await desktop.receive('closed');
      const before = await readResponse(socket);
      if (before.kind !== 'closed') {
        assert.equal(await click(socket, 'status', 'denied', 'closed'), '');
      }
    }),
  );

  await closeBrowser();
  console.log(
    `${browserName} verified explicit enrollment, missing approval, malformed and swapped chains, cancellation, navigation, rejection of a replacement port, restart and update, stale approval, and desktop revocation.`,
  );
} finally {
  try {
    if (isRunning(browser) && debuggerDescriptor) await closeBrowser();
  } finally {
    try {
      await stopChild(browser);
    } finally {
      try {
        if (registered) registerHost('delete', registry, '/f');
      } finally {
        const target = realpathSync(root);
        assert.equal(dirname(target), temp);
        assert.equal(target, root);
        rmSync(target, { recursive: true, maxRetries: 10, retryDelay: 250 });
      }
    }
  }
}
