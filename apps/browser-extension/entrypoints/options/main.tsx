import { useEffect, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import {
  type FixturePreferences,
  fixtureScenarios,
  preferenceChanges,
  readScenario,
} from '../../fixture-preview';
import {
  readFixturePreferences,
  writeFixturePreferences,
} from '../../fixture-settings';
import '../popup/popup.css';

function FixtureOptions() {
  const [settings, setSettings] = useState<FixturePreferences>();
  const baseline = useRef<FixturePreferences>(undefined);
  const [notice, setNotice] = useState('Loading options…');
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    let active = true;
    void readFixturePreferences().then(
      (preferences) => {
        if (!active) return;
        baseline.current = preferences;
        setSettings(preferences);
        setNotice('');
      },
      () => {
        if (active)
          setNotice('Could not load options. Reload the page to try again.');
      },
    );
    return () => {
      active = false;
    };
  }, []);

  async function save() {
    const previous = baseline.current;
    if (!settings || !previous || saving) return;
    setSaving(true);
    setNotice('');
    try {
      const saved = await writeFixturePreferences(
        preferenceChanges(previous, settings),
      );
      baseline.current = saved;
      setSettings(saved);
      setNotice('Options saved.');
    } catch {
      setNotice('Could not save options. Try again.');
    } finally {
      setSaving(false);
    }
  }

  return (
    <main className="fixture-options">
      <header className="popup-heading">
        <div>
          <h1>Extension options</h1>
          <p>Synthetic testing only</p>
        </div>
      </header>
      {settings && (
        <form
          className="options-form"
          onSubmit={(event) => {
            event.preventDefault();
            void save();
          }}
        >
          <section className="site-panel" aria-labelledby="simulation-heading">
            <h2 id="simulation-heading">Vault simulation</h2>
            <p className="site-description">
              Preview how the popup behaves in each state.
            </p>
            <label className="options-field">
              Scenario
              <select
                disabled={saving}
                value={settings.scenario}
                onChange={(event) => {
                  setSettings({
                    ...settings,
                    scenario: readScenario(event.currentTarget.value),
                  });
                  setNotice('');
                }}
              >
                {Object.entries(fixtureScenarios).map(([value, label]) => (
                  <option key={value} value={value}>
                    {label}
                  </option>
                ))}
              </select>
            </label>
          </section>
          <section
            className="site-panel"
            aria-labelledby="save-options-heading"
          >
            <h2 id="save-options-heading">Save previews</h2>
            <label className="check-label">
              <input
                type="checkbox"
                disabled={saving}
                checked={settings.savePrompts}
                onChange={(event) => {
                  setSettings({
                    ...settings,
                    savePrompts: event.currentTarget.checked,
                  });
                  setNotice('');
                }}
              />
              Offer a save preview on the enabled fixture
            </label>
          </section>
          <div className="site-actions">
            <button className="primary" type="submit" disabled={saving}>
              Save options
            </button>
          </div>
        </form>
      )}
      <p className="site-notice" role="status">
        {notice}
      </p>
    </main>
  );
}

const root = document.getElementById('root');
if (root) createRoot(root).render(<FixtureOptions />);
