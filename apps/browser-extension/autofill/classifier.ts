export interface Field {
  type: string;
  autocomplete: string;
  label: string;
  usable: boolean;
}

export type FormKind = 'login' | 'registration' | 'change-password' | 'unknown';

export function classifyForm(fields: Field[]): {
  kind: FormKind;
  passwordIndex: number;
} {
  let identity = false;
  const current: number[] = [];
  const fresh: number[] = [];
  for (const [index, field] of fields.entries()) {
    if (!field.usable) continue;
    const autocomplete = field.autocomplete
      .toLowerCase()
      .trim()
      .split(/\s+/)
      .at(-1);
    const unspecified =
      !autocomplete || autocomplete === 'off' || autocomplete === 'on';
    const label = field.label.toLowerCase().trim();
    if (
      (field.type === 'text' || field.type === 'email') &&
      (autocomplete === 'username' ||
        autocomplete === 'email' ||
        (unspecified &&
          /^(username|user name|email|email address)$/.test(label)))
    ) {
      identity = true;
    }
    if (field.type !== 'password') continue;
    if (
      autocomplete === 'current-password' ||
      (unspecified && label === 'password')
    ) {
      current.push(index);
    }
    if (
      autocomplete === 'new-password' ||
      (unspecified && label === 'new password')
    ) {
      fresh.push(index);
    }
  }
  const currentIndex = current[0];
  const freshIndex = fresh[0];
  if (current.length > 1 || fresh.length > 1) {
    return { kind: 'unknown', passwordIndex: -1 };
  }
  if (currentIndex !== undefined && freshIndex !== undefined) {
    return { kind: 'change-password', passwordIndex: freshIndex };
  }
  if (identity && currentIndex !== undefined) {
    return { kind: 'login', passwordIndex: currentIndex };
  }
  if (identity && freshIndex !== undefined) {
    return { kind: 'registration', passwordIndex: freshIndex };
  }
  return { kind: 'unknown', passwordIndex: -1 };
}
