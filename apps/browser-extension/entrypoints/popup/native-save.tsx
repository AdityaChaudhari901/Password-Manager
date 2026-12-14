import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { browser } from 'wxt/browser';
import type { SaveReview, SaveState } from '../../native-fixture/fill';
import {
  hasKeys,
  isFixtureId,
  isFixtureSaveAction,
} from '../../native-fixture/protocol';
import { FIXTURE_ORIGIN } from '../../site-access';

const notices: Record<SaveState, string> = {
  ready: '',
  saved: 'Synthetic login saved to the desktop vault.',
  updated: 'Synthetic login updated in the desktop vault.',
  dismissed: 'Save review dismissed.',
  disabled: 'Saving is off for this site.',
  denied:
    'The form or its review is unavailable. Check the fixture and start a new review.',
  locked: 'Unlock the desktop fixture vault before saving.',
  unavailable: 'Open Enrollment to approve a desktop fixture connection.',
  conflict:
    'The vault record changed. Check the record and start a new review.',
  unknown:
    'The vault may have saved this login. Check the desktop vault before trying again.',
};

function readReview(result: unknown): SaveReview | undefined {
  if (
    hasKeys(result, 'state', 'origin', 'token', 'action') &&
    result.state === 'review' &&
    result.origin === FIXTURE_ORIGIN &&
    isFixtureId(result.token) &&
    isFixtureSaveAction(result.action)
  ) {
    return {
      state: 'review',
      origin: result.origin,
      token: result.token,
      action: result.action,
    };
  }
}

