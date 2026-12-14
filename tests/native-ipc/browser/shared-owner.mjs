import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import {
  approval,
  click,
  command,
  evaluate,
  exchange,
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
} from './fixtures.mjs';

async function offerFor(desktop, peer) {
  const offer = await desktop.request({ op: 'offer', peer }, 'offer');
  assert.equal(offer.role, 'service');
  matchingFingerprints(offer);
  return offer;
}

async function readStatus(socket, state) {
  if (state === 'unlocked') {
    assert.equal(await click(socket, 'status', 'result'), 'synthetic');
    return;
  }
  const before = await readResponse(socket);
  assert.equal(await click(socket, 'status', 'locked'), '');
  const feedback = await readResponse(socket);
  assert.equal(feedback.role, 'status');
  assert.equal(
    feedback.text,
    'The synthetic vault is locked. Unlock it in the desktop fixture.',
  );
  assert.equal(feedback.results, before.results);
}

async function enroll(desktop, peer, socket, state, staleDesktopApproval) {
  const offer = await offerFor(desktop, peer);
  const request = (message, kind) =>
    desktop.request({ ...message, peer }, kind);
  const { desktopReview } = await exchange(socket, { offer, request });
  if (staleDesktopApproval) {
    assert.notEqual(desktopReview.leaf, staleDesktopApproval.leaf);
    await request(staleDesktopApproval, 'denied');
  }
  await request(approval(desktopReview), 'approved');
  await click(socket, 'approve', 'approved');
  await readStatus(socket, state);
  await desktop.receive('admitted', peer);
  return { desktopApproval: approval(desktopReview), offer };
}

async function observeRetired(socket, before, requestStatus) {
  const current = await readResponse(socket);
  assert.equal(current.results, before.results);
  if (requestStatus && current.kind !== 'closed') {
    // A retired pipe can become visible only when the next native read occurs.
    await pressButton(socket, 'status');
  }
  await waitForResponse(socket, 'retired port', before, 'denied', 'closed');
  const closed = await waitFor(async () => {
    const reply = await readResponse(socket);
    return reply.kind === 'closed' ? reply : undefined;
  }, 'the retired browser port to close');
  assert.equal(closed.results, before.results);
}

async function pauseStatus(desktop, peer, socket) {
  await desktop.request({ op: 'pause_reply', peer }, 'armed');
  const before = await readResponse(socket);
  assert.ok(await pressButton(socket, 'status'));
  await desktop.receive('paused', peer);
  assert.deepEqual(
    await readResponse(socket),
    before,
    'The held result reached the browser',
  );
  return before;
}

async function rejectStaleApproval(desktop, socket, hostName, staleOffer) {
  const offer = await offerFor(desktop, 'edge');
  assert.notEqual(offer.leaf, staleOffer.leaf);
  // The raw path can submit the previous public fingerprints, which the consent page cannot do.
  await evaluate(
    socket,
    `globalThis.staleApprovalPort = chrome.runtime.connectNative(${JSON.stringify(hostName)})`,
  );
  try {
    const adapter = await rawRequest(socket, { op: 'offer' });
    assert.equal(adapter.kind, 'offer');
    assert.equal(adapter.role, 'adapter');
    const review = await rawRequest(socket, { op: 'import', pem: offer.pem });
    assert.equal(review.kind, 'review');
    assert.deepEqual(matchingFingerprints(review), matchingFingerprints(offer));
    assert.deepEqual(await rawRequest(socket, approval(staleOffer)), {
      kind: 'denied',
    });
    assert.deepEqual(await rawRequest(socket, { op: 'status' }), {
      kind: 'denied',
    });
  } finally {
    await evaluate(socket, 'globalThis.staleApprovalPort.disconnect()');
  }
}

