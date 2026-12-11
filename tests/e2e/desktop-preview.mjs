import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';

const desktop = new URL('../../apps/desktop/', import.meta.url);
const require = createRequire(new URL('package.json', desktop));
const { build, createServer } = require('vite');
const root = fileURLToPath(desktop);
const edge = join(
  process.env['ProgramFiles(x86)'],
  'Microsoft/Edge/Application/msedge.exe',
);

const priorNodeEnv = process.env.NODE_ENV;
try {
  process.env.NODE_ENV = 'development';
  const result = await build({
    root,
    logLevel: 'error',
    build: { write: false },
  });
  const assets = [result].flat().flatMap(({ output }) => output);
  assert.ok(assets.some(({ type }) => type === 'chunk'));
  for (const asset of assets) {
    assert.doesNotMatch(asset.fileName, /(?:^|\/)preview-/);
    if (asset.type === 'chunk') {
      assert.doesNotMatch(
        asset.code,
        /Field Notes|Open sample vault|example\.test/,
      );
    }
  }
} finally {
  if (priorNodeEnv === undefined) delete process.env.NODE_ENV;
  else process.env.NODE_ENV = priorNodeEnv;
}

const profile = await mkdtemp(join(tmpdir(), 'pm-desktop-preview-'));
let server;
let browser;
let socket;
let serial = 0;
try {
  server = await createServer({ root, server: { port: 0, hmr: false } });
  await server.listen();
  const url = `http://127.0.0.1:${server.httpServer.address().port}/`;
  browser = spawn(
    edge,
    [
      '--headless',
      '--no-first-run',
      '--disable-sync',
      '--disable-background-networking',
      '--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1',
      '--remote-debugging-address=127.0.0.1',
      '--remote-debugging-port=0',
      `--user-data-dir=${profile}`,
      url,
    ],
    { windowsHide: true, stdio: 'ignore' },
  );
  await once(browser, 'spawn');

  async function waitFor(check, description) {
    for (let attempt = 0; attempt < 100; attempt += 1) {
      const result = await check();
      if (result) return result;
      await delay(75);
    }
    assert.fail(`Timed out waiting for ${description}`);
  }

  const port = await waitFor(async () => {
    try {
      return Number(
        (await readFile(join(profile, 'DevToolsActivePort'), 'utf8')).split(
          '\n',
        )[0],
      );
    } catch (error) {
      if (error.code !== 'ENOENT') throw error;
      return undefined;
    }
  }, 'Edge debugging port');
  const page = await waitFor(async () => {
    const response = await fetch(`http://127.0.0.1:${port}/json/list`, {
      signal: AbortSignal.timeout(3000),
    });
    return (await response.json()).find((target) => target.url === url);
  }, 'preview page');
  socket = new WebSocket(page.webSocketDebuggerUrl);
  await once(socket, 'open', { signal: AbortSignal.timeout(5000) });
  async function call(method, params) {
    const id = ++serial;
    const reply = await new Promise((resolve, reject) => {
      const signal = AbortSignal.timeout(5000);
      signal.addEventListener('abort', () => reject(signal.reason), {
        once: true,
      });
      socket.addEventListener(
        'message',
        function receive(event) {
          const message = JSON.parse(event.data);
          if (message.id !== id) return;
          socket.removeEventListener('message', receive);
          resolve(message);
        },
        { signal },
      );
      socket.send(JSON.stringify({ id, method, params }));
    });
    assert.ok(!reply.error, JSON.stringify(reply.error));
    return reply.result;
  }

  async function evaluate(expression) {
    const result = await call('Runtime.evaluate', {
      expression,
      returnByValue: true,
    });
    assert.ok(!result.exceptionDetails, result.exceptionDetails?.text);
    return result.result.value;
  }

  const text = (value) =>
    evaluate(`document.body.innerText.includes(${JSON.stringify(value)})`);
  const titled = (value) =>
    evaluate(
      `document.querySelector('h1')?.textContent === ${JSON.stringify(value)}`,
    );
  const focusedTitle = (value) =>
    evaluate(
      `document.activeElement.matches('h1') && document.activeElement.textContent === ${JSON.stringify(value)}`,
    );
  const select = (label) =>
    evaluate(
      `Array.from(document.querySelectorAll('button')).find(button => button.textContent.trim() === ${JSON.stringify(label)}).click()`,
    );
  async function press(key, windowsVirtualKeyCode, keyText) {
    await call('Input.dispatchKeyEvent', {
      type: 'keyDown',
      key,
      code: key,
      windowsVirtualKeyCode,
      text: keyText,
    });
    await call('Input.dispatchKeyEvent', {
      type: 'keyUp',
      key,
      code: key,
      windowsVirtualKeyCode,
    });
  }

  await waitFor(
    () => titled('Your passwords stay with you'),
    'preview welcome',
  );
  assert.equal(await text('Field Notes'), false);
  assert.equal(await evaluate('document.querySelectorAll("input").length'), 0);
  await press('Tab', 9);
  assert.equal(
    await evaluate('document.activeElement.textContent'),
    'Open sample vault',
  );
  await press('Enter', 13, '\r');
  await waitFor(
    () => focusedTitle('Sample vault'),
    'focus in the sample vault',
  );
  await evaluate('document.querySelector("input[type=search]").focus()');
  await call('Input.insertText', { text: 'FIELD' });
  await waitFor(
    () => evaluate('document.querySelectorAll("ul button").length === 1'),
    'filtered result',
  );
  await select('Field Notes');
  await waitFor(() => text('https://notes.example.test'), 'record details');
  await select('Lock preview');
  await waitFor(() => focusedTitle('Preview locked'), 'focus after lock');
  assert.equal(await text('notes.example.test'), false);
  await select('Open sample vault');
  await waitFor(() => titled('Sample vault'), 'reopened preview');
  assert.equal(
    await evaluate('document.querySelector("input[type=search]").value'),
    '',
  );
  assert.equal(await text('notes.example.test'), false);
  await call('Emulation.setDeviceMetricsOverride', {
    width: 360,
    height: 720,
    deviceScaleFactor: 1,
    mobile: false,
  });
  assert.equal(
    await evaluate('document.documentElement.scrollWidth <= window.innerWidth'),
    true,
  );
  assert.equal(
    await evaluate('localStorage.length + sessionStorage.length'),
    0,
  );
} finally {
  try {
    if (
      browser?.pid &&
      browser.exitCode === null &&
      browser.signalCode === null
    ) {
      const exited = once(browser, 'exit', {
        signal: AbortSignal.timeout(12000),
      });
      if (socket?.readyState === WebSocket.OPEN) {
        socket.send(JSON.stringify({ id: ++serial, method: 'Browser.close' }));
      } else {
        browser.kill();
      }
      await exited;
    }
  } finally {
    socket?.close();
    try {
      await server?.close();
    } finally {
      await rm(profile, {
        recursive: true,
        force: true,
        maxRetries: 12,
        retryDelay: 150,
      });
    }
  }
}

console.log(
  'Desktop preview and build exclusion with NODE_ENV=development passed.',
);
