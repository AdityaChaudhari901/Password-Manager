import { useEffect, useState } from 'react';
import { browser } from 'wxt/browser';
import { isFixtureLogin } from '../../autofill/fill-policy';
import { type FixtureScenario, fixtureScenarios } from '../../fixture-preview';
import {
  fixtureAccess as access,
  readFixturePreferences,
} from '../../fixture-settings';
import {
  enableFixture,
  FIXTURE_ORIGIN,
  readMode,
  restrictFixture,
  type SiteMode,
} from '../../site-access';
import { GeneratorPanel } from './generator-panel';
import { SavePreview } from './save-preview';
import './popup.css';

export function FixturePopup() {
  const [mode, setMode] = useState<SiteMode | 'loading' | 'unavailable'>(
    'loading',
  );
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState('');
  const [activeFixture, setActiveFixture] = useState(false);
  const [approval, setApproval] = useState<string>();
  const [fillNotice, setFillNotice] = useState('');
  const [scenario, setScenario] = useState<FixtureScenario>();
  const [saveContext, setSaveContext] = useState<number>();

  useEffect(() => {
    let sequence = 0;
    function refresh() {
      const request = ++sequence;
      setApproval(undefined);
      setFillNotice('');
      setSaveContext(undefined);
      void Promise.all([
        readMode(access),
        browser.tabs.query({ active: true, currentWindow: true }),
        readFixturePreferences(),
      ]).then(
        ([current, tabs, preferences]) => {
          if (request === sequence) {
            setMode(current);
            setScenario(preferences.scenario);
            const url = tabs[0]?.url ?? '';
            const ready =
              current === 'enabled' && preferences.scenario === 'ready';
            const supported = ready && isFixtureLogin(url);
            setActiveFixture(supported);
            if (
              preferences.savePrompts &&
              ready &&
              (supported || url === `${FIXTURE_ORIGIN}/signup`)
            ) {
              setSaveContext(request);
            }
            if (supported) {
              void browser.runtime.sendMessage({ op: 'fixture:prepare' }).then(
                (id) => {
                  if (request !== sequence) return;
                  if (typeof id === 'string') setApproval(id);
                  else
                    setFillNotice(
                      'No supported sign-in form was found. Reload the fixture and reopen the popup.',
                    );
                },
                () => {
                  if (request === sequence)
                    setFillNotice(
                      'Could not check the sign-in form. Reopen the popup to try again.',
                    );
                },
              );
            }
          }
        },
        () => {
          if (request === sequence) {
            setMode('unavailable');
            setScenario('host-unavailable');
            setActiveFixture(false);
          }
        },
      );
    }
    const refreshOnNavigation: Parameters<
      typeof browser.tabs.onUpdated.addListener
    >[0] = (_tabId, change, tab) => {
      if (
        tab.active &&
        (change.url !== undefined || change.status === 'loading')
      )
        refresh();
    };
    refresh();
    browser.storage.onChanged.addListener(refresh);
    browser.permissions.onAdded.addListener(refresh);
    browser.permissions.onRemoved.addListener(refresh);
    browser.tabs.onActivated.addListener(refresh);
    browser.tabs.onUpdated.addListener(refreshOnNavigation);
    return () => {
      sequence += 1;
      browser.storage.onChanged.removeListener(refresh);
      browser.permissions.onAdded.removeListener(refresh);
      browser.permissions.onRemoved.removeListener(refresh);
      browser.tabs.onActivated.removeListener(refresh);
      browser.tabs.onUpdated.removeListener(refreshOnNavigation);
    };
  }, []);

  async function fill(id: string) {
    setApproval(undefined);
    let filled = false;
    try {
      filled =
        (await browser.runtime.sendMessage({ op: 'fixture:fill', id })) ===
        true;
    } catch {
      // Navigation or a restarted worker can invalidate the approval.
    }
    setFillNotice(
      filled
        ? 'Sample login filled. You can submit the form.'
        : 'The form changed or approval expired. Reopen the popup to try again.',
    );
  }

  async function update(action: 'enable' | 'disabled' | 'blocked') {
    if (busy) return;
    setBusy(true);
    setNotice('');
    try {
      if (action === 'enable') {
        if (mode === 'disabled' && !(await enableFixture(access, mode))) {
          setNotice('Access was not enabled.');
        }
      } else {
        await restrictFixture(access, action);
      }
    } catch {
      setNotice(
        'Could not update access. Check the browser’s site permissions and try again.',
      );
    } finally {
      setBusy(false);
    }
  }

  return (
    <main className="fixture-popup">
      <header className="popup-heading">
        <div>
          <h1>Password Manager</h1>
          <p>Synthetic testing only</p>
        </div>
        <button
          className="quiet-button"
          type="button"
          onClick={() => {
            void browser.runtime
              .openOptionsPage()
              .catch(() =>
                setNotice(
                  'Could not open extension options. Try opening them from the extensions menu.',
                ),
              );
          }}
        >
          Options
        </button>
      </header>

      <section className="site-panel" aria-labelledby="vault-heading">
        <div className="site-header">
          <h2 id="vault-heading">Vault simulation</h2>
          <span
            className="vault-status"
            role="status"
            data-state={scenario ?? 'loading'}
          >
            {scenario ? fixtureScenarios[scenario] : 'Loading'}
          </span>
        </div>
        {scenario && scenario !== 'ready' && (
          <p className="site-description">
            Choose Ready in Options to try sample fill and save.
          </p>
        )}
      </section>

      <section className="site-panel" aria-labelledby="site-heading">
        <div className="site-header">
          <h2 id="site-heading">Fixture access</h2>
          <span className="site-status" data-state={mode} role="status">
            {mode}
          </span>
        </div>
        <code className="site-origin">{FIXTURE_ORIGIN}</code>
        {mode !== 'loading' && (
          <p className="site-description">
            {mode === 'unavailable'
              ? 'Site settings could not be read. Reopen the popup to try again.'
              : mode === 'blocked'
                ? 'This site is blocked. Unblock it before requesting access again.'
                : mode === 'enabled'
                  ? 'Reload the fixture to show the launcher beside its password field.'
                  : 'Enable access to run synthetic login tests on this local site.'}
          </p>
        )}
        <div className="site-actions" aria-busy={busy}>
          {(mode === 'disabled' || mode === 'enabled') && (
            <button
              type="button"
              className={mode === 'disabled' ? 'primary' : 'secondary'}
              disabled={busy}
              onClick={() =>
                void update(mode === 'disabled' ? 'enable' : 'disabled')
              }
            >
              {mode === 'disabled' ? 'Enable access' : 'Disable access'}
            </button>
          )}
          {mode !== 'loading' && mode !== 'unavailable' && (
            <button
              type="button"
              className="secondary"
              disabled={busy}
              onClick={() =>
                void update(mode === 'blocked' ? 'disabled' : 'blocked')
              }
            >
              {mode === 'blocked' ? 'Unblock site' : 'Block site'}
            </button>
          )}
        </div>
        <p className="site-notice" role="status">
          {notice}
        </p>
      </section>
      {activeFixture && mode === 'enabled' && (
        <section className="site-panel" aria-labelledby="selector-heading">
          <div className="site-header">
            <h2 id="selector-heading">Sample login</h2>
          </div>
          <p className="site-description">
            Fill the sample username and password on this fixture.
          </p>
          {approval && (
            <div className="site-actions">
              <button
                type="button"
                className="primary"
                onClick={(event) => {
                  if (event.nativeEvent.isTrusted) void fill(approval);
                }}
              >
                Fill sample login
              </button>
            </div>
          )}
          <p className="site-notice" role="status">
            {fillNotice}
          </p>
        </section>
      )}
      {saveContext !== undefined && (
        <SavePreview
          key={saveContext}
          onDisable={() => {
            setSaveContext(undefined);
            setNotice(
              'Save previews are off for the fixture. Turn them on in Options.',
            );
          }}
        />
      )}
      <GeneratorPanel />
    </main>
  );
}
