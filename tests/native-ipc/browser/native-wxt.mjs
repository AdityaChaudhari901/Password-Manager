import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { once } from 'node:events';
import { readFileSync, realpathSync } from 'node:fs';
import { isAbsolute, join } from 'node:path';
import { launcherPoint } from '../../e2e/fixture-regression.mjs';
import { startFixtures } from '../../fixtures/server.mjs';
import {
  approval,
  click,
  command,
  evaluate,
  exchange,
  useBrowser,
  useDesktop,
  useTemporaryDirectory,
  waitFor,
} from './fixtures.mjs';

const loginUrl = 'http://127.0.0.1:4174/login';
const choice = '[data-fixture-choice]';
const fillStatus = '[data-fixture-fill-status]';
const fields = '[autocomplete=username], input[type=password]';
const targetAvailable = (selector) => `(() => {
  const button = document.querySelector(${JSON.stringify(selector)});
  if (!button || button.disabled) return;
  button.scrollIntoView({block:'nearest'});
  const bounds = button.getBoundingClientRect();
  if (bounds.width && bounds.height) return {
    x: bounds.left + bounds.width / 2, y: bounds.top + bounds.height / 2,
  };
})()`;

async function press(socket, expression) {
  const point = await waitFor(
    () => evaluate(socket, expression),
    'the trusted click target',
  );
  for (const type of ['mousePressed', 'mouseReleased']) {
    await command(socket, 'Input.dispatchMouseEvent', {
      type,
      button: 'left',
      clickCount: 1,
      ...point,
    });
  }
}

function fixtureState(popup) {
  return evaluate(
    popup,
    `document.querySelector(${JSON.stringify(fillStatus)})?.dataset.state`,
  );
}

function browserPermissionDialog(browser, accept) {
  const pid = browser.processId();
  assert.ok(Number.isSafeInteger(pid) && pid > 0);
  const script = `
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$pidFilter=[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ProcessIdProperty,[int]${pid})
$accept=${accept ? '$true' : '$false'}
$until=[DateTime]::UtcNow.AddSeconds(5)
do {
  $windows=[System.Windows.Automation.AutomationElement]::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children,$pidFilter)
  foreach($window in $windows) {
    $elements=$window.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
    $showsLoopback=$false
    $allow=$null
    foreach($element in $elements) {
      $state=$element.Current
      if ($state.Name -match '\\b127\\.0\\.0\\.1\\b') { $showsLoopback=$true }
      if ($state.Name -eq 'Allow' -and $state.IsEnabled -and $state.ControlType -eq [System.Windows.Automation.ControlType]::Button) { $allow=$element }
      if (!$accept -and $state.Name -match 'Allow|Cancel|127\\.0\\.0\\.1|Password Manager') { "$($state.ControlType.ProgrammaticName) $($state.Name)" }
    }
    if ($accept -and $showsLoopback -and $allow) {
      $invoke=$allow.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
      $invoke.Invoke()
      exit 0
    }
  }
  if ($accept) { Start-Sleep -Milliseconds 250 }
} while ($accept -and [DateTime]::UtcNow -lt $until)
`;
  return execFileSync(
    'powershell.exe',
    ['-NoProfile', '-STA', '-Command', script],
    {
      encoding: 'utf8',
      timeout: 10_000,
      windowsHide: true,
    },
  ).trim();
}

async function setUp(browser) {
  await browser.launchBrowser();
  await browser.usePage(async (tab) => {
    await command(tab, 'Page.bringToFront');
    // Access is granted through the extension's real permission button.
    const enableButton = `[...document.querySelectorAll('button')].find(
      node => node.textContent.trim() === 'Enable access' && !node.disabled,
    )`;
    try {
      await waitFor(
        () => evaluate(tab, `Boolean(${enableButton})`),
        'the Enable access button',
      );
    } catch (error) {
      const heading = await evaluate(
        tab,
        `document.querySelector('h1')?.textContent`,
      );
      const controls = await evaluate(
        tab,
        `[...document.querySelectorAll('button')].map(button => ({label:button.textContent.trim(), disabled:button.disabled}))`,
      );
      throw new Error(
        `${error.message} (heading ${heading}, controls ${JSON.stringify(controls)})`,
      );
    }
    // Match the existing Edge fixture's activation of the browser permission request.
    await evaluate(tab, `(${enableButton}).click()`, true);
    if (
      !(await evaluate(
        tab,
        `chrome.permissions.contains({origins:['http://127.0.0.1:4174/*']})`,
      ))
    ) {
      browserPermissionDialog(browser, true);
    }
    try {
      await waitFor(
        () =>
          evaluate(
            tab,
            `chrome.permissions.contains({origins:['http://127.0.0.1:4174/*']})`,
          ),
        'the optional loopback permission',
      );
    } catch (error) {
      const status = await evaluate(
        tab,
        `document.querySelector('.site-status')?.dataset.state`,
      );
      const notice = await evaluate(
        tab,
        `document.querySelector('.site-notice')?.textContent`,
      );
      throw new Error(
        `${error.message} in ${browser.name} (site ${status}, ${notice || 'no popup error'}, browser UI: ${browserPermissionDialog(browser, false) || 'unavailable'})`,
      );
    }
    await waitFor(
      () =>
        evaluate(
          tab,
          `chrome.scripting.getRegisteredContentScripts().then(scripts => scripts.length === 1 && scripts[0].allFrames === false)`,
        ),
      'the top-level fixture script',
    );
    assert.equal(
      await evaluate(
        tab,
        `document.querySelectorAll(${JSON.stringify(choice)}).length`,
      ),
      0,
    );
  }, `${browser.extension.origin}popup.html`);
}

