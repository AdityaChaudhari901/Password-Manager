import { browser } from 'wxt/browser';
import { findIdentifierFields, type LoginFields } from '../autofill/detector';
import {
  fillFixtureLogin,
  getFixtureLogin,
  isFixtureSnapshotCurrent,
} from '../autofill/fill-form';
import { approvalLifetime } from '../autofill/fill-policy';
import { observeForms } from '../autofill/launcher';
import { observeFixtureSubmission } from '../autofill/submission';
import {
  hasKeys,
  isFixtureId,
  isFixtureSaveValues,
  isFixtureValues,
} from '../native-fixture/protocol';
import {
  FIXTURE_MATCHES,
  isEnabledFixture,
  isFixtureIdentifier,
} from '../site-access';

export default defineContentScript({
  matches: FIXTURE_MATCHES,
  registration: 'runtime',
  runAt: 'document_idle',
  main(ctx) {
    const nativeHost = import.meta.env.PASSWORD_MANAGER_NATIVE_FIXTURE_HOST;
    let stop: (() => void) | undefined;
    let submissions: ReturnType<typeof observeFixtureSubmission> | undefined;
    let revision = 0;
    let intended:
      | { id: string; fields: LoginFields; expires: number }
      | undefined;
    let capture:
      | {
          id: string;
          fields: NonNullable<ReturnType<typeof getFixtureLogin>>;
          expires: number;
        }
      | undefined;
    const reset = () => {
      revision += 1;
      intended = undefined;
      capture = undefined;
      stop?.();
      stop = undefined;
      submissions?.stop();
      submissions = undefined;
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
          const identifier = isFixtureIdentifier(documentUrl);
          stop = observeForms(
            () =>
              revision === observed && location.href === documentUrl
                ? check('fixture:open')
                : Promise.resolve(false),
            identifier ? findIdentifierFields : undefined,
          );
          if (nativeHost && !identifier) {
            submissions = observeFixtureSubmission((op, id) => {
              void browser.runtime.sendMessage({ op, id }).catch(() => {});
            });
          }
        }
      });
    }
    browser.storage.onChanged.addListener(refresh);
    const handleFill: Parameters<
      typeof browser.runtime.onMessage.addListener
    >[0] = (message, sender, respond) => {
      if (
        !ctx.isValid ||
        isFixtureIdentifier(location.href) ||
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
          nativeHost &&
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
      } else if (nativeHost) {
        if (
          message.op === 'fixture:submission-current' &&
          hasKeys(message, 'op', 'id')
        ) {
          return respond(submissions?.current(message.id) === true);
        }
        if (
          message.op === 'fixture:save-capture' &&
          isFixtureId(message.id) &&
          (hasKeys(message, 'op', 'id') ||
            (hasKeys(message, 'op', 'id', 'offer') &&
              isFixtureId(message.offer) &&
              submissions?.current(message.offer)))
        ) {
          submissions?.clear();
          capture = undefined;
          const fields =
            document.visibilityState === 'visible' && getFixtureLogin();
          if (!fields) return respond(false);
          const values = {
            username: fields.username.value,
            password: fields.password.value,
          };
          if (!isFixtureSaveValues(values, nativeHost.slice(-32)))
            return respond(false);
          capture = {
            id: message.id,
            fields,
            expires: performance.now() + approvalLifetime,
          };
          return respond(values);
        }
        if (
          message.op === 'fixture:save-clear' &&
          hasKeys(message, 'op', 'id') &&
          message.id === capture?.id
        ) {
          capture = undefined;
          return respond(true);
        }
        if (
          message.op === 'fixture:save-recheck' &&
          hasKeys(message, 'op', 'id', 'values') &&
          capture &&
          message.id === capture.id
        ) {
          const { fields, expires } = capture;
          capture = undefined;
          const values = message.values;
          if (!isFixtureSaveValues(values, nativeHost.slice(-32)))
            return respond(false);
          const current =
            performance.now() < expires &&
            document.visibilityState === 'visible' &&
            getFixtureLogin();
          return respond(
            !!current &&
              current.form === fields.form &&
              current.username === fields.username &&
              current.password === fields.password &&
              current.destinations.length === fields.destinations.length &&
              current.destinations.every(
                (value, index) => value === fields.destinations[index],
              ) &&
              current.username.value === values.username &&
              current.password.value === values.password,
          );
        }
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
        if (document.visibilityState === 'hidden') {
          intended = undefined;
          capture = undefined;
        }
      },
      { signal: ctx.signal },
    );
    window.navigation?.addEventListener('currententrychange', refresh, {
      signal: ctx.signal,
    });
    if (nativeHost) {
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