export function NativeSave({
  active,
  enabled,
  ready,
  checkingFill,
  submissionOffer,
  invalidatedToken,
  previousSaveUnknown,
  onSaved,
}: {
  active: boolean;
  enabled: boolean;
  ready: boolean;
  checkingFill: boolean;
  submissionOffer?: string;
  invalidatedToken?: string;
  previousSaveUnknown: boolean;
  onSaved: () => void;
}) {
  const [review, setReview] = useState<SaveReview>();
  const [notice, setNotice] = useState<SaveState>('ready');
  const [busy, setBusy] = useState(false);
  const working = useRef(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const returnFocus = useRef(false);
  const reviewValid =
    !!review && active && ready && enabled && review.token !== invalidatedToken;
  const state = busy
    ? 'working'
    : reviewValid
      ? 'review'
      : notice === 'unknown'
        ? 'unknown'
        : !enabled
          ? 'disabled'
          : notice;

  useEffect(() => {
    if (review && !reviewValid) {
      setReview(undefined);
      setNotice('denied');
    }
  }, [review, reviewValid]);

  useEffect(() => {
    if (previousSaveUnknown) setNotice('unknown');
  }, [previousSaveUnknown]);

  useLayoutEffect(() => {
    if (reviewValid) {
      heading.current?.focus();
      returnFocus.current = true;
    } else if (
      returnFocus.current &&
      !busy &&
      ready &&
      !checkingFill &&
      document.visibilityState === 'visible' &&
      document.activeElement === document.body
    ) {
      trigger.current?.focus();
      returnFocus.current = false;
    }
  }, [reviewValid, busy, ready, checkingFill]);

  async function run(
    action: 'start' | 'confirm' | 'dismiss' | 'never' | 'enable',
  ) {
    if (working.current || !active || !ready) return;
    if (action === 'start' && checkingFill) return;
    if (action !== 'start' && action !== 'enable' && !reviewValid) return;
    working.current = true;
    setBusy(true);
    setReview(undefined);
    let next: SaveState = action === 'confirm' ? 'unknown' : 'denied';
    try {
      const result: unknown = await browser.runtime.sendMessage({
        ...(action === 'start' && submissionOffer
          ? { op: 'fixture:native-save-offer', offer: submissionOffer }
          : { op: `fixture:native-save-${action}` }),
        ...(review &&
          action !== 'start' &&
          action !== 'enable' && { token: review.token }),
        ...(review && action === 'confirm' && { action: review.action }),
      });
      const candidate = action === 'start' ? readReview(result) : undefined;
      if (candidate) {
        setReview(candidate);
        next = 'ready';
      } else if (
        hasKeys(result, 'state') &&
        typeof result.state === 'string' &&
        Object.hasOwn(notices, result.state)
      ) {
        next = result.state as SaveState;
      }
    } catch {
      // A lost reply after confirmation can leave the write outcome unknown.
    } finally {
      working.current = false;
      setNotice(next);
      setBusy(false);
      if (next === 'saved' || next === 'updated') onSaved();
    }
  }

  if (
    !active &&
    state !== 'working' &&
    state !== 'unknown' &&
    state !== 'denied'
  )
    return null;
  const status = ['locked', 'unavailable'].includes(state)
    ? 'denied'
    : state === 'dismissed'
      ? 'ready'
      : state;
  const reviewAction = review?.action === 'update' ? 'Update' : 'Save';

  return (
    <section
      className="site-panel save-preview native-save"
      data-reviewing={reviewValid || undefined}
      aria-labelledby="save-heading"
    >
      <h2 ref={heading} id="save-heading" tabIndex={-1}>
        {reviewValid || submissionOffer
          ? `${reviewAction} this login?`
          : 'Save login'}
      </h2>
      <p
        className="site-notice"
        role="status"
        data-fixture-save-status
        data-state={status}
      >
        {state === 'working'
          ? 'Checking the fixture…'
          : state === 'review'
            ? review?.action === 'update'
              ? 'Replace the saved password in your desktop vault.'
              : 'Keep a copy of this login in your desktop vault.'
            : state === 'ready' && submissionOffer
              ? 'Review the current sign-in form before saving.'
              : notices[state]}
      </p>
      {reviewValid && review ? (
        <>
          <dl className="preview-account">
            <dt>Site</dt>
            <dd>
              <code>{review.origin}</code>
            </dd>
            <dt>Username</dt>
            <dd>
              synthetic-<span aria-hidden="true">••••</span>
              <span className="sr-only">hidden</span>
            </dd>
            <dt>Password</dt>
            <dd>
              <span aria-hidden="true">••••••••</span>
              <span className="sr-only">Hidden password</span>
            </dd>
          </dl>
          <div className="site-actions native-save-actions">
            <button
              className="primary"
              type="button"
              data-fixture-save-confirm
              data-fixture-save-action={review.action}
              onClick={(event) => {
                if (event.nativeEvent.isTrusted) void run('confirm');
              }}
            >
              {reviewAction}
            </button>
            <button
              type="button"
              data-fixture-save-dismiss
              onClick={(event) => {
                if (event.nativeEvent.isTrusted) void run('dismiss');
              }}
            >
              Not now
            </button>
            <button
              className="native-save-never"
              type="button"
              data-fixture-save-never
              onClick={(event) => {
                if (event.nativeEvent.isTrusted) void run('never');
              }}
            >
              Never for this site
            </button>
          </div>
        </>
      ) : (
        active && (
          <div className="site-actions" aria-busy={busy}>
            {enabled ? (
              <button
                ref={trigger}
                type="button"
                data-fixture-save-start
                data-fixture-submission-offer={submissionOffer ? '' : undefined}
                className={submissionOffer ? 'primary' : undefined}
                disabled={busy || !ready || checkingFill}
                onClick={(event) => {
                  if (event.nativeEvent.isTrusted) void run('start');
                }}
              >
                {submissionOffer
                  ? 'Review current login'
                  : 'Save current login'}
              </button>
            ) : (
              <button
                ref={trigger}
                type="button"
                data-fixture-save-enable
                disabled={busy || !ready}
                onClick={(event) => {
                  if (event.nativeEvent.isTrusted) void run('enable');
                }}
              >
                Enable saving for this site
              </button>
            )}
          </div>
        )
      )}
    </section>
  );
}
