import assert from 'node:assert/strict';
import { command, evaluate, waitFor } from './fixtures.mjs';
import {
  choice,
  enroll,
  expectChoice,
  expectNativeFill,
  fixtureState,
  monitorWrites,
  noWrites,
  press,
  reset,
  runNativeJourney,
  targetAvailable,
  usePopup,
} from './native-wxt.mjs';

async function verify(desktop, peers, pages, digest) {
  for (const [index, peer] of peers.entries()) {
    const login = pages[index];
    await monitorWrites(login);
    await usePopup(peer.browser, login, async (popup) => {
      await expectChoice(popup);
      await desktop.receive('admitted', peer.key);
      await evaluate(
        popup,
        `document.querySelector(${JSON.stringify(choice)}).click()`,
      );
      assert.ok(
        await noWrites(login),
        'A scripted click must leave the form empty',
      );
      await press(popup, targetAvailable(choice));
      await waitFor(
        async () => (await fixtureState(popup)) === 'filled',
        'the native fill result',
      );
      await expectNativeFill(login, digest);
    });
    await reset(login);
  }

  const [{ browser: edgeBrowser, key }] = peers;
  const [edgePage, chromePage] = pages;
  for (const change of [
    'document.querySelector("input[type=password]").replaceWith(document.querySelector("input[type=password]").cloneNode())',
    'document.querySelector("input[type=password]").hidden=true',
    'document.forms[0].action="http://127.0.0.1:4175/login"',
  ]) {
    await usePopup(edgeBrowser, edgePage, async (popup) => {
      await expectChoice(popup);
      await evaluate(edgePage, change);
      await press(popup, targetAvailable(choice));
      await waitFor(
        async () => (await fixtureState(popup)) === 'denied',
        'the changed form to be rejected',
      );
      assert.ok(await noWrites(edgePage));
    });
    await reset(edgePage);
  }

  await usePopup(edgeBrowser, edgePage, async (popup) => {
    await expectChoice(popup);
    await desktop.request({ op: 'pause_reply', peer: key }, 'armed');
    await press(popup, targetAvailable(choice));
    await desktop.receive('paused', key);
    await evaluate(edgePage, 'history.replaceState({}, "", "/signup")');
    await waitFor(
      () =>
        evaluate(
          edgePage,
          `!document.querySelector('[data-synthetic-password-launcher]')`,
        ),
      'leaving the exact fixture route',
    );
    await evaluate(edgePage, 'history.replaceState({}, "", "/login")');
    await desktop.request({ op: 'resume_reply', peer: key }, 'released');
    await waitFor(async () => {
      if (popup.readyState !== WebSocket.OPEN) return true;
      return ['ready', 'denied', 'unsupported', 'unavailable'].includes(
        await fixtureState(popup),
      );
    }, 'the away-and-back navigation to cancel the held fill');
    assert.ok(await noWrites(edgePage));
  });

  await usePopup(edgeBrowser, edgePage, async (popup, target) => {
    await expectChoice(popup);
    await desktop.request({ op: 'pause_reply', peer: key }, 'armed');
    await press(popup, targetAvailable(choice));
    await desktop.receive('paused', key);
    await command(edgePage, 'Target.closeTarget', { targetId: target.id });
    await waitFor(
      async () =>
        !(await edgeBrowser.targets()).some(({ id }) => id === target.id),
      'the trusted surface to close',
    );
    await desktop.request({ op: 'resume_reply', peer: key }, 'released');
  });

  await usePopup(edgeBrowser, edgePage, async (popup) => {
    await expectChoice(popup);
    assert.ok(
      await noWrites(edgePage),
      'A closed popup must leave the form empty',
    );
    await desktop.request({ op: 'pause_reply', peer: key }, 'armed');
    await press(popup, targetAvailable(choice));
    await desktop.receive('paused', key);
    assert.ok(
      await noWrites(edgePage),
      'The browser must hold values until the native status check finishes',
    );
    await desktop.request({ op: 'revoke', peer: key }, 'revoked');
    await desktop.receive('closed', key);
    await waitFor(
      async () => ['denied', 'unavailable'].includes(await fixtureState(popup)),
      'revocation before browser delivery',
    );
    assert.ok(await noWrites(edgePage));
  });

  if (chromePage) {
    await usePopup(peers[1].browser, chromePage, async (popup) => {
      await expectChoice(popup);
      await press(popup, targetAvailable(choice));
      await waitFor(
        async () => (await fixtureState(popup)) === 'filled',
        'the independent peer to fill',
      );
      await expectNativeFill(chromePage, digest);
    });
  }

  await enroll(edgeBrowser, desktop, key);
  await usePopup(edgeBrowser, edgePage, async (popup) => {
    await expectChoice(popup);
    await desktop.receive('admitted', key);
    await desktop.request({ op: 'pause_fill', peer: key }, 'armed');
    await press(popup, targetAvailable(choice));
    await desktop.receive('paused', key);
    assert.ok(await noWrites(edgePage));
    await desktop.request({ op: 'lock' }, 'locked');
    await desktop.receive('closed', key);
    await waitFor(
      async () =>
        ['denied', 'locked', 'unavailable'].includes(await fixtureState(popup)),
      'lock before native publication',
    );
    assert.ok(await noWrites(edgePage));
  });

  await enroll(edgeBrowser, desktop, key);
  await usePopup(edgeBrowser, edgePage, async (popup) => {
    await desktop.receive('admitted', key);
    await waitFor(
      async () => (await fixtureState(popup)) === 'locked',
      'the shared owner to report locked',
    );
    assert.equal(
      await evaluate(
        popup,
        `document.querySelectorAll(${JSON.stringify(choice)}).length`,
      ),
      0,
    );
    assert.ok(await noWrites(edgePage));
  });

  await desktop.request({ op: 'unlock' }, 'unlocked');
  await usePopup(edgeBrowser, edgePage, async (popup) => {
    await expectChoice(popup);
    await desktop.request({ op: 'pause_reply', peer: key }, 'armed');
    await press(popup, targetAvailable(choice));
    await desktop.receive('paused', key);
    assert.equal(
      await evaluate(
        popup,
        `chrome.permissions.remove({origins:['http://127.0.0.1:4174/*']})`,
      ),
      true,
    );
    await desktop.request({ op: 'resume_reply', peer: key }, 'released');
    await waitFor(
      () =>
        evaluate(
          popup,
          `document.querySelector('.site-status')?.dataset.state === 'disabled'`,
        ),
      'withdrawn loopback permission',
    );
    assert.ok(await noWrites(edgePage));
  });

  if (!chromePage) {
    await desktop.request({ op: 'stop' }, 'stopped');
    return;
  }
  const { browser: chromeBrowser, key: chromeKey } = peers[1];
  await reset(chromePage);
  await enroll(chromeBrowser, desktop, chromeKey);
  await usePopup(chromeBrowser, chromePage, async (popup) => {
    await expectChoice(popup);
    await desktop.receive('admitted', chromeKey);
    await desktop.request({ op: 'pause_reply', peer: chromeKey }, 'armed');
    await press(popup, targetAvailable(choice));
    await desktop.receive('paused', chromeKey);
    await desktop.request({ op: 'stop' }, 'stopped');
    await waitFor(
      async () => ['denied', 'unavailable'].includes(await fixtureState(popup)),
      'native owner exit to cancel the held fill',
    );
    assert.ok(await noWrites(chromePage));
  });
}

await runNativeJourney(async ({ peers, runOwner, useLoginPages }) => {
  await runOwner('--browser-fill-owner', [], async (desktop) => {
    await desktop.request({ op: 'unlock' }, 'unlocked');
    const { digest } = await desktop.request({ op: 'seed' }, 'seeded');
    assert.ok(
      /^[a-f0-9]{64}$/.test(digest),
      'Owner must identify the generated sample',
    );
    for (const { browser, key } of peers) await enroll(browser, desktop, key);
    await useLoginPages((pages) => verify(desktop, peers, pages, digest));
  });
  console.log(
    `${peers.map(({ browser }) => browser.name).join(' and ')} verified native-only synthetic fill, form checks, no submission, and cancellation at both reply boundaries.`,
  );
});
