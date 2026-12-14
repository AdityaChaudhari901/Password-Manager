import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { command, evaluate, waitFor } from './fixtures.mjs';
import {
  enroll,
  press,
  runNativeJourney,
  targetAvailable,
  usePopup,
} from './native-wxt.mjs';

const submit = '#fixture-sign-in';
const offer = '[data-fixture-submission-offer]';
const confirm = '[data-fixture-save-confirm]';

function expectedBadge(popup, text) {
  return waitFor(
    () =>
      evaluate(
        popup,
        `(async () => {
      const [tab] = await chrome.tabs.query({active:true,currentWindow:true});
      if (tab?.id === undefined) return false;
      return await chrome.action.getBadgeText({tabId:tab.id}) === ${JSON.stringify(text)};
    })()`,
      ),
    text ? 'the Save badge' : 'the Save badge to clear',
  );
}

function state(popup, expected) {
  return waitFor(
    () =>
      evaluate(
        popup,
        `document.querySelector('[data-fixture-save-status]')?.dataset.state === ${JSON.stringify(expected)}`,
      ),
    `the ${expected} save state`,
  );
}

async function inspect(desktop, count, revision) {
  const result = await desktop.request({ op: 'save_state' }, 'save_state');
  assert.deepEqual(
    { count: result.count, revision: result.revision },
    { count, revision },
  );
}

async function submitSample(login, marker, keyboard) {
  const username = `synthetic-${marker}`;
  const password = `${username}-${randomBytes(8).toString('hex')}`;
  await command(login, 'Page.bringToFront');
  await evaluate(
    login,
    `(() => {
    document.querySelector('[autocomplete=username]').value = ${JSON.stringify(username)};
    document.querySelector('input[type=password]').value = ${JSON.stringify(password)};
    globalThis.fixtureSubmitCanceled = undefined;
    document.addEventListener('submit', event => {
      globalThis.fixtureSubmitCanceled = event.defaultPrevented;
    }, {once:true});
  })()`,
  );
  if (keyboard) {
    await evaluate(
      login,
      `document.querySelector(${JSON.stringify(submit)}).focus()`,
    );
    for (const type of ['keyDown', 'keyUp']) {
      await command(login, 'Input.dispatchKeyEvent', {
        type,
        key: 'Enter',
        code: 'Enter',
        windowsVirtualKeyCode: 13,
        ...(type === 'keyDown' && { text: '\r' }),
      });
    }
  } else {
    await press(login, targetAvailable(submit));
  }
  await waitFor(
    () => evaluate(login, 'globalThis.fixtureSubmitCanceled === true'),
    'the fixture submission to stay in the current document',
  );
  return password;
}

async function verifyOffer(popup) {
  await expectedBadge(popup, 'Save');
  await waitFor(
    () =>
      evaluate(
        popup,
        `document.querySelector(${JSON.stringify(offer)})?.textContent === 'Review current login'`,
      ),
    'the verified toolbar review action',
  );
}

async function write(desktop, peer, login, marker, update) {
  const password = await submitSample(login, marker, update);
  const current = update ? 1 : 0;
  await usePopup(peer.browser, login, async (popup) => {
    await verifyOffer(popup);
    await inspect(desktop, current, current || null);
    await press(popup, targetAvailable(offer));
    await state(popup, 'review');
    await expectedBadge(popup, '');
    await inspect(desktop, current, current || null);
    assert.equal(
      await evaluate(
        popup,
        `document.querySelector(${JSON.stringify(confirm)})?.dataset.fixtureSaveAction`,
      ),
      update ? 'update' : 'save',
    );
    assert.ok(
      await evaluate(
        popup,
        `(async () => {
      const [local, session] = await Promise.all([chrome.storage.local.get(null), chrome.storage.session.get(null)]);
      return !document.body.textContent.includes(${JSON.stringify(password)}) &&
        Object.keys(local).every(key => ['syntheticSiteMode','syntheticSavePrompts'].includes(key)) &&
        Object.keys(session).length === 0;
    })()`,
      ),
    );
    await evaluate(
      popup,
      `document.querySelector(${JSON.stringify(confirm)}).click()`,
    );
    await state(popup, 'review');
    await inspect(desktop, current, current || null);
    await press(popup, targetAvailable(confirm));
    await state(popup, update ? 'updated' : 'saved');
    await inspect(desktop, 1, current + 1);
  });
}

async function rejectChangedForm(desktop, peer, login, marker) {
  await submitSample(login, marker, false);
  await usePopup(peer.browser, login, async (popup) => {
    await verifyOffer(popup);
    await evaluate(
      login,
      `(() => {
      const field = document.querySelector('input[type=password]');
      field.replaceWith(field.cloneNode());
    })()`,
    );
    await expectedBadge(popup, '');
    await waitFor(
      () =>
        evaluate(popup, `!document.querySelector(${JSON.stringify(offer)})`),
      'the replaced form to invalidate the offer',
    );
    await inspect(desktop, 1, 2);
  });
}

async function rejectScriptedSubmission(desktop, peer, login) {
  await command(login, 'Page.bringToFront');
  await evaluate(
    login,
    `(() => {
    const button = document.querySelector(${JSON.stringify(submit)});
    button.form.addEventListener('submit', event => event.preventDefault());
    button.form.requestSubmit(button);
    button.click();
  })()`,
  );
  await usePopup(peer.browser, login, async (popup) => {
    await state(popup, 'ready');
    await expectedBadge(popup, '');
    assert.equal(
      await evaluate(
        popup,
        `Boolean(document.querySelector(${JSON.stringify(offer)}))`,
      ),
      false,
    );
    await inspect(desktop, 1, 2);
  });
}

await runNativeJourney(async ({ marker, peers, runOwner, useLoginPages }) => {
  const run = (callback) =>
    runOwner('--browser-save-owner', [marker], callback);
  const original = await run(async (desktop, { instance }) => {
    await desktop.request({ op: 'unlock' }, 'unlocked');
    for (const { browser, key } of peers) await enroll(browser, desktop, key);
    await useLoginPages(async ([firstPage, secondPage = firstPage]) => {
      const [first, second = first] = peers;
      await write(desktop, first, firstPage, marker, false);
      await write(desktop, second, secondPage, marker, true);
      await rejectChangedForm(desktop, second, secondPage, marker);
      await rejectScriptedSubmission(desktop, second, secondPage);
    });
    await desktop.request({ op: 'stop' }, 'stopped');
    return instance;
  });
  await run(async (desktop, { instance }) => {
    assert.notEqual(instance, original);
    await desktop.request({ op: 'unlock' }, 'unlocked');
    await inspect(desktop, 1, 2);
    await desktop.request({ op: 'stop' }, 'stopped');
  });
  console.log(
    `${peers.map(({ browser }) => browser.name).join(' and ')} verified mouse and keyboard offers, explicit save and update, form replacement and scripted submission denial, and durable restart.`,
  );
});
