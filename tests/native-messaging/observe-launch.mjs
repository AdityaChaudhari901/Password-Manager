import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { realpathSync } from 'node:fs';
import { isAbsolute, join } from 'node:path';
import { evaluate, useBrowser } from '../native-ipc/browser/fixtures.mjs';

assert.equal(process.platform, 'win32');
const [, , mode, extra] = process.argv;
assert.ok(!extra && (!mode || mode === '--edge-only'), 'Use [--edge-only]');
const host = realpathSync(
  new URL('../../target/debug/native-messaging-probe.exe', import.meta.url),
);
const browsers = [
  {
    name: 'Edge',
    executable: realpathSync(
      join(
        process.env['ProgramFiles(x86)'],
        'Microsoft',
        'Edge',
        'Application',
        'msedge.exe',
      ),
    ),
    vendor: 'Microsoft\\Edge',
  },
];
if (mode !== '--edge-only') {
  const path = process.env.PASSWORD_MANAGER_CHROME_FOR_TESTING;
  assert.ok(isAbsolute(path ?? ''), 'Set PASSWORD_MANAGER_CHROME_FOR_TESTING');
  browsers.push({
    name: 'Chrome for Testing',
    executable: realpathSync(path),
    vendor: 'Google\\Chrome',
  });
}

for (const config of browsers) {
  await useBrowser(host, config, async (browser) => {
    await browser.launchBrowser();
    await browser.usePage(async (page) => {
      const reply = await evaluate(
        page,
        `new Promise((resolve, reject) => {
        const port = globalThis.identityProbePort =
          chrome.runtime.connectNative(${JSON.stringify(browser.hostName)});
        port.onDisconnect.addListener(() => reject(new Error('Synthetic probe disconnected')));
        port.onMessage.addListener(resolve);
        port.postMessage({version: 1, id: 1, op: 'ping', payload: {}});
      })`,
      );
      try {
        assert.ok(Number.isInteger(reply?.pid) && reply.pid > 0);
        assert.deepEqual(reply, {
          version: 1,
          id: 1,
          ok: true,
          result: 'pong',
          pid: reply.pid,
        });
        const evidence = JSON.parse(
          execFileSync(host, ['--observe-launch', String(reply.pid)], {
            encoding: 'utf8',
            timeout: 10_000,
            windowsHide: true,
          }),
        );
        assert.deepEqual(evidence, {
          package_identity: evidence.package_identity === true,
          app_container: evidence.app_container === true,
        });
        console.log(`${config.name} native host ${JSON.stringify(evidence)}`);
      } finally {
        await evaluate(page, 'globalThis.identityProbePort.disconnect()');
      }
    });
  });
}
