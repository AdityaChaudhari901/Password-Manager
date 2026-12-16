import { createHash } from 'node:crypto';
import {
  copyFileSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  writeFileSync,
} from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const source = join(root, 'tests/native-ipc/browser');
const manifest = join(root, 'tests/native-messaging/status-manifest.json');
const { key } = JSON.parse(readFileSync(manifest, 'utf8'));
const id = createHash('sha256')
  .update(Buffer.from(key, 'base64'))
  .digest('hex')
  .slice(0, 32)
  .replace(/./g, (digit) =>
    String.fromCharCode(97 + Number.parseInt(digit, 16)),
  );
if (id !== 'ogkanpdkejoiioahbmlmekkojngacbfk')
  throw new Error('Unexpected public fixture extension identity');

const output = join(root, '.output');
mkdirSync(output, { recursive: true });
const folder = mkdtempSync(join(output, 'installed-status-'));
copyFileSync(manifest, join(folder, 'manifest.json'));
copyFileSync(join(source, 'enrollment.css'), join(folder, 'enrollment.css'));
for (const file of ['enrollment.html', 'enrollment.js']) {
  const text = readFileSync(join(source, file), 'utf8')
    .replaceAll('Synthetic browser enrollment', 'Installed status test')
    .replace(
      '__NATIVE_HOST_NAME__',
      'dev.localfirst.passwordmanager.status_probe',
    )
    .replace(
      'The synthetic vault is locked. Unlock it in the desktop fixture.',
      'Verified fixed reply: locked.',
    );
  writeFileSync(join(folder, file), text);
}
console.log(`Built disposable status extension ${id} in ${folder}`);
