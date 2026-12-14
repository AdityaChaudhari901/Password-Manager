import assert from 'node:assert/strict';
import { createHash, randomBytes } from 'node:crypto';
import { command, evaluate, waitFor } from './fixtures.mjs';
import {
  choice,
  enroll,
  expectChoice,
  expectNativeFill,
  fixtureState,
  monitorWrites,
  press,
  reset,
  runNativeJourney,
  targetAvailable,
  usePopup,
} from './native-wxt.mjs';

const start = '[data-fixture-save-start]';
const confirm = '[data-fixture-save-confirm]';
const dismiss = '[data-fixture-save-dismiss]';
const never = '[data-fixture-save-never]';
const enable = '[data-fixture-save-enable]';
const status = '[data-fixture-save-status]';

function state(popup) {
  return evaluate(
    popup,
    `document.querySelector(${JSON.stringify(status)})?.dataset.state`,
  );
}

function expectState(popup, name) {
  return waitFor(
    async () => (await state(popup)) === name,
    `synthetic save state ${name}`,
  );
}

function click(popup, selector) {
  return press(popup, targetAvailable(selector));
}

function passwordFor(marker) {
  return `synthetic-${marker}-${randomBytes(8).toString('hex')}`;
}

async function populate(login, username, password) {
  await evaluate(
    login,
    `(() => {
    document.querySelector('[autocomplete=username]').value = ${JSON.stringify(username)};
    document.querySelector('input[type=password]').value = ${JSON.stringify(password)};
  })()`,
  );
}

async function inspect(desktop, count, revision) {
  const recorded = await desktop.request({ op: 'save_state' }, 'save_state');
  assert.deepEqual(
    { count: recorded.count, revision: recorded.revision },
    { count, revision },
  );
}

async function pauseCommit(desktop, popup, peer, at) {
  await desktop.request({ op: 'pause_save', peer, at }, 'armed');
  await click(popup, confirm);
  await desktop.receive('paused', peer);
}

async function review(popup, action, password) {
  await click(popup, start);
  await expectState(popup, 'review');
  assert.equal(
    await evaluate(
      popup,
      `document.querySelector('[data-fixture-save-action]')?.dataset.fixtureSaveAction`,
    ),
    action,
  );
  assert.ok(
    await evaluate(
      popup,
      `document.body.textContent.includes('http://127.0.0.1:4174')`,
    ),
  );
  assert.ok(
    await evaluate(
      popup,
      `!document.body.textContent.includes(${JSON.stringify(password)})`,
    ),
    'The review must never display the sample password',
  );
}

async function checkStorage(popup, password) {
  assert.ok(
    await evaluate(
      popup,
      `(async () => {
    const [local, session] = await Promise.all([chrome.storage.local.get(null), chrome.storage.session.get(null)]);
    const allowed = ['syntheticSiteMode', 'syntheticSavePrompts'];
    return Object.keys(local).every(key => allowed.includes(key)) && Object.keys(session).length === 0 &&
      !JSON.stringify(local).includes(${JSON.stringify(password)});
  })()`,
    ),
    'Only the fixture preferences may be persisted by the extension',
  );
}

async function checkFill(peer, login, username, password) {
  const digest = createHash('sha256')
    .update(`${username}:${password}`)
    .digest('hex');
  await reset(login);
  await usePopup(peer.browser, login, async (popup) => {
    await expectChoice(popup);
    await click(popup, choice);
    await waitFor(
      async () => (await fixtureState(popup)) === 'filled',
      'the saved synthetic login to fill',
    );
    await expectNativeFill(login, digest);
    await checkStorage(popup, password);
  });
  await reset(login);
}