function enroll(browser, desktop, peer) {
  return browser.usePage(async (page) => {
    await command(page, 'Page.bringToFront');
    const request = (message, kind) =>
      desktop.request({ ...message, peer }, kind);
    const offer = await request({ op: 'offer' }, 'offer');
    const { desktopReview } = await exchange(page, { offer, request });
    await request(approval(desktopReview), 'approved');
    await click(page, 'approve', 'approved');
  }, `${browser.extension.origin}fixture-enrollment.html`);
}

async function usePopup(browser, login, exercise) {
  await command(login, 'Page.bringToFront');
  const prior = new Set((await browser.targets()).map(({ id }) => id));
  await press(login, launcherPoint);
  const target = await waitFor(
    async () =>
      (await browser.targets()).find(
        ({ id, url }) =>
          !prior.has(id) && url === `${browser.extension.origin}popup.html`,
      ),
    `the ${browser.name} toolbar popup`,
  );
  try {
    await browser.useTarget(target, (socket) => exercise(socket, target));
  } finally {
    if ((await browser.targets()).some(({ id }) => id === target.id)) {
      await command(login, 'Target.closeTarget', { targetId: target.id });
    }
    await waitFor(
      async () => !(await browser.targets()).some(({ id }) => id === target.id),
      'the toolbar popup to close',
    );
  }
}

async function expectChoice(popup) {
  try {
    await waitFor(
      async () => (await fixtureState(popup)) === 'ready',
      'one ready native candidate',
    );
  } catch (error) {
    const status = await fixtureState(popup);
    const contexts = await evaluate(
      popup,
      `chrome.runtime.getContexts({contextTypes:['POPUP']}).then(items=>items.map(item=>({windowId:item.windowId, document:Boolean(item.documentId), incognito:item.incognito})))`,
    );
    const target = await evaluate(
      popup,
      `chrome.tabs.query({active:true,lastFocusedWindow:true}).then(([tab])=>({windowId:tab?.windowId, fixture:tab?.url===${JSON.stringify(loginUrl)}}))`,
    );
    throw new Error(
      `${error.message} (state ${status}, contexts ${JSON.stringify(contexts)}, target ${JSON.stringify(target)})`,
    );
  }
  assert.equal(
    await evaluate(
      popup,
      `document.querySelectorAll(${JSON.stringify(choice)}).length`,
    ),
    1,
  );
  assert.equal(
    await evaluate(
      popup,
      `document.querySelector('[data-fixture-origin]')?.textContent.trim()`,
    ),
    new URL(loginUrl).origin,
  );
}

async function monitorWrites(login) {
  await evaluate(
    login,
    `(() => {
    globalThis.fixtureWrites = 0;
    globalThis.fixtureSubmissions = 0;
    document.forms[0].addEventListener('input', () => { globalThis.fixtureWrites += 1; });
    document.forms[0].addEventListener('submit', event => {
      event.preventDefault();
      globalThis.fixtureSubmissions += 1;
    });
  })()`,
  );
}

async function reset(login) {
  await evaluate(login, 'globalThis.oldFixtureDocument = true');
  await command(login, 'Page.reload');
  await waitFor(
    () =>
      evaluate(
        login,
        'location.href === ' +
          JSON.stringify(loginUrl) +
          ' && !globalThis.oldFixtureDocument && document.readyState === "complete"',
      ),
    'a fresh login document',
  );
  await monitorWrites(login);
}

function noWrites(login) {
  return evaluate(
    login,
    `globalThis.fixtureWrites === 0 && globalThis.fixtureSubmissions === 0 &&
    [...document.querySelectorAll(${JSON.stringify(fields)})].every(field => field.value === '')`,
  );
}

