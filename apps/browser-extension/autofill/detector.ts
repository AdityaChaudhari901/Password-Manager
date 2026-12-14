import { classifyForm, type Field } from './classifier';

const maxForms = 24;
const maxControls = 24;

function describe(input: HTMLInputElement): Field {
  const label =
    input.getAttribute('aria-label') ||
    input.labels?.[0]?.textContent ||
    input.name ||
    input.id;
  const rect = input.getBoundingClientRect();
  return {
    type: input.type,
    autocomplete: input.autocomplete,
    label: label.slice(0, 96),
    usable:
      input.isConnected &&
      !input.readOnly &&
      !input.matches(':disabled') &&
      !input.closest('[hidden], [inert], [aria-hidden="true"]') &&
      input.checkVisibility({
        opacityProperty: true,
        visibilityProperty: true,
      }) &&
      rect.width >= 16 &&
      rect.height >= 12,
  };
}

function* inspectForms(document: Document) {
  for (
    let index = 0;
    index < Math.min(document.forms.length, maxForms);
    index += 1
  ) {
    const form = document.forms.item(index);
    if (!form || form.elements.length > maxControls) continue;
    const inputs = Array.from(form.elements).filter(
      (element): element is HTMLInputElement =>
        element instanceof HTMLInputElement && form.contains(element),
    );
    const fields = inputs.map(describe);
    yield { form, inputs, fields, match: classifyForm(fields) };
  }
}

export function findPasswordFields(document: Document): HTMLInputElement[] {
  const targets: HTMLInputElement[] = [];
  for (const { inputs, match } of inspectForms(document)) {
    const target = inputs[match.passwordIndex];
    if (target) targets.push(target);
  }
  return targets;
}

export function findIdentifierFields(document: Document): HTMLInputElement[] {
  const forms = document.forms;
  const inputs = document.getElementsByTagName('input');
  if (forms.length !== 1 || inputs.length !== 1) return [];
  const form = forms.item(0);
  const input = inputs.item(0);
  if (
    !form ||
    !input ||
    !form.contains(input) ||
    input.form !== form ||
    input.autocomplete !== 'username' ||
    !['text', 'email'].includes(input.type) ||
    input.closest('[aria-disabled="true"]') ||
    !describe(input).usable
  )
    return [];
  return [input];
}

export interface LoginFields {
  form: HTMLFormElement;
  username: HTMLInputElement;
  password: HTMLInputElement;
}

export function findLoginFields(document: Document): LoginFields | undefined {
  if (document.forms.length > maxForms) return;
  let target: LoginFields | undefined;
  for (const { form, inputs, fields, match } of inspectForms(document)) {
    if (match.kind !== 'login') continue;
    if (target) return;
    // The fixture explicitly identifies its username field. Ambiguity blocks fill.
    const usernames = inputs.filter(
      (_, index) =>
        fields[index]?.usable && fields[index]?.autocomplete === 'username',
    );
    const username = usernames.length === 1 ? usernames[0] : undefined;
    const password = inputs[match.passwordIndex];
    if (!username || !password || !['text', 'email'].includes(username.type))
      return;
    target = { form, username, password };
  }
  return target;
}
