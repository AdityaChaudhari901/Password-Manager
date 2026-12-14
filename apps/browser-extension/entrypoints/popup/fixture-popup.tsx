import { useEffect, useRef, useState } from 'react';
import { browser } from 'wxt/browser';
import { isFixtureLogin } from '../../autofill/fill-policy';
import { type FixtureScenario, fixtureScenarios } from '../../fixture-preview';
import {
  fixtureAccess as access,
  readFixturePreferences,
} from '../../fixture-settings';
import type { FillState } from '../../native-fixture/fill';
import {
  enrollmentPagePath,
  type FixtureChoice,
  hasKeys,
  isFixtureChoice,
  isFixtureId,
  nativePopupPortName,
} from '../../native-fixture/protocol';
import {
  enableFixture,
  FIXTURE_ORIGIN,
  isFixtureIdentifier,
  readMode,
  restrictFixture,
  type SiteMode,
} from '../../site-access';
import { GeneratorPanel } from './generator-panel';
import { NativeSave } from './native-save';
import { SavePreview } from './save-preview';
import './popup.css';

const nativeFixture = !!import.meta.env.PASSWORD_MANAGER_NATIVE_FIXTURE_HOST;
const nativeNotices: Record<FillState, string> = {
  loading: 'Checking the sign-in form and desktop fixture.',
  ready: 'Select the synthetic login to fill this page.',
  locked:
    'Unlock the synthetic vault in the desktop fixture, then reopen the popup.',
  unavailable:
    'Open enrollment and approve a connection to the desktop fixture.',
  filled: 'Synthetic login filled. The form remains unsubmitted.',
  denied: 'The connection or form changed. Reopen the popup to try again.',
  unsupported:
    'No supported sign-in form was found. Reload the fixture and reopen the popup.',
  empty: 'The desktop fixture has no matching login.',
};

function isFillState(value: unknown): value is FillState {
  return typeof value === 'string' && Object.hasOwn(nativeNotices, value);
}

