import assert from 'node:assert/strict';
import { readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { isAbsolute, join } from 'node:path';
import {
  approval,
  click,
  command,
  evaluate,
  exchange,
  fingerprints,
  matchingFingerprints,
  rawRequest,
  readResponse,
  supplyChain,
  useBrowser,
  useDesktop,
} from './fixtures.mjs';
import { sharedOwner } from './shared-owner.mjs';

assert.equal(process.platform, 'win32');
const [, , executable, ...flags] = process.argv;
const mode = flags.join(' ');
assert.ok(
  executable &&
    isAbsolute(executable) &&
    ['', '--shared-owner', '--shared-owner --idle'].includes(mode),
  'Usage: node tests/native-ipc/browser/edge.mjs <absolute fixture executable> [--shared-owner [--idle]]',
);

const chromeForTesting = process.env.PASSWORD_MANAGER_CHROME_FOR_TESTING;
if (mode) {
  assert.ok(
    chromeForTesting,
    '--shared-owner requires PASSWORD_MANAGER_CHROME_FOR_TESTING',
  );
}
if (chromeForTesting) assert.ok(isAbsolute(chromeForTesting));
const host = realpathSync(executable);
const edge = {
  executable:
    mode || !chromeForTesting
      ? realpathSync(
          join(
            process.env['ProgramFiles(x86)'],
            'Microsoft',
            'Edge',
            'Application',
            'msedge.exe',
          ),
        )
      : undefined,
  name: 'Edge',
  vendor: 'Microsoft\\Edge',
};
const chrome = chromeForTesting && {
  executable: realpathSync(chromeForTesting),
  name: 'Chrome for Testing',
  vendor: 'Google\\Chrome',
};

if (mode) {
  assert.notEqual(edge.executable, chrome.executable);
  await sharedOwner(host, edge, chrome, flags.includes('--idle'));
} else {
  await useBrowser(host, chrome || edge, smoke);
}

async function admit(socket, desktop) {
  await click(socket, 'approve', 'approved');
  assert.equal(await click(socket, 'ping', 'result'), 'pong');
  assert.equal(await click(socket, 'status', 'result'), 'synthetic');
  await desktop.receive('admitted');
}

async function smoke({
  closeBrowser,
  extension,
  hostName,
  launchBrowser,
  name,
  pipe,
  usePage,
}) {
  function useEnrollmentDesktop(exercise) {
    return useDesktop(
      host,
      ['--browser-enrollment-desktop', pipe],
      async (desktop) => {
        const offer = await desktop.request({ op: 'offer' }, 'offer');
        assert.equal(offer.role, 'service');
        matchingFingerprints(offer);
        return await exercise({ ...desktop, offer });
      },
    );
  }

  await launchBrowser();

  await useEnrollmentDesktop((desktop) =>
    usePage(async (socket) => {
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

  await useEnrollmentDesktop((desktop) =>
    usePage(async (socket) => {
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

  await useEnrollmentDesktop((desktop) =>
    usePage(async (socket) => {
      await exchange(socket, desktop);
      await click(socket, 'approve', 'approved');
      assert.equal(await click(socket, 'ping', 'denied', 'closed'), '');
      await desktop.request({ op: 'cancel' }, 'cancelled');
    }),
  );

  await useEnrollmentDesktop(async (desktop) => {
    const originalAdapterLeaf = await usePage(async (socket) => {
      const { desktopReview } = await exchange(socket, desktop);
      await desktop.request(approval(desktopReview), 'approved');
      await click(socket, 'approve', 'approved');
      await command(socket, 'Page.navigate', { url: 'about:blank' });
      return desktopReview.leaf;
    });

    await usePage(async (socket) => {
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

  const staleApproval = await useEnrollmentDesktop((desktop) =>
    usePage(async (socket) => {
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
  await launchBrowser();

  await useEnrollmentDesktop((desktop) =>
    usePage(async (socket) => {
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

  await useEnrollmentDesktop((desktop) =>
    usePage(async (socket) => {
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
    `${name} verified explicit enrollment, missing approval, malformed and swapped chains, cancellation, navigation, rejection of a replacement port, restart and update, stale approval, and desktop revocation.`,
  );
}
