import type { FixtureValues } from '../native-fixture/protocol';
import { findLoginFields, type LoginFields } from './detector';
import { isFixtureLogin, isLocalAction } from './fill-policy';

function isOnScreen(field: HTMLInputElement): boolean {
  const rect = field.getBoundingClientRect();
  return (
    document.elementFromPoint(
      rect.left + rect.width / 2,
      rect.top + rect.height / 2,
    ) === field
  );
}

export function getFixtureLogin():
  | (LoginFields & { destinations: (string | null)[] })
  | undefined {
  if (window.top !== window || !isFixtureLogin(location.href)) return;
  const fields = findLoginFields(document);
  if (!fields || !isOnScreen(fields.username) || !isOnScreen(fields.password))
    return;
  const base = document.baseURI;
  const action: string | null = Element.prototype.getAttribute.call(
    fields.form,
    'action',
  );
  if (action && !isLocalAction(action, base)) return;
  const destinations = [base, action];
  for (const control of document.querySelectorAll<
    HTMLInputElement | HTMLButtonElement
  >('input[formaction], button[formaction]')) {
    if (control.form !== fields.form) continue;
    const override = control.getAttribute('formaction');
    if (override === null || !isLocalAction(override, base)) return;
    destinations.push(override);
  }
  return { ...fields, destinations };
}

export function isFixtureSnapshotCurrent(intended: LoginFields): boolean {
  const current = getFixtureLogin();
  return (
    document.visibilityState === 'visible' &&
    current?.username === intended.username &&
    current.password === intended.password &&
    current.form === intended.form
  );
}

export function fillFixtureLogin(
  intended: LoginFields,
  values: FixtureValues,
): boolean {
  if (!isFixtureSnapshotCurrent(intended)) return false;

  // Write both fields before emitting events that can trigger page handlers.
  intended.username.value = values.username;
  intended.password.value = values.password;
  for (const field of [intended.username, intended.password]) {
    if (field.isConnected)
      field.dispatchEvent(new Event('input', { bubbles: true }));
  }
  return true;
}