async function verifyOwners(host, root, browsers, sockets, idle) {
  const [edge, chrome] = sockets;
  const args = [
    '--browser-shared-owner',
    root,
    ...browsers.map(({ pipe }) => pipe),
  ];
  const runOwner = (exercise) =>
    useDesktop(host, args, async (desktop) => {
      const { instance } = await desktop.receive('ready');
      assert.match(instance, /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i);
      const result = await exercise(desktop, instance);
      await desktop.request({ op: 'stop' }, 'stopped');
      return result;
    });
  const peers = [
    ['edge', edge],
    ['chrome', chrome],
  ];

  async function enrollBoth(desktop, state) {
    const edgeEnrollment = await enroll(desktop, 'edge', edge, state);
    const chromeEnrollment = await enroll(desktop, 'chrome', chrome, state);
    assert.notEqual(
      edgeEnrollment.desktopApproval.leaf,
      chromeEnrollment.desktopApproval.leaf,
    );
    return edgeEnrollment;
  }

  async function retireBoth(desktop, invalidate, pausedEdge) {
    const before = await Promise.all(sockets.map(readResponse));
    if (pausedEdge) assert.deepEqual(before[0], pausedEdge);
    await invalidate();
    await Promise.all(
      peers.map(async ([peer, socket], index) => {
        await observeRetired(socket, before[index], index !== 0 || !pausedEdge);
        await desktop.receive('closed', peer);
      }),
    );
  }

  const prior = await runOwner(async (desktop, instance) => {
    const control = (op, kind) => desktop.request({ op }, kind);
    await control('check_lease', 'lease_held');
    await enrollBoth(desktop, 'locked');
    await control('unlock', 'unlocked');
    await readStatus(edge, 'unlocked');
    await readStatus(chrome, 'unlocked');

    const heldForRelease = await pauseStatus(desktop, 'edge', edge);
    await desktop.request({ op: 'resume_reply', peer: 'edge' }, 'released');
    assert.equal(
      (await waitForResponse(edge, 'resumed status', heldForRelease, 'result'))
        .result,
      'synthetic',
    );

    const heldAtLock = await pauseStatus(desktop, 'edge', edge);
    await readStatus(chrome, 'unlocked');
    await retireBoth(desktop, () => control('lock', 'locked'), heldAtLock);
    const beforeRevoke = await enrollBoth(desktop, 'locked');
    await control('unlock', 'unlocked');

    const heldAtRevocation = await pauseStatus(desktop, 'edge', edge);
    await desktop.request({ op: 'revoke', peer: 'edge' }, 'revoked');
    await observeRetired(edge, heldAtRevocation, false);
    await desktop.receive('closed', 'edge');
    await readStatus(chrome, 'unlocked');
    const afterRevoke = await enroll(
      desktop,
      'edge',
      edge,
      'unlocked',
      beforeRevoke.desktopApproval,
    );

    const edgePage = await evaluate(edge, 'location.href');
    await pauseStatus(desktop, 'edge', edge);
    await command(edge, 'Page.navigate', { url: 'about:blank' });
    await desktop.receive('closed', 'edge');
    await readStatus(chrome, 'unlocked');
    await command(edge, 'Page.navigate', { url: edgePage });
    await waitFor(
      () =>
        evaluate(
          edge,
          `location.href === ${JSON.stringify(edgePage)} && document.readyState === 'complete'`,
        ),
      'the replacement trusted extension page',
    );
    await enroll(
      desktop,
      'edge',
      edge,
      'unlocked',
      afterRevoke.desktopApproval,
    );

    await retireBoth(desktop, () => control('session_lock', 'session_locked'));
    await control('unlock', 'denied');
    await enrollBoth(desktop, 'locked');
    await retireBoth(desktop, () => control('suspend', 'suspended'));
    await control('session_unlock', 'session_unlocked');
    await control('unlock', 'denied');
    await control('session_lock', 'session_locked');
    await control('resume', 'resumed');
    await control('unlock', 'denied');
    await control('session_unlock', 'session_unlocked');
    const priorEnrollment = await enrollBoth(desktop, 'locked');
    await control('unlock', 'unlocked');
    await readStatus(edge, 'unlocked');
    await readStatus(chrome, 'unlocked');
    return {
      instance,
      ...priorEnrollment,
      beforeStop: await Promise.all(sockets.map(readResponse)),
    };
  });

  await Promise.all(
    sockets.map((socket, index) =>
      observeRetired(socket, prior.beforeStop[index], true),
    ),
  );
  // Native approval and the previous public chain cannot revive a stopped owner.
  await click(edge, 'connect', 'offer');
  await supplyChain(edge, prior.offer.pem);
  await click(edge, 'import', 'review');
  await click(edge, 'approve', 'approved');
  await observeRetired(edge, await readResponse(edge), true);

  await runOwner(async (desktop, instance) => {
    assert.notEqual(instance, prior.instance);
    await rejectStaleApproval(desktop, edge, browsers[0].hostName, prior.offer);
    await enroll(desktop, 'edge', edge, 'locked', prior.desktopApproval);
    await enroll(desktop, 'chrome', chrome, 'locked');
    await desktop.request({ op: 'unlock' }, 'unlocked');
    await readStatus(edge, 'unlocked');
    await readStatus(chrome, 'unlocked');

    if (idle) {
      // Leave the owner untouched beyond its configured one-minute timeout.
      await retireBoth(desktop, () => delay(65_000));
      await enrollBoth(desktop, 'locked');
    }
  });
}

export async function sharedOwner(host, edge, chrome, idle) {
  await useTemporaryDirectory('password-manager-shared-owner-', (root) =>
    useBrowser(host, edge, async (edgeBrowser) => {
      await edgeBrowser.launchBrowser();
      await useBrowser(host, chrome, async (chromeBrowser) => {
        await chromeBrowser.launchBrowser();
        await edgeBrowser.usePage((edgeSocket) =>
          chromeBrowser.usePage((chromeSocket) =>
            verifyOwners(
              host,
              root,
              [edgeBrowser, chromeBrowser],
              [edgeSocket, chromeSocket],
              idle,
            ),
          ),
        );
      });
    }),
  );
  console.log(
    `Edge and Chrome for Testing verified shared lock, lease exclusion, per-peer revocation and reconnect, disconnect, injected Windows events, unavailable owner and restart, stale approval, and reply cancellation${idle ? ', including idle lock' : ''}.`,
  );
}
