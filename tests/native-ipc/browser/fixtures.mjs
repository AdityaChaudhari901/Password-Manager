import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { once } from 'node:events';
import {
  copyFileSync,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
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

function requireUnregistered(registry) {
  try {
    registerHost('query', registry);
  } catch (error) {
    if (error.status === 1) return;
    throw error;
  }
  throw new Error('Use a fresh disposable native host name');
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

  return unpackedExtension(directory);
}

function unpackedExtension(directory) {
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

async function evaluate(socket, expression, userGesture = false) {
  const result = await command(socket, 'Runtime.evaluate', {
    expression,
    userGesture,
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
    const feedback = document.getElementById('feedback');
    const { replies, results, kind, result } = feedback.dataset;
    return {
      replies: Number(replies ?? 0), results: Number(results ?? 0), kind, result,
      text: feedback.textContent, role: feedback.getAttribute('role'),
    };
  })()`,
  );
}

async function click(socket, id, ...kinds) {
  const before = await readResponse(socket);
  assert.ok(await pressButton(socket, id), `Expected an enabled ${id} button`);
  return (await waitForResponse(socket, id, before, ...kinds)).result;
}

async function pressButton(socket, id) {
  const ready = await evaluate(
    socket,
    `(() => {
    const button = document.getElementById(${JSON.stringify(id)});
    if (button.disabled) return false;
    button.focus();
    return document.activeElement === button;
  })()`,
  );
  if (!ready) return false;
  // Activate the focused control through the browser's keyboard path.
  for (const type of ['rawKeyDown', 'keyUp']) {
    await command(socket, 'Input.dispatchKeyEvent', {
      type,
      key: ' ',
      code: 'Space',
      windowsVirtualKeyCode: 32,
    });
  }
  return true;
}

async function waitForResponse(socket, id, before, ...kinds) {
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
  return response;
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

async function useTemporaryDirectory(prefix, exercise) {
  const temp = realpathSync(tmpdir());
  const root = realpathSync(mkdtempSync(join(temp, prefix)));
  try {
    return await exercise(root);
  } finally {
    const target = realpathSync(root);
    assert.equal(dirname(target), temp);
    assert.equal(target, root);
    rmSync(target, { recursive: true, maxRetries: 10, retryDelay: 250 });
    assert.ok(
      !existsSync(target),
      'The disposable fixture directory still exists',
    );
  }
}

function useBrowser(
  host,
  { executable, name, vendor, fillExtension, headless = true },
  exercise,
) {
  return useTemporaryDirectory('password-manager-enrollment-', async (root) => {
    const suffix = randomUUID().replaceAll('-', '');
    const hostName =
      fillExtension?.hostName ??
      `dev.localfirst.passwordmanager.enrollment_${suffix}`;
    if (fillExtension) {
      assert.match(
        hostName,
        /^dev\.localfirst\.passwordmanager\.fill_[a-f0-9]{32}$/,
      );
    }
    const registry = `HKCU\\SOFTWARE\\${vendor}\\NativeMessagingHosts\\${hostName}`;
    const pipe = `\\\\.\\pipe\\password-manager-synthetic-${suffix}`;
    const profile = join(root, 'profile');
    let extension;
    if (fillExtension) {
      const directory = join(root, 'extension');
      cpSync(fillExtension.directory, directory, { recursive: true });
      extension = unpackedExtension(directory);
    } else {
      extension = createExtension(root, hostName);
    }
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

    let browser;
    let debuggerDescriptor;

    async function launchBrowser() {
      const previous = debuggerDescriptor?.descriptor;
      debuggerDescriptor = undefined;
      browser = spawn(
        executable,
        [
          ...(headless ? ['--headless'] : []),
          '--no-first-run',
          '--disable-sync',
          '--disable-background-networking',
          '--disable-component-update',
          '--no-proxy-server',
          '--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1',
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
          windowsHide: headless,
        },
      );
      await once(browser, 'spawn');
      debuggerDescriptor = await waitFor(() => {
        assert.ok(
          isRunning(browser),
          `${name} exited before the debugger was ready`,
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
      }, `the isolated ${name} debugger`);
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

    async function usePage(
      exercise,
      url = `${extension.origin}enrollment.html`,
    ) {
      const { port } = debuggerDescriptor;
      const response = await fetch(
        `http://127.0.0.1:${port}/json/new?${encodeURIComponent(url)}`,
        { method: 'PUT', signal: AbortSignal.timeout(deadlineMs) },
      );
      assert.ok(response.ok);
      const page = await response.json();
      return useTarget(page, async (socket) => {
        await waitFor(
          () =>
            evaluate(
              socket,
              `location.href === ${JSON.stringify(url)} && document.readyState === 'complete'`,
            ),
          'the disposable fixture page',
        );
        return exercise(socket);
      });
    }

    async function targets() {
      const { port } = debuggerDescriptor;
      const response = await fetch(`http://127.0.0.1:${port}/json/list`, {
        signal: AbortSignal.timeout(deadlineMs),
      });
      assert.ok(response.ok);
      return response.json();
    }

    async function useTarget(page, exercise) {
      const { port } = debuggerDescriptor;
      const debuggerUrl = new URL(page.webSocketDebuggerUrl);
      assert.equal(debuggerUrl.origin, `ws://127.0.0.1:${port}`);
      assert.match(debuggerUrl.pathname, /^\/devtools\/page\/[a-f0-9-]+$/i);
      const socket = await openDebugger(debuggerUrl);
      try {
        return await exercise(socket);
      } finally {
        socket.close();
      }
    }

    if (fillExtension) requireUnregistered(registry);
    registerHost('add', registry, '/ve', '/t', 'REG_SZ', '/d', manifest);
    try {
      return await exercise({
        closeBrowser,
        extension,
        hostName,
        launchBrowser,
        name,
        pipe,
        processId: () => browser.pid,
        targets,
        usePage,
        useTarget,
      });
    } finally {
      try {
        if (isRunning(browser) && debuggerDescriptor) await closeBrowser();
      } finally {
        try {
          await stopChild(browser);
          assert.ok(
            !isRunning(browser),
            `The disposable ${name} process is still running`,
          );
        } finally {
          registerHost('delete', registry, '/f');
        }
      }
    }
  });
}

