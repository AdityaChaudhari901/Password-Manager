import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { reviewAction } from '../../fixture-preview';
import { setSavePrompts } from '../../fixture-settings';
import { FIXTURE_ORIGIN } from '../../site-access';

const reviewLifetime = 30_000;

export function SavePreview({ onDisable }: { onDisable: () => void }) {
  const [expires, setExpires] = useState<number>();
  const [hasSample, setHasSample] = useState(false);
  const [notice, setNotice] = useState('');
  const [busy, setBusy] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const wasReviewing = useRef(false);

  useLayoutEffect(() => {
    const reviewing = expires !== undefined;
    if (reviewing) {
      heading.current?.focus();
    } else if (
      wasReviewing.current &&
      document.visibilityState === 'visible' &&
      document.activeElement === document.body
    ) {
      trigger.current?.focus();
    }
    wasReviewing.current = reviewing;
  }, [expires]);

  useEffect(() => {
    if (expires === undefined) return;
    const timer = window.setTimeout(
      () => {
        setExpires(undefined);
        setNotice('Save preview expired. Open it again to continue.');
      },
      Math.max(0, expires - performance.now()),
    );
    function dismissWhenHidden() {
      if (document.visibilityState === 'hidden') setExpires(undefined);
    }
    document.addEventListener('visibilitychange', dismissWhenHidden);
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener('visibilitychange', dismissWhenHidden);
    };
  }, [expires]);

  function confirm() {
    const action = reviewAction(expires, hasSample, performance.now());
    setExpires(undefined);
    if (!action) {
      setNotice('Save preview expired. Open it again to continue.');
      return;
    }
    setHasSample(true);
    setNotice(
      action === 'save'
        ? 'Sample login saved for this preview.'
        : 'Sample login updated for this preview.',
    );
  }

  async function disable() {
    if (busy || !reviewAction(expires, hasSample, performance.now())) return;
    setBusy(true);
    try {
      await setSavePrompts(false);
      onDisable();
    } catch {
      setNotice('Could not change this preference. Try again.');
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="site-panel save-preview" aria-labelledby="save-heading">
      <h2 ref={heading} id="save-heading" tabIndex={-1}>
        Save preview
      </h2>
      {expires === undefined ? (
        <div className="site-actions">
          <button
            ref={trigger}
            type="button"
            onClick={(event) => {
              if (!event.nativeEvent.isTrusted) return;
              setNotice('');
              setExpires(performance.now() + reviewLifetime);
            }}
          >
            {hasSample ? 'Review sample update' : 'Review sample save'}
          </button>
        </div>
      ) : (
        <>
          <dl className="preview-account">
            <dt>Site</dt>
            <dd>
              <code>{FIXTURE_ORIGIN}</code>
            </dd>
            <dt>Username</dt>
            <dd>sample-user</dd>
            <dt>Password</dt>
            <dd>
              <span aria-hidden="true">••••••••</span>
              <span className="sr-only">Hidden password</span>
            </dd>
          </dl>
          <div className="site-actions" aria-busy={busy}>
            <button
              className="primary"
              type="button"
              disabled={busy}
              onClick={(event) => {
                if (event.nativeEvent.isTrusted) confirm();
              }}
            >
              {hasSample ? 'Update sample' : 'Save sample'}
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={() => {
                setExpires(undefined);
                setNotice('Save preview dismissed.');
              }}
            >
              Not now
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={(event) => {
                if (event.nativeEvent.isTrusted) void disable();
              }}
            >
              Never for this site
            </button>
          </div>
        </>
      )}
      <p className="site-notice" role="status">
        {notice}
      </p>
    </section>
  );
}