async function expectNativeFill(login, digest) {
  assert.ok(
    await evaluate(
      login,
      `(async () => {
    const [username, password] = document.querySelectorAll(${JSON.stringify(fields)});
    if (!username.value || !password.value || globalThis.fixtureWrites !== 2 || globalThis.fixtureSubmissions !== 0) return false;
    const bytes = new TextEncoder().encode(username.value + ':' + password.value);
    const result = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
    return [...result].map(byte => byte.toString(16).padStart(2, '0')).join('') === ${JSON.stringify(digest)};
  })()`,
    ),
    'The fixture page should contain exactly the native sample and remain unsubmitted',
  );
}

async function runNativeJourney(exercise, args = process.argv.slice(2)) {
  assert.equal(process.platform, 'win32');
  const [binary, directory, mode] = args;
  assert.ok(
    isAbsolute(binary ?? '') &&
      isAbsolute(directory ?? '') &&
      (!mode || mode === '--edge-only'),
    'Provide <absolute Rust exe> <absolute WXT build> [--edge-only]',
  );
  const hostName = process.env.PASSWORD_MANAGER_NATIVE_FIXTURE_HOST;
  assert.match(
    hostName ?? '',
    /^dev\.localfirst\.passwordmanager\.fill_[a-f0-9]{32}$/,
  );
  const fillExtension = { directory: realpathSync(directory), hostName };
  const manifest = JSON.parse(
    readFileSync(join(fillExtension.directory, 'manifest.json')),
  );
  assert.ok(manifest.permissions?.includes('nativeMessaging'));
  assert.equal(manifest.incognito, 'not_allowed');
  assert.deepEqual(manifest.optional_host_permissions, [
    'http://127.0.0.1:4174/*',
  ]);
  assert.equal(manifest.host_permissions?.length ?? 0, 0);
  const executable = realpathSync(binary);
  const edge = {
    executable: realpathSync(
      join(
        process.env['ProgramFiles(x86)'],
        'Microsoft',
        'Edge',
        'Application',
        'msedge.exe',
      ),
    ),
    name: 'Edge',
    vendor: 'Microsoft\\Edge',
    fillExtension,
    headless: false,
  };
  const chromePath = process.env.PASSWORD_MANAGER_CHROME_FOR_TESTING;
  assert.ok(
    mode === '--edge-only' || isAbsolute(chromePath ?? ''),
    'Set PASSWORD_MANAGER_CHROME_FOR_TESTING to run both browsers',
  );
  const chrome = mode !== '--edge-only' && {
    executable: realpathSync(chromePath),
    name: 'Chrome for Testing',
    vendor: 'Google\\Chrome',
    fillExtension,
    headless: false,
  };
  const marker = hostName.slice(-32);
  const server = startFixtures(4174);
  try {
    await once(server, 'listening');
    await useTemporaryDirectory('password-manager-shared-owner-', (root) =>
      useBrowser(executable, edge, async (edgeBrowser) => {
        async function journey(chromeBrowser) {
          const peers = [{ browser: edgeBrowser, key: 'edge' }];
          if (chromeBrowser)
            peers.push({ browser: chromeBrowser, key: 'chrome' });
          for (const { browser } of peers) await setUp(browser);
          const sparePipe = edgeBrowser.pipe.replace(
            /.$/,
            edgeBrowser.pipe.endsWith('0') ? '1' : '0',
          );
          function runOwner(role, extra, callback) {
            return useDesktop(
              executable,
              [
                role,
                root,
                edgeBrowser.pipe,
                chromeBrowser?.pipe ?? sparePipe,
                ...extra,
              ],
              async (desktop) => {
                const ready = await desktop.receive('ready');
                return callback(desktop, ready);
              },
            );
          }
          function useLoginPages(callback) {
            return edgeBrowser.usePage(
              (edgePage) =>
                chromeBrowser
                  ? chromeBrowser.usePage(
                      (chromePage) => callback([edgePage, chromePage]),
                      loginUrl,
                    )
                  : callback([edgePage]),
              loginUrl,
            );
          }
          return exercise({ peers, marker, runOwner, useLoginPages });
        }
        if (chrome) await useBrowser(executable, chrome, journey);
        else await journey();
      }),
    );
  } finally {
    await server[Symbol.asyncDispose]();
  }
}

export {
  choice,
  enroll,
  expectChoice,
  expectNativeFill,
  fields,
  fixtureState,
  loginUrl,
  monitorWrites,
  noWrites,
  press,
  reset,
  runNativeJourney,
  targetAvailable,
  usePopup,
};
