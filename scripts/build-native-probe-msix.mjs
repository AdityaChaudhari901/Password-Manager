import { execFileSync } from 'node:child_process';
import {
  copyFileSync,
  cpSync,
  mkdirSync,
  mkdtempSync,
  statSync,
} from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const [, , makeAppx = 'MakeAppx.exe', extra] = process.argv;
if (process.platform !== 'win32' || extra !== undefined)
  throw new Error(
    'Usage on Windows: node scripts/build-native-probe-msix.mjs [MakeAppx.exe path]',
  );

const repo = fileURLToPath(new URL('../', import.meta.url));
const probe = join(repo, 'target', 'debug', 'native-messaging-probe.exe');
if (!statSync(probe, { throwIfNoEntry: false })?.isFile())
  throw new Error(
    'Build the locked native-messaging-probe target in the default Cargo target directory first.',
  );

const output = join(repo, '.output');
mkdirSync(output, { recursive: true });
const root = mkdtempSync(join(output, 'native-probe-msix-'));
const payload = join(root, 'payload');
cpSync(join(repo, 'tests', 'native-messaging', 'msix'), payload, {
  recursive: true,
});
copyFileSync(probe, join(payload, 'native-messaging-probe.exe'));

const packageFile = join(root, 'PasswordManager.NativeProbe.msix');
execFileSync(makeAppx, ['pack', '/d', payload, '/p', packageFile, '/no'], {
  stdio: 'inherit',
  windowsHide: true,
});
if (!statSync(packageFile, { throwIfNoEntry: false })?.isFile())
  throw new Error('MakeAppx did not produce the unsigned probe package.');
console.log(`Built unsigned native probe package at ${packageFile}`);