async function useDesktop(host, args, exercise) {
  const child = spawn(host, args, {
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

  async function receive(kind, peer) {
    const reply = await waitFor(
      () => {
        if (failure) throw failure;
        if (
          ![
            '--browser-shared-owner',
            '--browser-fill-owner',
            '--browser-save-owner',
          ].includes(args[0])
        )
          return replies.shift();
        const index = replies.findIndex(
          (reply) => reply.kind === kind && reply.peer === peer,
        );
        if (index >= 0) return replies.splice(index, 1)[0];
      },
      `the desktop ${peer ? `${peer} ` : ''}${kind} response (exit ${child.exitCode})`,
    );
    assert.equal(reply.kind, kind, 'Unexpected desktop response');
    return reply;
  }

  async function request(message, kind) {
    child.stdin.write(`${JSON.stringify(message)}\n`);
    const reply = await receive(kind, message.peer);
    if (message.op === 'stop') {
      await waitFor(() => !isRunning(child), 'the shared owner to exit');
      assert.equal(child.exitCode, 0);
    }
    return reply;
  }

  try {
    await once(child, 'spawn');
    return await exercise({ receive, request });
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

export {
  approval,
  click,
  command,
  evaluate,
  exchange,
  fingerprints,
  matchingFingerprints,
  pressButton,
  rawRequest,
  readResponse,
  supplyChain,
  useBrowser,
  useDesktop,
  useTemporaryDirectory,
  waitFor,
  waitForResponse,
};
