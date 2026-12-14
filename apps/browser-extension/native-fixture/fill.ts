import { browser } from 'wxt/browser';
import {
  approvalLifetime,
  type FillTarget,
  selectPopupContext,
} from '../autofill/fill-policy';
import { fixtureAccess } from '../fixture-settings';
import { FIXTURE_ORIGIN, readMode } from '../site-access';
import { installFixtureEnrollment } from './connection';
import {
  type FixtureChoice,
  hasKeys,
  isContextId,
  isFixtureId,
  type NativeContext,
  nativePopupPortName,
} from './protocol';

export type FillState =
  | 'loading'
  | 'ready'
  | 'locked'
  | 'unavailable'
  | 'filled'
  | 'denied'
  | 'unsupported'
  | 'empty';

type Preparation =
  | { state: 'ready'; origin: string; choice: FixtureChoice }
  | { state: 'locked' | 'unavailable' | 'denied' | 'unsupported' | 'empty' };

export function installNativeFill(
  host: string,
  currentLogin: (popupWindowId: number) => Promise<FillTarget | undefined>,
) {
  let epoch = 0;
  let selection: Selection | undefined;
  let boundPopup: PopupBinding | undefined;
  let popupSequence = 0;
  const popupUrl = browser.runtime.getURL('/popup.html');

  function invalidate() {
    epoch += 1;
    selection = undefined;
  }
  const getConnection = installFixtureEnrollment(host, invalidate);
  type Connection = NonNullable<ReturnType<typeof getConnection>>;
  interface PopupBinding {
    port: ReturnType<typeof browser.runtime.connect>;
    contextId: string;
    windowId: number;
  }
  interface Selection {
    context: NativeContext;
    connection: Connection;
    popup: PopupBinding;
    snapshot: string;
    expires: number;
    epoch: number;
    choice: string;
  }
  type Sender = Parameters<
    Parameters<typeof browser.runtime.onMessage.addListener>[0]
  >[1];

  function isToolbarSender(sender?: Sender): sender is Sender {
    return (
      sender?.id === browser.runtime.id &&
      sender.tab === undefined &&
      sender.url === popupUrl &&
      (sender.frameId === undefined || sender.frameId === 0) &&
      (sender.documentLifecycle === undefined ||
        sender.documentLifecycle === 'active')
    );
  }

  async function popup(sender: Sender, windowId: number) {
    const contexts = await browser.runtime.getContexts({
      contextTypes: ['POPUP'],
      documentUrls: [popupUrl],
    });
    const contextId = selectPopupContext(contexts, sender.documentId);
    const context = contexts.find(
      (candidate) => candidate.contextId === contextId,
    );
    if (
      !context ||
      !isContextId(context.contextId) ||
      (context.windowId !== -1 && context.windowId !== windowId)
    )
      return;
    // Chromium can report no window for a toolbar popup. Require the window
    // returned to that trusted surface to still be the focused browser window.
    const [active] = await browser.tabs.query({
      active: true,
      lastFocusedWindow: true,
    });
    if (active?.windowId === windowId && active.incognito === false)
      return { contextId: context.contextId, windowId };
  }

  function live(work: Omit<Selection, 'choice'>) {
    return (
      work.epoch === epoch &&
      performance.now() < work.expires &&
      work.connection === getConnection() &&
      work.popup === boundPopup
    );
  }

  async function stillCurrent(work: Omit<Selection, 'choice'>, sender: Sender) {
    if (!live(work)) return false;
    const { context } = work;
    const target = await currentLogin(context.popupWindowId);
    const surface = await popup(sender, context.popupWindowId);
    return (
      live(work) &&
      surface?.contextId === context.popupContextId &&
      surface.windowId === context.popupWindowId &&
      target?.tabId === context.tabId &&
      target.documentId === context.documentId &&
      target.url === context.url
    );
  }

  async function snapshotValid(work: Omit<Selection, 'choice'>) {
    return (
      live(work) &&
      (await browser.tabs.sendMessage(
        work.context.tabId,
        { op: 'fixture:preflight', id: work.snapshot },
        { documentId: work.context.documentId },
      )) === true &&
      live(work)
    );
  }

  async function prepare(sender: Sender): Promise<Preparation> {
    const popupBinding = boundPopup;
    if (!popupBinding) return { state: 'denied' };
    const surface = await popup(sender, popupBinding.windowId);
    if (
      !surface ||
      boundPopup !== popupBinding ||
      surface.contextId !== popupBinding.contextId ||
      surface.windowId !== popupBinding.windowId
    )
      return { state: 'denied' };
    invalidate();
    const requestEpoch = epoch;
    const expires = performance.now() + approvalLifetime;
    const connection = getConnection();
    if (!connection) return { state: 'unavailable' };
    const target = await currentLogin(surface.windowId);
    if (!target || !isContextId(target.documentId) || target.tabId > 0x7fffffff)
      return { state: 'unsupported' };
    const context: NativeContext = {
      ...target,
      popupWindowId: surface.windowId,
      popupContextId: surface.contextId,
      frameId: 0,
      origin: FIXTURE_ORIGIN,
    };
    const snapshot = crypto.randomUUID();
    const work = {
      context,
      connection,
      popup: popupBinding,
      snapshot,
      expires,
      epoch: requestEpoch,
    };
    if (
      !live(work) ||
      (await browser.tabs.sendMessage(
        target.tabId,
        { op: 'fixture:prepare', id: snapshot },
        { documentId: target.documentId },
      )) !== true ||
      !(await stillCurrent(work, sender))
    )
      return { state: 'unsupported' };
    const reply = await connection.request('fixture_candidates', { context });
    if (!(await stillCurrent(work, sender))) return { state: 'denied' };
    if (!reply) return { state: 'unavailable' };
    if (!reply.ok)
      return { state: reply.code === 'VAULT_LOCKED' ? 'locked' : 'denied' };
    const [choice] = reply.result.choices;
    if (!choice) return { state: 'empty' };
    selection = { ...work, choice: choice.id };
    return { state: 'ready', origin: context.origin, choice };
  }

  async function fill(
    sender: Sender,
    choice: string,
  ): Promise<{ state: FillState }> {
    const work = selection;
    // A different surface must not consume the current popup's choice.
    const surface = work && (await popup(sender, work.popup.windowId));
    if (
      !work ||
      selection !== work ||
      work.choice !== choice ||
      surface?.contextId !== work.context.popupContextId ||
      surface.windowId !== work.context.popupWindowId
    )
      return { state: 'denied' };
    selection = undefined;
    if (!(await stillCurrent(work, sender))) return { state: 'denied' };
    const { connection, context } = work;
    const authorized = await connection.request('fixture_authorize', {
      context,
      choice,
    });
    if (!(await stillCurrent(work, sender)) || !(await snapshotValid(work)))
      return { state: 'denied' };
    if (!authorized?.ok)
      return {
        state: authorized?.code === 'VAULT_LOCKED' ? 'locked' : 'denied',
      };
    const released = await connection.request('fixture_release', {
      context,
      grant: authorized.result.grant,
    });
    if (!(await stillCurrent(work, sender))) return { state: 'denied' };
    if (!released?.ok)
      return {
        state: released?.code === 'VAULT_LOCKED' ? 'locked' : 'denied',
      };

    // No browser permission lock is held during a native request.
    const status = await connection.request('status', {});
    if (!(await stillCurrent(work, sender))) return { state: 'denied' };
    if (!status?.ok)
      return {
        state: status?.code === 'VAULT_LOCKED' ? 'locked' : 'denied',
      };
    return fixtureAccess.serialize(async () => {
      if (
        (await readMode(fixtureAccess)) !== 'enabled' ||
        !(await snapshotValid(work)) ||
        !(await stillCurrent(work, sender))
      )
        return { state: 'denied' };
      const filled = await browser.tabs.sendMessage(
        context.tabId,
        { op: 'fixture:deliver', id: work.snapshot, values: released.result },
        { documentId: context.documentId },
      );
      return { state: filled === true ? 'filled' : 'denied' };
    });
  }

  browser.permissions.onAdded.addListener(invalidate);
  browser.permissions.onRemoved.addListener(invalidate);
  browser.tabs.onActivated.addListener(invalidate);
  browser.tabs.onRemoved.addListener(invalidate);
  browser.tabs.onReplaced.addListener(invalidate);
  browser.windows.onFocusChanged.addListener(invalidate);
  browser.tabs.onUpdated.addListener((_tabId, change, tab) => {
    if (tab.active && (change.url !== undefined || change.status === 'loading'))
      invalidate();
  });
  browser.runtime.onConnect.addListener((port) => {
    if (port.name !== nativePopupPortName) return;
    const sender = port.sender;
    if (!isToolbarSender(sender)) {
      port.disconnect();
      return;
    }
    const ticket = ++popupSequence;
    let connected = true;
    let binding = false;
    function detach() {
      connected = false;
      if (boundPopup?.port === port) {
        boundPopup = undefined;
        invalidate();
      }
    }
    function close() {
      detach();
      port.disconnect();
    }
    port.onDisconnect.addListener(detach);
    port.onMessage.addListener((message: unknown) => {
      if (
        binding ||
        !hasKeys(message, 'kind', 'windowId') ||
        message.kind !== 'bind' ||
        typeof message.windowId !== 'number' ||
        !Number.isInteger(message.windowId) ||
        message.windowId < 0 ||
        message.windowId > 0x7fffffff
      ) {
        close();
        return;
      }
      binding = true;
      void popup(sender, message.windowId)
        .then((surface) => {
          if (!connected) return;
          if (!surface || ticket !== popupSequence) {
            close();
            return;
          }
          const previous = boundPopup;
          boundPopup = {
            port,
            contextId: surface.contextId,
            windowId: surface.windowId,
          };
          invalidate();
          previous?.port.disconnect();
          port.postMessage({ kind: 'ready' });
        })
        .catch(close);
    });
  });
  browser.runtime.onMessage.addListener((message: unknown, sender, respond) => {
    if (!isToolbarSender(sender)) return;
    if (hasKeys(message, 'op') && message.op === 'fixture:native-prepare') {
      void prepare(sender).then(respond, () => respond({ state: 'denied' }));
      return true;
    }
    if (
      hasKeys(message, 'op', 'choice') &&
      message.op === 'fixture:native-fill' &&
      isFixtureId(message.choice)
    ) {
      void fill(sender, message.choice).then(respond, () =>
        respond({ state: 'denied' }),
      );
      return true;
    }
  });
  return invalidate;
}
