import { randomBytes } from 'node:crypto';
import { readFileSync, realpathSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { createInterface } from 'node:readline/promises';
import { evaluate } from '../tests/native-ipc/browser/fixtures.mjs';
import {
  enroll,
  runNativeJourney,
} from '../tests/native-ipc/browser/native-wxt.mjs';

function stagedFixture(input) {
  const output = join(realpathSync(new URL('../', import.meta.url)), '.output');
  const directory = realpathSync(resolve(input));
  const marker = /^windows-fixture-([a-f0-9]{32})$/.exec(
    basename(directory),
  )?.[1];
  if (
    !marker ||
    dirname(directory) !== output ||
    realpathSync(output) !== output
  )
    throw new Error(
      'Choose a package produced by the repository Windows fixture staging command.',
    );

  function packagePath(name) {
    const path = join(directory, name);
    if (realpathSync(path) !== path)
      throw new Error(
        'The staged fixture entries must stay in their original package.',
      );
    return path;
  }

  const hostName = `dev.localfirst.passwordmanager.fill_${marker}`;
  const descriptor = JSON.parse(
    readFileSync(packagePath('fixture.json'), 'utf8'),
  );
  if (
    descriptor.hostName !== hostName ||
    descriptor.transport !== 'transport.exe' ||
    descriptor.extension !== 'extension'
  )
    throw new Error(
      'The fixture descriptor does not match the staged package.',
    );

  return {
    hostName,
    transport: packagePath('transport.exe'),
    extension: packagePath('extension'),
  };
}

const [, , input, mode, extra] = process.argv;
if (!input || extra !== undefined || (mode !== undefined && mode !== '--both'))
  throw new Error(
    'Usage: pnpm demo:windows-fixture <staged package directory> [--both]',
  );
if (!process.stdin.isTTY)
  throw new Error('Open the disposable demo from an interactive terminal.');

const fixture = stagedFixture(input);
process.env.PASSWORD_MANAGER_NATIVE_FIXTURE_HOST = fixture.hostName;
const stop = new AbortController();
const interrupt = () => stop.abort();
process.on('SIGINT', interrupt);

try {
  const args = [
    fixture.transport,
    fixture.extension,
    mode === '--both' ? undefined : '--edge-only',
  ];
  await runNativeJourney(async ({ marker, peers, runOwner, useLoginPages }) => {
    if (stop.signal.aborted) return;
    await runOwner('--browser-save-owner', [marker], async (desktop) => {
      await desktop.request({ op: 'unlock' }, 'unlocked');
      for (const { browser, key } of peers) {
        if (stop.signal.aborted) return;
        await enroll(browser, desktop, key);
      }
      await useLoginPages(async (pages) => {
        for (const page of pages) {
          const username = `synthetic-${marker}`;
          const password = `${username}-${randomBytes(8).toString('hex')}`;
          await evaluate(
            page,
            `(() => {
            document.querySelector('[autocomplete=username]').value = ${JSON.stringify(username)};
            document.querySelector('input[type=password]').value = ${JSON.stringify(password)};
          })()`,
          );
        }
        const terminal = createInterface({
          input: process.stdin,
          output: process.stdout,
        });
        terminal.on('SIGINT', interrupt);
        console.log(
          'Select Sign in in the disposable tab, then open the toolbar to review and save the sample login.',
        );
        try {
          await terminal.question(
            'Press Enter to close the demo. It also closes after 90 seconds. ',
            {
              signal: AbortSignal.any([
                stop.signal,
                AbortSignal.timeout(90_000),
              ]),
            },
          );
        } catch (error) {
          if (error.name !== 'AbortError') throw error;
        } finally {
          terminal.close();
        }
      });
      await desktop.request({ op: 'stop' }, 'stopped');
    });
  }, args);
} finally {
  process.removeListener('SIGINT', interrupt);
}
