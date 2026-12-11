import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import {
  existsSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  rmSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { startFixtures } from '../fixtures/server.mjs';
import {
  auditPopup,
  checkFixtureRegression,
  launcherPoint,
  openWithKeyboard,
} from './fixture-regression.mjs';

assert.equal(process.platform, 'win32', 'This browser check uses Windows');
const args = process.argv.slice(2);
assert.ok(
  args.length === 0 || (args.length === 1 && args[0] === '--chrome'),
  'Use --chrome for installed Google Chrome',
);
const chrome = args[0] === '--chrome';
const browserName = chrome ? 'Chrome' : 'Edge';
const executable = chrome
  ? join(
      process.env.ProgramFiles,
      'Google',
      'Chrome',
      'Application',
      'chrome.exe',
    )
  : join(
      process.env['ProgramFiles(x86)'],
      'Microsoft',
      'Edge',
      'Application',
      'msedge.exe',
    );
assert.ok(
  existsSync(executable),
  `${browserName} is unavailable at ${executable}`,
);
const extension = realpathSync(
  fileURLToPath(
    new URL(
      '../../apps/browser-extension/.output/chrome-mv3-dev/',
      import.meta.url,
    ),
  ),
);
const id = Array.from(
  createHash('sha256').update(extension, 'utf16le').digest('hex').slice(0, 32),
  (d) => String.fromCharCode(97 + Number.parseInt(d, 16)),
).join('');
const popupUrl = `chrome-extension://${id}/popup.html`;
const temp = realpathSync(tmpdir());
const root = mkdtempSync(
  join(temp, `password-manager-m1-${browserName.toLowerCase()}-`),
);
console.log('Isolated smoke directory:', root);
const profile = join(root, 'profile');
const servers = [startFixtures(4174), startFixtures(4175)];
const browser = spawn(
  executable,
  [
    '--no-first-run',
    '--disable-sync',
    '--disable-background-networking',
    '--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1',
    '--remote-debugging-address=127.0.0.1',
    '--remote-debugging-port=0',
    `--user-data-dir=${profile}`,
    ...(chrome
      ? ['chrome://extensions']
      : [`--load-extension=${extension}`, 'about:blank']),
  ],
  { windowsHide: false, stdio: 'ignore' },
);

async function waitFor(check, description, timeout = 10000) {
  const deadline = Date.now() + timeout;
  while (Date.now() < deadline) {
    const result = await check();
    if (result) return result;
    await delay(100);
  }
  throw new Error(`Timed out: ${description}`);
}
const sockets = [];
try {
  await Promise.all([
    once(browser, 'spawn'),
    ...servers.map((s) => once(s, 'listening')),
  ]);
  const portFile = join(profile, 'DevToolsActivePort');
  const port = await waitFor(
    () =>
      existsSync(portFile) &&
      Number(readFileSync(portFile, 'utf8').split('\n')[0]),
    `${browserName} startup`,
  );
  const base = `http://127.0.0.1:${port}`;
  const targets = async () => (await fetch(`${base}/json/list`)).json();
  if (chrome) {
    console.log(
      `In the disposable Chrome window, enable Developer mode and use Load unpacked for: ${extension}`,
    );
    await waitFor(
      async () =>
        (await targets()).some(
          (target) =>
            target.type === 'service_worker' &&
            target.url === new URL('background.js', popupUrl).href,
        ),
      'manual Chrome Load unpacked',
      120000,
    );
  }
  async function connect(page) {
    const socket = new WebSocket(page.webSocketDebuggerUrl);
    sockets.push(socket);
    await once(socket, 'open', { signal: AbortSignal.timeout(5000) });
    const pending = new Map();
    socket.addEventListener('message', (event) => {
      const reply = JSON.parse(event.data);
      pending.get(reply.id)?.(reply);
    });
    let serial = 0;
    async function call(method, params = {}) {
      const id = ++serial;
      const reply = await new Promise((resolve, reject) => {
        const timer = setTimeout(() => {
          pending.delete(id);
          reject(new Error(`No debugger reply to ${method} on ${page.type}`));
        }, 10000);
        pending.set(id, (reply) => {
          clearTimeout(timer);
          pending.delete(id);
          resolve(reply);
        });
        socket.send(JSON.stringify({ id, method, params }));
      });
      assert.ok(!reply.error, JSON.stringify(reply.error));
      return reply.result;
    }
    async function evalJs(expression, userGesture = false) {
      const data = await call('Runtime.evaluate', {
        expression,
        userGesture,
        awaitPromise: true,
        returnByValue: true,
      });
      assert.ok(!data.exceptionDetails, JSON.stringify(data.exceptionDetails));
      return data.result.value;
    }
    return { call, evalJs, id: page.id };
  }
  async function open(url) {
    const target = await (
      await fetch(`${base}/json/new?about:blank`, {
        method: 'PUT',
        signal: AbortSignal.timeout(5000),
      })
    ).json();
    const page = await connect(target);
    const nav = await page.call('Page.navigate', { url });
    assert.ok(!nav.errorText, nav.errorText);
    await waitFor(
      () =>
        page.evalJs(
          'location.href === ' +
            JSON.stringify(url) +
            ' && document.readyState !== "loading"',
        ),
      url,
    );
    return page;
  }
  const click = (page, label) =>
    page.evalJs(
      'Array.from(document.querySelectorAll("button")).find(b=>b.textContent.trim()===' +
        JSON.stringify(label) +
        ').click()',
      true,
    );
  const mode = (page) =>
    page.evalJs('document.querySelector(".site-status")?.dataset.state');
  const count = (page) =>
    page.evalJs(
      'document.querySelectorAll("[data-synthetic-password-launcher]").length',
    );
  const expectCount = (page, n) =>
    waitFor(async () => (await count(page)) === n, `launcher count ${n}`);
  console.log('Browser ready');
  async function press(page, expression) {
    const point = await page.evalJs(expression);
    assert.ok(point, 'Visible click target');
    for (const type of ['mousePressed', 'mouseReleased']) {
      await page.call('Input.dispatchMouseEvent', {
        type,
        button: 'left',
        clickCount: 1,
        ...point,
      });
    }
  }
  const button = (label) =>
    `(()=>{const b=Array.from(document.querySelectorAll('button')).find(e=>e.textContent.trim()===${JSON.stringify(label)}); if (b && !b.disabled) {b.scrollIntoView({block:'nearest'});const r=b.getBoundingClientRect(); return {x:r.left+r.width/2,y:r.top+r.height/2};}})()`;
  const notice = (page, message) =>
    waitFor(
      () =>
        page.evalJs(
          `document.body.textContent.includes(${JSON.stringify(message)})`,
        ),
      message,
    );
  const loginUrl = 'http://127.0.0.1:4174/login';
  const login = await open(loginUrl);
  const setup = await open(popupUrl);
  await waitFor(
    async () => (await mode(setup)) === 'disabled',
    'initial disabled mode',
  );
  await setup.call('Page.bringToFront');
  const regressionFailures = [];
  try {
    await auditPopup(setup);
  } catch (error) {
    regressionFailures.push(error.message);
    console.log(error.message);
  }
  await setup.evalJs(
    'document.querySelector(".generator-panel summary").click()',
  );
  await waitFor(
    () => setup.evalJs(button('Generate password')),
    'generator ready',
  );
  await press(setup, button('Generate password'));
  await notice(setup, 'Password generated for this preview.');
  assert.ok(
    await setup.evalJs(
      '(()=>{const field=document.querySelector("#generated-password");return field.type==="password"&&field.value.length===20})()',
    ),
  );
  await press(setup, button('Show password'));
  assert.equal(
    await setup.evalJs('document.querySelector("#generated-password").type'),
    'text',
  );
  await press(setup, button('Clear'));
  assert.ok(
    await setup.evalJs(
      'document.querySelector("#generated-password").value===""',
    ),
  );
  await setup.evalJs(
    'document.querySelector(".generator-panel summary").click()',
  );
  await waitFor(
    () => setup.evalJs('!document.querySelector("#generated-password")'),
    'generator closed',
  );
  console.log(
    'Generator masks output, reveals on request, and clears on demand.',
  );
  await click(setup, 'Enable access');
  console.log(
    `If ${browserName} displays a permission prompt, allow access to the local fixture in the disposable window.`,
  );
  await waitFor(
    async () => (await mode(setup)) === 'enabled',
    'fixture grant',
    90000,
  );
  await waitFor(
    async () =>
      (await setup.evalJs('chrome.scripting.getRegisteredContentScripts()'))
        .length === 1,
    'registration',
  );
  assert.ok(
    await setup.evalJs(
      'chrome.scripting.getRegisteredContentScripts().then(scripts => scripts.length === 1 && scripts[0].allFrames === false)',
    ),
  );
  const other = await open('http://127.0.0.1:4175/login');
  await delay(250);
  assert.equal(await count(other), 0);
  assert.ok(
    !(await other.evalJs('document.body.textContent.includes("Save preview")')),
  );
  const options = await open(new URL('options.html', popupUrl).href);
  await waitFor(
    () => options.evalJs('document.querySelector("select")?.value==="ready"'),
    'default preview options',
  );
  await login.call('Page.bringToFront');
  async function reloadLogin() {
    await login.evalJs('globalThis.previousFixtureDocument = true');
    await login.call('Page.reload');
    await waitFor(
      () => login.evalJs('globalThis.previousFixtureDocument !== true'),
      'new login document',
    );
    await expectCount(login, 1);
  }
  await reloadLogin();
  regressionFailures.push(
    ...(await checkFixtureRegression(login, reloadLogin, waitFor)),
  );
  await login.evalJs(
    'globalThis.submissions=0;document.forms[0].addEventListener("submit", event => {submissions++;event.preventDefault();})',
  );
  const fillButton = button('Fill sample login');
  async function openSelector(page, keyboard) {
    await waitFor(() => page.evalJs(launcherPoint), 'clickable launcher');
    if (keyboard) await openWithKeyboard(page);
    else await press(page, launcherPoint);
    const target = await waitFor(
      async () =>
        (await targets()).find(
          (target) => target.url === popupUrl && target.id !== setup.id,
        ),
      'toolbar popup',
    );
    return connect(target);
  }
  async function ready(page, keyboard = false) {
    const popup = await openSelector(page, keyboard);
    await waitFor(() => popup.evalJs(fillButton), 'fill action').catch(
      async (error) => {
        console.log(
          'Popup body:',
          await popup.evalJs('document.body.textContent'),
        );
        throw error;
      },
    );
    return popup;
  }
  async function clearPopup(popup) {
    await login.call('Target.closeTarget', { targetId: popup.id });
    await waitFor(
      async () => !(await targets()).some((target) => target.id === popup.id),
      'toolbar popup close',
    );
    await login.call('Page.bringToFront');
  }
  const empty = (page) =>
    page.evalJs(
      '[...document.querySelectorAll("input")].every(input=>input.value==="")',
    );
  let popup = await ready(login, true);
  console.log('Keyboard tab order and accessible launcher verified.');
  assert.ok(await empty(login));
  assert.notEqual(
    typeof (await setup.evalJs(
      'chrome.runtime.sendMessage({op:"fixture:prepare"}).catch(()=>false)',
    )),
    'string',
    'An extension tab may not prepare a fill while the toolbar popup is open',
  );
  await popup.evalJs(
    `[...document.querySelectorAll('button')].find(e=>e.textContent.trim()==='Fill sample login').click()`,
  );
  assert.ok(await empty(login));
  await press(popup, fillButton);
  await waitFor(
    () =>
      popup.evalJs(
        'document.body.textContent.includes("Sample login filled.")',
      ),
    'success status',
  );
  assert.equal(
    await login.evalJs(
      'document.querySelector("[autocomplete=username]").value === "sample-user" && document.querySelector("input[type=password]").value === "synthetic-fixture-password" && submissions === 0',
    ),
    true,
  );
  console.log('Explicit fill and no submit verified.');
  await press(popup, button('Review sample save'));
  if (!(await popup.evalJs('document.activeElement.id==="save-heading"'))) {
    regressionFailures.push(
      'Opening the save review did not move focus into the review.',
    );
  }
  assert.ok(
    await popup.evalJs(
      'document.querySelector(".preview-account")?.textContent.includes("sample-user")',
    ),
  );
  await press(popup, button('Not now'));
  await notice(popup, 'Save preview dismissed.');
  if (
    !(await popup.evalJs(
      'document.activeElement.textContent.trim()==="Review sample save"',
    ))
  ) {
    regressionFailures.push(
      'Dismissing the save review did not restore focus to its trigger.',
    );
  }
  await press(popup, button('Review sample save'));
  await press(popup, button('Save sample'));
  await notice(popup, 'Sample login saved for this preview.');
  await press(popup, button('Review sample update'));
  await press(popup, button('Update sample'));
  await notice(popup, 'Sample login updated for this preview.');
  console.log(
    'Save preview supports masked review, cancellation, save, and update.',
  );
  await clearPopup(popup);
  const cases = [
    [
      'hidden field',
      'document.querySelector("input[type=password]").hidden=true',
    ],
    [
      'offscreen field',
      'document.querySelector("input[type=password]").style.marginLeft="200vw"',
    ],
    [
      'image submitter override',
      '(()=>{const form=document.forms[0];form.id="fixture-form";const submit=document.createElement("input");submit.type="image";submit.setAttribute("form","fixture-form");submit.setAttribute("formaction","http://127.0.0.1:4175/login");document.body.append(submit)})()',
    ],
    [
      'replaced field',
      '(()=>{const p=document.querySelector("input[type=password]");p.replaceWith(p.cloneNode())})()',
    ],
    [
      'form behind a modal',
      `(() => { const dialog=document.createElement('dialog'); dialog.textContent='Synthetic modal'; document.body.append(dialog); dialog.showModal(); })()`,
    ],
    [
      'changed form action',
      'document.forms[0].action="http://127.0.0.1:4175/login"',
    ],
    [
      'changed submitter override',
      'document.querySelector("button[type=submit]").setAttribute("formaction","http://127.0.0.1:4175/login")',
    ],
  ];
  for (const [name, change] of cases) {
    await reloadLogin();
    popup = await ready(login);
    await login.evalJs(change);
    await press(popup, fillButton);
    await waitFor(
      () =>
        popup.evalJs(
          'document.body.textContent.includes("The form changed or approval expired")',
        ),
      `${name} rejection`,
    );
    assert.ok(await empty(login));
    await clearPopup(popup);
    console.log('Rejected', name);
  }
  await reloadLogin();
  popup = await ready(login);
  async function prepare() {
    const id = await popup.evalJs(
      'chrome.runtime.sendMessage({op:"fixture:prepare"})',
    );
    assert.match(id, /^[a-f0-9-]{36}$/);
    return id;
  }
  const sendFill = (id) =>
    popup.evalJs(
      'chrome.runtime.sendMessage({op:"fixture:fill",id:' +
        JSON.stringify(id) +
        '})',
    );
  const stale = await prepare();
  await login.evalJs('history.pushState({},"","/outside-fixtures")');
  await expectCount(login, 0);
  await login.evalJs('history.back()');
  await expectCount(login, 1);
  assert.equal(await sendFill(stale), false);
  const beforeReload = await prepare();
  await reloadLogin();
  assert.equal(await sendFill(beforeReload), false);
  assert.ok(await empty(login));
  const fresh = await prepare();
  assert.equal(await sendFill(fresh), true);
  assert.equal(await sendFill(fresh), false);
  async function simulate(scenario) {
    await options.evalJs(
      `(()=>{const select=document.querySelector("select");select.value=${JSON.stringify(scenario)};select.dispatchEvent(new Event("change",{bubbles:true}))})()`,
    );
    await options.evalJs('document.querySelector("form").requestSubmit()');
    await notice(options, 'Options saved.');
    await waitFor(
      () =>
        popup.evalJs(
          `document.querySelector(".vault-status")?.dataset.state===${JSON.stringify(scenario)}`,
        ),
      `popup scenario ${scenario}`,
    );
  }
  const beforeLock = await prepare();
  for (const scenario of ['locked', 'host-unavailable', 'host-incompatible']) {
    await simulate(scenario);
    assert.equal(await sendFill(beforeLock), false);
    assert.notEqual(
      typeof (await popup.evalJs(
        'chrome.runtime.sendMessage({op:"fixture:prepare"})',
      )),
      'string',
    );
    assert.ok(!(await popup.evalJs(button('Review sample save'))));
  }
  await simulate('ready');
  assert.equal(await sendFill(beforeLock), false);
  await waitFor(
    () => popup.evalJs(button('Review sample save')),
    'save preview restored',
  );
  await press(popup, button('Review sample save'));
  await press(popup, button('Never for this site'));
  await notice(popup, 'Save previews are off for the fixture.');
  assert.ok(!(await popup.evalJs(button('Review sample save'))));
  await simulate('locked');
  await simulate('ready');
  assert.ok(!(await popup.evalJs(button('Review sample save'))));
  assert.ok(
    await options.evalJs(
      'chrome.storage.local.get(null).then(settings => settings.syntheticSavePrompts===false && Object.keys(settings).sort().join(",")==="syntheticPreviewScenario,syntheticSavePrompts,syntheticSiteMode")',
    ),
  );
  console.log(
    'Options drive the simulated lock and host states and retain only fixture preferences.',
  );
  const blocked = await prepare();
  await press(popup, button('Block site'));
  await waitFor(
    async () => (await mode(popup)) === 'blocked',
    'blocked status',
  );
  assert.equal(await sendFill(blocked), false);
  await expectCount(login, 0);
  console.log('Rejected same-URL reload, replay, and revoked site.');
  assert.ok(await empty(other));
  assert.deepEqual(regressionFailures, []);
  console.log('Synthetic fill safety checks passed.');
} catch (error) {
  console.error(error.stack);
  process.exitCode = 1;
} finally {
  for (const socket of sockets) socket.close();
  for (const server of servers) await server[Symbol.asyncDispose]();
  if (browser.pid && browser.exitCode === null && browser.signalCode === null) {
    const finished = once(browser, 'exit', {
      signal: AbortSignal.timeout(10000),
    });
    browser.kill();
    await finished;
  }
  assert.equal(dirname(root), temp);
  assert.equal(realpathSync(root), root);
  rmSync(root, {
    recursive: true,
    force: true,
    maxRetries: 4,
    retryDelay: 200,
  });
}