export function FixturePopup() {
  const [mode, setMode] = useState<SiteMode | 'loading' | 'unavailable'>(
    'loading',
  );
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState('');
  const [activeFixture, setActiveFixture] = useState(false);
  const [identifierStep, setIdentifierStep] = useState(false);
  const [approval, setApproval] = useState<string>();
  const [fillNotice, setFillNotice] = useState('');
  const [scenario, setScenario] = useState<FixtureScenario>();
  const [saveContext, setSaveContext] = useState<number>();
  const [nativeState, setNativeState] = useState<FillState>('loading');
  const [nativeChoice, setNativeChoice] = useState<FixtureChoice>();
  const [verifiedOrigin, setVerifiedOrigin] = useState<string>();
  const [toolbarConnected, setToolbarConnected] = useState(false);
  const [nativeSaveEnabled, setNativeSaveEnabled] = useState(true);
  const [submissionOffer, setSubmissionOffer] = useState<string>();
  const [invalidatedSaveToken, setInvalidatedSaveToken] = useState<string>();
  const [previousSaveUnknown, setPreviousSaveUnknown] = useState(false);
  const generation = useRef(0);
  const refreshRef = useRef<() => void>(undefined);

  useEffect(() => {
    let toolbarPort: ReturnType<typeof browser.runtime.connect> | undefined;
    let toolbarReady = false;
    let toolbarClosed = false;
    function refresh() {
      const request = ++generation.current;
      setApproval(undefined);
      setFillNotice('');
      setSaveContext(undefined);
      setIdentifierStep(false);
      if (nativeFixture) {
        setNativeState('loading');
        setNativeChoice(undefined);
        setVerifiedOrigin(undefined);
      }
      void Promise.all([
        readMode(access),
        browser.tabs.query({ active: true, currentWindow: true }),
        readFixturePreferences(),
      ]).then(
        ([current, tabs, preferences]) => {
          if (request === generation.current) {
            setMode(current);
            setScenario(preferences.scenario);
            setNativeSaveEnabled(preferences.savePrompts);
            const url = tabs[0]?.url ?? '';
            const ready =
              current === 'enabled' &&
              (nativeFixture || preferences.scenario === 'ready');
            const supported = ready && isFixtureLogin(url);
            setActiveFixture(supported);
            setIdentifierStep(
              current === 'enabled' &&
                tabs[0]?.incognito === false &&
                isFixtureIdentifier(url),
            );
            if (
              !nativeFixture &&
              preferences.savePrompts &&
              ready &&
              (supported || url === `${FIXTURE_ORIGIN}/signup`)
            ) {
              setSaveContext(request);
            }
            if (supported && nativeFixture) {
              if (!toolbarReady) {
                if (toolbarClosed) setNativeState('denied');
                return;
              }
              void browser.runtime
                .sendMessage({ op: 'fixture:native-prepare' })
                .then(
                  (result: unknown) => {
                    if (request !== generation.current) return;
                    if (
                      hasKeys(result, 'state', 'origin', 'choice') &&
                      result.state === 'ready' &&
                      result.origin === FIXTURE_ORIGIN &&
                      isFixtureChoice(result.choice)
                    ) {
                      setNativeChoice(result.choice);
                      setVerifiedOrigin(result.origin);
                      setNativeState('ready');
                    } else {
                      setNativeState(
                        hasKeys(result, 'state') && isFillState(result.state)
                          ? result.state
                          : 'denied',
                      );
                    }
                  },
                  () => {
                    if (request === generation.current)
                      setNativeState('denied');
                  },
                );
            } else if (supported) {
              void browser.runtime.sendMessage({ op: 'fixture:prepare' }).then(
                (id) => {
                  if (request !== generation.current) return;
                  if (typeof id === 'string') setApproval(id);
                  else
                    setFillNotice(
                      'No supported sign-in form was found. Reload the fixture and reopen the popup.',
                    );
                },
                () => {
                  if (request === generation.current)
                    setFillNotice(
                      'Could not check the sign-in form. Reopen the popup to try again.',
                    );
                },
              );
            }
          }
        },
        () => {
          if (request === generation.current) {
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
    if (nativeFixture) {
      const port = browser.runtime.connect({ name: nativePopupPortName });
      toolbarPort = port;
      port.onMessage.addListener((message: unknown) => {
        if (hasKeys(message, 'kind') && message.kind === 'ready') {
          toolbarReady = true;
          setToolbarConnected(true);
          refresh();
        } else if (
          hasKeys(message, 'kind', 'id') &&
          message.kind === 'submission-offer' &&
          (message.id === null || isFixtureId(message.id))
        ) {
          setSubmissionOffer(message.id ?? undefined);
        } else if (
          hasKeys(message, 'kind') &&
          message.kind === 'save-outcome-unknown'
        ) {
          setPreviousSaveUnknown(true);
        } else if (
          hasKeys(message, 'kind', 'token') &&
          message.kind === 'save-invalidated' &&
          isFixtureId(message.token)
        ) {
          setInvalidatedSaveToken(message.token);
        }
      });
      port.onDisconnect.addListener(() => {
        void browser.runtime.lastError;
        toolbarReady = false;
        toolbarClosed = true;
        setToolbarConnected(false);
        setSubmissionOffer(undefined);
        refresh();
      });
      void browser.tabs
        .query({ active: true, currentWindow: true })
        .then(([tab]) => {
          if (toolbarClosed || toolbarPort !== port) return;
          if (tab?.windowId === undefined || tab.incognito) {
            port.disconnect();
            return;
          }
          port.postMessage({ kind: 'bind', windowId: tab.windowId });
        })
        .catch(() => port.disconnect());
    }
    refreshRef.current = refresh;
    refresh();
    browser.storage.onChanged.addListener(refresh);
    browser.permissions.onAdded.addListener(refresh);
    browser.permissions.onRemoved.addListener(refresh);
    browser.tabs.onActivated.addListener(refresh);
    browser.tabs.onUpdated.addListener(refreshOnNavigation);
    return () => {
      generation.current += 1;
      refreshRef.current = undefined;
      toolbarPort?.disconnect();
      browser.storage.onChanged.removeListener(refresh);
      browser.permissions.onAdded.removeListener(refresh);
      browser.permissions.onRemoved.removeListener(refresh);
      browser.tabs.onActivated.removeListener(refresh);
      browser.tabs.onUpdated.removeListener(refreshOnNavigation);
    };
  }, []);

  async function fillNative(choice: FixtureChoice) {
    const request = ++generation.current;
    setNativeChoice(undefined);
    setNativeState('loading');
    let state: FillState = 'denied';
    try {
      const result: unknown = await browser.runtime.sendMessage({
        op: 'fixture:native-fill',
        choice: choice.id,
      });
      if (hasKeys(result, 'state') && isFillState(result.state))
        state = result.state;
    } catch {
      // A closed popup or restarted worker can invalidate the selection.
    }
    if (request === generation.current) setNativeState(state);
  }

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
          onClick={(event) => {
            if (!event.nativeEvent.isTrusted && nativeFixture) return;
            const view = nativeFixture
              ? browser.tabs.create({
                  url:
                    browser.runtime.getURL('/').slice(0, -1) +
                    enrollmentPagePath,
                })
              : browser.runtime.openOptionsPage();
            void view.catch(() =>
              setNotice(
                nativeFixture
                  ? 'Could not open fixture enrollment. Reopen the popup to try again.'
                  : 'Could not open extension options. Try opening them from the extensions menu.',
              ),
            );
          }}
        >
          {nativeFixture ? 'Enrollment' : 'Options'}
        </button>
      </header>

      {identifierStep && (
        <section
          className="site-panel"
          aria-labelledby="identifier-step-heading"
        >
          <h2 id="identifier-step-heading">Continue to the password step</h2>
          <code className="site-origin">{FIXTURE_ORIGIN}</code>
          <p className="site-description">
            Use Continue on the sign-in page, then open Password Manager beside
            the password field.
          </p>
        </section>
      )}
      {nativeFixture && (
        <NativeSave
          active={activeFixture && mode === 'enabled'}
          enabled={nativeSaveEnabled}
          ready={toolbarConnected}
          checkingFill={nativeState === 'loading'}
          submissionOffer={submissionOffer}
          invalidatedToken={invalidatedSaveToken}
          previousSaveUnknown={previousSaveUnknown}
          onSaved={() => refreshRef.current?.()}
        />
      )}
      {!nativeFixture && (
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
      )}

      <section className="site-panel" aria-labelledby="site-heading">
        <div className="site-header">
          <h2 id="site-heading">Fixture access</h2>
          <span className="site-status" data-state={mode} role="status">
            {mode}
          </span>
        </div>
        {!identifierStep && (
          <code className="site-origin">{FIXTURE_ORIGIN}</code>
        )}
        {mode !== 'loading' && !identifierStep && (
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
      {nativeFixture && activeFixture && mode === 'enabled' && (
        <section className="site-panel" aria-labelledby="native-login-heading">
          <div className="site-header">
            <h2 id="native-login-heading">Desktop fixture login</h2>
          </div>
          {verifiedOrigin && (
            <code className="site-origin" data-fixture-origin>
              {verifiedOrigin}
            </code>
          )}
          {nativeChoice && (
            <div className="site-actions">
              <button
                type="button"
                className="primary"
                data-fixture-choice
                onClick={(event) => {
                  if (event.nativeEvent.isTrusted)
                    void fillNative(nativeChoice);
                }}
              >
                Fill {nativeChoice.label}
              </button>
            </div>
          )}
          <p
            className="site-notice"
            role="status"
            data-fixture-fill-status
            data-state={nativeState}
          >
            {nativeNotices[nativeState]}
          </p>
        </section>
      )}
      {!nativeFixture && activeFixture && mode === 'enabled' && (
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
      {!nativeFixture && saveContext !== undefined && (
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