async function exercise(desktop, peers, pages, marker) {
  const [first, second = first] = peers;
  const [firstPage, secondPage = firstPage] = pages;
  const username = `synthetic-${marker}`;
  const firstPassword = passwordFor(marker);
  const updatedPassword = passwordFor(marker);
  const laterPassword = passwordFor(marker);
  await inspect(desktop, 0, null);
  for (const { browser, key } of peers) await enroll(browser, desktop, key);

  await monitorWrites(firstPage);
  await populate(firstPage, 'invalid-fixture-user', 'invalid-fixture-input');
  await usePopup(first.browser, firstPage, async (popup) => {
    await click(popup, start);
    await expectState(popup, 'denied');
    await inspect(desktop, 0, null);
  });

  await populate(firstPage, username, firstPassword);
  await usePopup(first.browser, firstPage, async (popup) => {
    await expectState(popup, 'ready');
    await evaluate(
      popup,
      `document.querySelector(${JSON.stringify(start)}).click()`,
    );
    assert.equal(
      await state(popup),
      'ready',
      'A scripted review click must be ignored',
    );
    await review(popup, 'save', firstPassword);
    await desktop.receive('admitted', first.key);
    await inspect(desktop, 0, null);
    await click(popup, dismiss);
    await expectState(popup, 'ready');
    await inspect(desktop, 0, null);
  });

  for (const [change, restore] of [
    [
      'document.querySelector("input[type=password]").hidden=true',
      'document.querySelector("input[type=password]").hidden=false',
    ],
    [
      'document.forms[0].action="http://127.0.0.1:4175/login"',
      'document.forms[0].removeAttribute("action")',
    ],
  ]) {
    await usePopup(first.browser, firstPage, async (popup) => {
      await evaluate(firstPage, change);
      await click(popup, start);
      await expectState(popup, 'denied');
      await inspect(desktop, 0, null);
      await evaluate(firstPage, restore);
    });
  }

  await usePopup(first.browser, firstPage, (popup) =>
    review(popup, 'save', firstPassword),
  );
  await inspect(desktop, 0, null);

  await usePopup(first.browser, firstPage, async (popup) => {
    await review(popup, 'save', firstPassword);
    await populate(firstPage, username, laterPassword);
    await click(popup, confirm);
    await expectState(popup, 'denied');
    await inspect(desktop, 0, null);
  });

  await populate(firstPage, username, firstPassword);
  await usePopup(first.browser, firstPage, async (popup) => {
    await review(popup, 'save', firstPassword);
    await evaluate(
      popup,
      `document.querySelector(${JSON.stringify(confirm)}).click()`,
    );
    assert.equal(
      await state(popup),
      'review',
      'A scripted confirmation must be ignored',
    );
    await inspect(desktop, 0, null);
    await click(popup, confirm);
    await expectState(popup, 'saved');
    await inspect(desktop, 1, 1);
    await checkStorage(popup, firstPassword);
  });
  assert.equal(await evaluate(firstPage, 'globalThis.fixtureSubmissions'), 0);
  await checkFill(first, firstPage, username, firstPassword);

  await populate(secondPage, username, updatedPassword);
  await usePopup(second.browser, secondPage, async (popup) => {
    await review(popup, 'update', updatedPassword);
    if (second !== first) await desktop.receive('admitted', second.key);
    await click(popup, never);
    await expectState(popup, 'disabled');
    await inspect(desktop, 1, 1);
    await click(popup, enable);
    await expectState(popup, 'ready');
  });

  await usePopup(second.browser, secondPage, async (popup) => {
    await review(popup, 'update', updatedPassword);
    await click(popup, confirm);
    await expectState(popup, 'updated');
    await inspect(desktop, 1, 2);
    await checkStorage(popup, updatedPassword);
  });
  await checkFill(first, firstPage, username, updatedPassword);

  await populate(firstPage, username, laterPassword);
  await usePopup(first.browser, firstPage, async (popup) => {
    await review(popup, 'update', laterPassword);
    await pauseCommit(desktop, popup, first.key, 'admission');
    await evaluate(firstPage, 'history.replaceState({}, "", "/signup")');
    await desktop.receive('closed', first.key);
    await inspect(desktop, 1, 2);
    await evaluate(firstPage, 'history.replaceState({}, "", "/login")');
  });

  await enroll(first.browser, desktop, first.key);
  await usePopup(first.browser, firstPage, async (popup, target) => {
    await review(popup, 'update', laterPassword);
    await desktop.receive('admitted', first.key);
    await pauseCommit(desktop, popup, first.key, 'admission');
    await command(firstPage, 'Target.closeTarget', { targetId: target.id });
    await desktop.receive('closed', first.key);
    await inspect(desktop, 1, 2);
  });

  await enroll(first.browser, desktop, first.key);
  await usePopup(first.browser, firstPage, async (popup) => {
    await review(popup, 'update', laterPassword);
    await desktop.receive('admitted', first.key);
    await pauseCommit(desktop, popup, first.key, 'admission');
    await desktop.request({ op: 'lock' }, 'locked');
    await desktop.receive('closed', first.key);
    if (second !== first) await desktop.receive('closed', second.key);
    await expectState(popup, 'unknown');
    await desktop.request({ op: 'unlock' }, 'unlocked');
    await inspect(desktop, 1, 2);
  });

  await enroll(first.browser, desktop, first.key);
  await usePopup(first.browser, firstPage, async (popup) => {
    await review(popup, 'update', laterPassword);
    await desktop.receive('admitted', first.key);
    await pauseCommit(desktop, popup, first.key, 'admission');
    await inspect(desktop, 1, 2);
    await desktop.request({ op: 'revoke', peer: first.key }, 'revoked');
    await desktop.receive('closed', first.key);
    await expectState(popup, 'unknown');
    await inspect(desktop, 1, 2);
  });

  await enroll(first.browser, desktop, first.key);
  await usePopup(first.browser, firstPage, async (popup, target) => {
    await review(popup, 'update', laterPassword);
    await desktop.receive('admitted', first.key);
    await pauseCommit(desktop, popup, first.key, 'ack');
    await inspect(desktop, 1, 3);
    await command(firstPage, 'Target.closeTarget', { targetId: target.id });
    await desktop.receive('closed', first.key);
    await inspect(desktop, 1, 3);
  });
  await usePopup(first.browser, firstPage, (popup) =>
    expectState(popup, 'unknown'),
  );

  if (second !== first) {
    await enroll(second.browser, desktop, second.key);
    await checkFill(second, secondPage, username, laterPassword);
    await desktop.receive('admitted', second.key);
    const withdrawnPassword = passwordFor(marker);
    await populate(secondPage, username, withdrawnPassword);
    await usePopup(second.browser, secondPage, async (popup) => {
      await review(popup, 'update', withdrawnPassword);
      await pauseCommit(desktop, popup, second.key, 'admission');
      assert.equal(
        await evaluate(
          popup,
          `chrome.permissions.remove({origins:['http://127.0.0.1:4174/*']})`,
        ),
        true,
      );
      await desktop.receive('closed', second.key);
      await inspect(desktop, 1, 3);
    });
  }
  // Reload last because it also removes the ephemeral fixture content script.
  const interruptedPassword = passwordFor(marker);
  await populate(firstPage, username, interruptedPassword);
  await enroll(first.browser, desktop, first.key);
  await usePopup(first.browser, firstPage, async (popup) => {
    await review(popup, 'update', interruptedPassword);
    await desktop.receive('admitted', first.key);
    await pauseCommit(desktop, popup, first.key, 'admission');
    await evaluate(popup, 'setTimeout(() => chrome.runtime.reload(), 0)');
    await desktop.receive('closed', first.key);
    await inspect(desktop, 1, 3);
  });
  await desktop.request({ op: 'stop' }, 'stopped');
}

await runNativeJourney(async ({ marker, peers, runOwner, useLoginPages }) => {
  const run = (callback) =>
    runOwner('--browser-save-owner', [marker], callback);
  const initial = await run(async (desktop, { instance }) => {
    await desktop.request({ op: 'unlock' }, 'unlocked');
    await useLoginPages((pages) => exercise(desktop, peers, pages, marker));
    return instance;
  });
  await run(async (desktop, { instance }) => {
    assert.notEqual(instance, initial);
    await desktop.request({ op: 'unlock' }, 'unlocked');
    await inspect(desktop, 1, 3);
    await desktop.request({ op: 'stop' }, 'stopped');
  });
  console.log(
    `${peers.map(({ browser }) => browser.name).join(' and ')} verified explicit synthetic save and update, dismiss and Never, changed values, cancellation before admission, committed-but-lost acknowledgement, and durable restart.`,
  );
});
