import { browser } from 'wxt/browser';
import type { LoginFields } from '../autofill/detector';
import {
  fillFixtureLogin,
  getFixtureLogin,
  isFixtureSnapshotCurrent,
} from '../autofill/fill-form';
import { approvalLifetime } from '../autofill/fill-policy';
import { observeForms } from '../autofill/launcher';
import {
  hasKeys,
  isFixtureId,
  isFixtureValues,
} from '../native-fixture/protocol';
import { FIXTURE_MATCHES, isEnabledFixture } from '../site-access';

export default defineContentScript({
  matches: FIXTURE_MATCHES,
  registration: 'runtime',
  runAt: 'document_idle',
  main(ctx) {
    const nativeFixture = !!import.meta.env
      .PASSWORD_MANAGER_NATIVE_FIXTURE_HOST;
    let stop: (() => void) | undefined;
    let revision = 0;
    let intended:
      | { id: string; fields: LoginFields; expires: number }
      | undefined;
    const reset = () => {
      revision += 1;
      intended = undefined;
      stop?.();
      stop = undefined;
    };
    async function check(
      operation: 'fixture:check' | 'fixture:open',
    ): Promise<boolean> {
      if (
        !ctx.isValid ||
        window.top !== window ||
        !isEnabledFixture(
          location.href,
          'enabled',
          import.meta.env.MODE === 'development',
        )
      )
        return false;
      try {
        return (await browser.runtime.sendMessage(operation)) === true;
      } catch {
        return false;
      }
    }
    function refresh() {
      reset();
      const observed = revision;
      const documentUrl = location.href;
      void check('fixture:check').then((allowed) => {
        if (allowed && observed === revision && documentUrl === location.href) {
          stop = observeForms(() => check('fixture:open'));
        }
      });
    }
    browser.storage.onChanged.addListener(refresh);
    const handleFill: Parameters<
      typeof browser.runtime.onMessage.addListener
    >[0] = (message, sender, respond) => {
      if (
        !ctx.isValid ||
        sender.id !== browser.runtime.id ||
        sender.tab !== undefined ||
        sender.url !== `${browser.runtime.getURL('/')}background.js` ||
        !message ||
        typeof message.id !== 'string' ||
        message.id.length !== 36
      )
        return;
      if (message.op === 'fixture:prepare') {
        if (
          nativeFixture &&
          (!hasKeys(message, 'op', 'id') || !isFixtureId(message.id))
        )
          return;
        const fields = getFixtureLogin();
        intended = fields
          ? {
              id: message.id,
              fields,
              expires: performance.now() + approvalLifetime,
            }
          : undefined;
        respond(!!intended);
      } else if (nativeFixture) {
        const snapshot = intended;
        if (
          message.op === 'fixture:preflight' &&
          hasKeys(message, 'op', 'id')
        ) {
          const valid =
            !!snapshot &&
            message.id === snapshot.id &&
            performance.now() < snapshot.expires &&
            isFixtureSnapshotCurrent(snapshot.fields);
          if (!valid) intended = undefined;
          respond(valid);
        } else if (
          message.op === 'fixture:deliver' &&
          hasKeys(message, 'op', 'id', 'values')
        ) {
          intended = undefined;
          respond(
            !!snapshot &&
              message.id === snapshot.id &&
              performance.now() < snapshot.expires &&
              isFixtureValues(message.values) &&
              fillFixtureLogin(snapshot.fields, message.values),
          );
        }
      } else if (message.op === 'fixture:fill') {
        const snapshot = intended;
        intended = undefined;
        respond(
          !!snapshot &&
            message.id === snapshot.id &&
            performance.now() < snapshot.expires &&
            fillFixtureLogin(snapshot.fields, {
              username: 'sample-user',
              password: 'synthetic-fixture-password',
            }),
        );
      }
    };
    browser.runtime.onMessage.addListener(handleFill);
    window.addEventListener('pagehide', reset, { signal: ctx.signal });
    window.addEventListener(
      'pageshow',
      (event) => {
        if (event.persisted) refresh();
      },
      { signal: ctx.signal },
    );
    document.addEventListener(
      'visibilitychange',
      () => {
        if (document.visibilityState === 'hidden') intended = undefined;
      },
      { signal: ctx.signal },
    );
    window.navigation?.addEventListener('currententrychange', refresh, {
      signal: ctx.signal,
    });
    if (nativeFixture) {
      window.addEventListener('popstate', refresh, { signal: ctx.signal });
      window.addEventListener('hashchange', refresh, { signal: ctx.signal });
    }
    ctx.onInvalidated(() => {
      reset();
      browser.storage.onChanged.removeListener(refresh);
      browser.runtime.onMessage.removeListener(handleFill);
    });
    refresh();
  },
});
