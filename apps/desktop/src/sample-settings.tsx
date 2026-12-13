import { type FormEvent, useEffect, useRef, useState } from 'react';

export type DesktopSettings = {
  theme: 'system' | 'light' | 'dark';
  idle_minutes: number;
};

export type LoadedSettings = { values: DesktopSettings; warning?: string };

export const defaultSettings: DesktopSettings = {
  theme: 'system',
  idle_minutes: 5,
};

function isTheme(value: unknown): value is DesktopSettings['theme'] {
  return value === 'system' || value === 'light' || value === 'dark';
}

export function isDesktopSettings(value: unknown): value is DesktopSettings {
  return (
    !!value &&
    typeof value === 'object' &&
    'theme' in value &&
    isTheme(value.theme) &&
    'idle_minutes' in value &&
    typeof value.idle_minutes === 'number' &&
    Number.isInteger(value.idle_minutes) &&
    value.idle_minutes >= 1 &&
    value.idle_minutes <= 60
  );
}

export function SampleSettings({
  settings,
  onBack,
  onSave,
}: {
  settings?: LoadedSettings;
  onBack: () => void;
  onSave: (values: DesktopSettings) => Promise<void>;
}) {
  const heading = useRef<HTMLHeadingElement>(null);
  const [saving, setSaving] = useState(false);
  const [message, setMessage] = useState('');
  const [error, setError] = useState('');

  useEffect(() => {
    heading.current?.focus();
  }, []);

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (saving) return;
    const form = new FormData(event.currentTarget);
    const values = {
      theme: form.get('theme'),
      idle_minutes: Number(form.get('idle_minutes')),
    };
    if (!isDesktopSettings(values)) {
      setMessage('');
      setError('Choose a theme and enter between 1 and 60 minutes.');
      return;
    }
    setSaving(true);
    setMessage('');
    setError('');
    try {
      await onSave(values);
      setMessage('Settings saved on this device.');
    } catch (failure) {
      setError(
        failure === 'LOCKED' || failure === 'STALE'
          ? 'The vault state changed. Keep the vault locked and try again.'
          : 'Settings could not be saved. Try again.',
      );
    } finally {
      setSaving(false);
    }
  }

  return (
    <section className="preview-intro sample-settings" aria-busy={saving}>
      <div className="preview-title">
        <h1 ref={heading} tabIndex={-1}>
          Settings
        </h1>
        <button type="button" disabled={saving} onClick={onBack}>
          Back to vault
        </button>
      </div>
      <p>These preferences are stored on this device.</p>
      {settings ? (
        <form
          onChange={() => {
            setMessage('');
            setError('');
          }}
          onSubmit={(event) => void save(event)}
        >
          <fieldset disabled={saving}>
            <legend>Desktop preferences</legend>
            <label>
              Theme
              <select name="theme" defaultValue={settings.values.theme}>
                <option value="system">Use system setting</option>
                <option value="light">Light</option>
                <option value="dark">Dark</option>
              </select>
            </label>
            <label>
              Auto-lock after inactivity (minutes)
              <input
                name="idle_minutes"
                type="number"
                min={1}
                max={60}
                step={1}
                defaultValue={settings.values.idle_minutes}
                aria-describedby="settings-idle-help"
                required
              />
            </label>
            <p id="settings-idle-help">
              Choose 1–60 minutes. The timeout applies the next time you unlock
              the vault. Windows session lock and sleep also lock the vault.
            </p>
          </fieldset>
          <button
            className="preview-primary"
            type="submit"
            aria-disabled={saving}
          >
            {saving ? 'Saving settings…' : 'Save settings'}
          </button>
        </form>
      ) : (
        <p role="status">Loading settings…</p>
      )}
      {settings?.warning && <p role="alert">{settings.warning}</p>}
      {error && <p role="alert">{error}</p>}
      {settings && <p role="status">{message}</p>}
    </section>
  );
}
