import { browser } from 'wxt/browser';
import {
  approvalLifetime,
  type FillTarget,
  isFixtureLogin,
  selectPopupContext,
} from '../autofill/fill-policy';
import {
  fixtureAccess,
  readFixturePreferences,
  setSavePrompts,
} from '../fixture-settings';
import { FIXTURE_ORIGIN, readMode } from '../site-access';
import { installFixtureEnrollment } from './connection';
import {
  type FixtureChoice,
  type FixtureSaveAction,
  type FixtureValues,
  hasKeys,
  isContextId,
  isFixtureId,
  isFixtureSaveAction,
  isFixtureSaveValues,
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

export type SaveReview = {
  state: 'review';
  origin: string;
  token: string;
  action: FixtureSaveAction;
};

export type SaveState =
  | 'ready'
  | 'saved'
  | 'updated'
  | 'dismissed'
  | 'disabled'
  | 'denied'
  | 'locked'
  | 'unavailable'
  | 'conflict'
  | 'unknown';

type SaveResult = SaveReview | { state: SaveState };

export function installNativeFill(
  host: string,
  currentLogin: (popupWindowId: number) => Promise<FillTarget | undefined>,
) {
  let epoch = 0;
  let selection: Selection | undefined;
  let saving: SaveAttempt | undefined;
  let saveOutcomeUnknown = false;
  let boundPopup: PopupBinding | undefined;
  let submissionOffer: SubmissionOffer | undefined;
  let checkingOffer: Promise<void> | undefined;
  let offerSequence = 0;
  let offerWindowId: number | undefined;
  let offerFocusTimer: ReturnType<typeof setTimeout> | undefined;
  let popupSequence = 0;
  const popupUrl = browser.runtime.getURL('/popup.html');
  const marker = host.slice(-32);

  let badgeUpdates = browser.tabs
    .query({})
    .then((tabs) =>
      Promise.allSettled(
        tabs.map(async ({ id: tabId }) => {
          if (
            tabId !== undefined &&
            (await browser.action.getBadgeText({ tabId })) === 'Save'
          )
            await browser.action.setBadgeText({ tabId, text: '' });
        }),
      ),
    )
    .then(
      () => {},
      () => {},
    );

  function badge(tabId: number, text: string) {
    badgeUpdates = badgeUpdates
      .then(() => browser.action.setBadgeText({ tabId, text }))
      .catch(() => {});
  }

  function invalidateWork() {
    epoch += 1;
    selection = undefined;
    if (saving) void clearSave(saving, true);
  }
  function invalidate() {
    invalidateWork();
    clearOffer();
  }
  const getConnection = installFixtureEnrollment(host, invalidate);
  type Connection = NonNullable<ReturnType<typeof getConnection>>;
  interface PopupBinding {
    port: ReturnType<typeof browser.runtime.connect>;
    contextId: string;
    windowId: number;
  }
  interface SubmissionOffer {
    id: string;
    target: FillTarget;
    windowId: number;
    connection: Connection;
    expires: number;
    timer: ReturnType<typeof setTimeout>;
  }
  interface Work {
    context: NativeContext;
    connection: Connection;
    popup: PopupBinding;
    snapshot: string;
    expires: number;
    epoch: number;
  }
  interface Selection extends Work {
    choice: string;
  }
  interface SaveAttempt extends Work {
    timer: ReturnType<typeof setTimeout>;
    values?: FixtureValues;
    review?: SaveReview;
    confirming: boolean;
    committing: boolean;
  }
  type Sender = Parameters<
    Parameters<typeof browser.runtime.onMessage.addListener>[0]
  >[1];

  function showOffer(windowId: number, id: string | null) {
    if (boundPopup?.windowId !== windowId) return;
    try {
      boundPopup.port.postMessage({ kind: 'submission-offer', id });
    } catch {
      // The popup can close before receiving the indicator.
    }
  }

  function clearOffer() {
    offerSequence += 1;
    offerWindowId = undefined;
    const offer = submissionOffer;
    if (!offer) return;
    submissionOffer = undefined;
    clearTimeout(offer.timer);
    badge(offer.target.tabId, '');
    showOffer(offer.windowId, null);
  }

  function sameDocument(target: FillTarget, current?: FillTarget) {
    return (
      current?.tabId === target.tabId &&
      current.documentId === target.documentId &&
      current.url === target.url
    );
  }

  async function currentSubmission(target: FillTarget, id: string) {
    return (
      (await browser.tabs
        .sendMessage(
          target.tabId,
          { op: 'fixture:submission-current', id },
          { documentId: target.documentId },
        )
        .catch(() => false)) === true
    );
  }

  async function validOffer(windowId: number, id?: string) {
    const offer = submissionOffer;
    if (!offer || offer.windowId !== windowId || (id && offer.id !== id))
      return;
    if (
      (await readFixturePreferences()).savePrompts &&
      sameDocument(offer.target, await currentLogin(windowId)) &&
      (await currentSubmission(offer.target, offer.id)) &&
      submissionOffer === offer &&
      performance.now() < offer.expires &&
      offer.connection === getConnection()
    )
      return offer;
    if (submissionOffer === offer) clearOffer();
  }

  async function makeOffer(sender: Sender, id: string) {
    const connection = getConnection();
    const windowId = sender.tab?.windowId;
    const tabId = sender.tab?.id;
    const documentId = sender.documentId;
    const url = sender.url;
    if (
      !connection ||
      saving ||
      windowId === undefined ||
      tabId === undefined ||
      !isContextId(documentId) ||
      url === undefined ||
      !isFixtureLogin(url)
    )
      return;
    const target = { tabId, documentId, url };
    const ticket = ++offerSequence;
    offerWindowId = windowId;
    const expires = performance.now() + approvalLifetime;
    if (
      !(await readFixturePreferences()).savePrompts ||
      !sameDocument(target, await currentLogin(windowId)) ||
      ticket !== offerSequence
    )
      return;
    const status = await connection.request('status', {});
    if (
      !status?.ok ||
      connection !== getConnection() ||
      !sameDocument(target, await currentLogin(windowId)) ||
      !(await currentSubmission(target, id)) ||
      performance.now() >= expires ||
      ticket !== offerSequence ||
      saving
    )
      return;
    clearOffer();
    offerWindowId = windowId;
    submissionOffer = {
      id,
      target,
      windowId,
      connection,
      expires,
      timer: setTimeout(clearOffer, expires - performance.now()),
    };
    badge(tabId, 'Save');
    showOffer(windowId, id);
  }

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

  function live(work: Work) {
    return (
      work.epoch === epoch &&
      performance.now() < work.expires &&
      work.connection === getConnection() &&
      work.popup === boundPopup
    );
  }

  async function stillCurrent(work: Work, sender: Sender) {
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

  async function snapshotValid(work: Work) {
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

  async function verifiedPopup(sender: Sender) {
    const popupBinding = boundPopup;
    if (!popupBinding) return;
    const surface = await popup(sender, popupBinding.windowId);
    if (
      !surface ||
      boundPopup !== popupBinding ||
      surface.contextId !== popupBinding.contextId ||
      surface.windowId !== popupBinding.windowId
    )
      return;
    return popupBinding;
  }

  async function newWork(popup: PopupBinding, connection: Connection) {
    const requestEpoch = epoch;
    const expires = performance.now() + approvalLifetime;
    const target = await currentLogin(popup.windowId);
    if (!target || !isContextId(target.documentId) || target.tabId > 0x7fffffff)
      return;
    const context: NativeContext = {
      ...target,
      popupWindowId: popup.windowId,
      popupContextId: popup.contextId,
      frameId: 0,
      origin: FIXTURE_ORIGIN,
    };
    return {
      context,
      connection,
      popup,
      snapshot: crypto.randomUUID(),
      expires,
      epoch: requestEpoch,
    };
  }

  async function prepare(sender: Sender): Promise<Preparation> {
    const binding = await verifiedPopup(sender);
    if (!binding || saving) return { state: 'denied' };
    // The fixture port accepts one exchange at a time. Let the submission
    // status check finish before asking for fill candidates.
    if (checkingOffer) {
      await checkingOffer;
      if (boundPopup !== binding || saving) return { state: 'denied' };
    }
    invalidateWork();
    const connection = getConnection();
    if (!connection) return { state: 'unavailable' };
    const work = await newWork(binding, connection);
    if (
      !work ||
      !live(work) ||
      (await browser.tabs.sendMessage(
        work.context.tabId,
        { op: 'fixture:prepare', id: work.snapshot },
        { documentId: work.context.documentId },
      )) !== true ||
      !(await stillCurrent(work, sender))
    )
      return { state: 'unsupported' };
    const { context } = work;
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
      saving ||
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

  function toSaveDocument(work: Work, message: object): Promise<unknown> {
    return browser.tabs.sendMessage(
      work.context.tabId,
      { ...message, id: work.snapshot },
      { documentId: work.context.documentId },
    );
  }

  async function cancelPreview(work: Work, token: string) {
    try {
      const reply = await work.connection.request('fixture_save_cancel', {
        context: work.context,
        token,
      });
      if (reply?.ok) return;
    } catch {
      // The review must not outlive a failed cancellation.
    }
    work.connection.close();
  }

  function markSaveOutcomeUnknown() {
    if (saveOutcomeUnknown) return;
    saveOutcomeUnknown = true;
    try {
      boundPopup?.port.postMessage({ kind: 'save-outcome-unknown' });
    } catch {
      // The next verified popup can read the value-free outcome.
    }
  }

  function clearSave(work: SaveAttempt, cancel: boolean) {
    if (saving !== work) return;
    saving = undefined;
    work.values = undefined;
    clearTimeout(work.timer);
    void toSaveDocument(work, { op: 'fixture:save-clear' }).catch(() => {});
    if (!cancel) return;
    if (work.committing) {
      // Losing the port stops an unadmitted write. Its acknowledgement may be lost.
      markSaveOutcomeUnknown();
      work.connection.close();
    } else if (work.review) {
      try {
        work.popup.port.postMessage({
          kind: 'save-invalidated',
          token: work.review.token,
        });
      } catch {
        // The bound popup may have closed.
      }
      return cancelPreview(work, work.review.token);
    }
  }

  async function saveCurrent(work: SaveAttempt, sender: Sender) {
    return (
      saving === work &&
      (await readFixturePreferences()).savePrompts &&
      (await stillCurrent(work, sender)) &&
      saving === work
    );
  }

  async function startSave(
    sender: Sender,
    offerId?: string,
  ): Promise<SaveResult> {
    const binding = await verifiedPopup(sender);
    if (!binding || saving) return { state: 'denied' };
    if (checkingOffer) {
      await checkingOffer;
      if (boundPopup !== binding || saving) return { state: 'denied' };
    }
    if (!(await readFixturePreferences()).savePrompts)
      return { state: 'disabled' };
    const connection = getConnection();
    if (!connection) return { state: 'unavailable' };
    const offer = offerId
      ? await validOffer(binding.windowId, offerId)
      : undefined;
    if (offerId && !offer) return { state: 'denied' };
    const target = await newWork(binding, connection);
    if (!target || !live(target) || saving) return { state: 'denied' };
    if (
      offer &&
      (submissionOffer !== offer ||
        performance.now() >= offer.expires ||
        !sameDocument(offer.target, target.context))
    )
      return { state: 'denied' };
    clearOffer();
    const work: SaveAttempt = {
      ...target,
      confirming: false,
      committing: false,
      timer: setTimeout(
        () => void clearSave(work, true),
        Math.max(0, target.expires - performance.now()),
      ),
    };
    saving = work;
    try {
      const status = await connection.request('status', {});
      if (!status?.ok)
        return {
          state: status?.code === 'VAULT_LOCKED' ? 'locked' : 'unavailable',
        };
      if (!(await saveCurrent(work, sender))) return { state: 'denied' };
      saveOutcomeUnknown = false;
      await toSaveDocument(work, {
        op: 'fixture:save-capture',
        ...(offer && { offer: offer.id }),
      }).then((values) => {
        if (
          saving === work &&
          live(work) &&
          isFixtureSaveValues(values, marker)
        )
          work.values = values;
      });
      if (!(await saveCurrent(work, sender)) || !work.values)
        return { state: 'denied' };
      const preview = await connection.request('fixture_save_preview', {
        context: work.context,
        username: work.values.username,
      });
      if (!(await saveCurrent(work, sender))) {
        if (preview?.ok) await cancelPreview(work, preview.result.token);
        return { state: 'denied' };
      }
      if (!preview?.ok) return { state: saveError(preview?.code) };
      work.review = {
        state: 'review',
        origin: work.context.origin,
        ...preview.result,
      };
      return work.review;
    } finally {
      if (!work.review) void clearSave(work, true);
    }
  }

  function saveError(code?: string): SaveState {
    if (code === 'CONFLICT') return 'conflict';
    if (code === 'VAULT_LOCKED') return 'locked';
    return 'denied';
  }

  async function confirmSave(
    sender: Sender,
    token: string,
    action: FixtureSaveAction,
  ): Promise<SaveResult> {
    const binding = await verifiedPopup(sender);
    const work = saving;
    if (
      !work ||
      binding !== work.popup ||
      work.confirming ||
      work.review?.token !== token ||
      work.review.action !== action
    )
      return { state: 'denied' };
    work.confirming = true;
    try {
      // Release the preference lock immediately after the request is queued.
      const pending = await fixtureAccess.serialize(async () => {
        if (!(await saveCurrent(work, sender)) || !work.values) return;
        const unchanged = await toSaveDocument(work, {
          op: 'fixture:save-recheck',
          values: work.values,
        });
        if (
          unchanged !== true ||
          saving !== work ||
          !live(work) ||
          !work.values
        )
          return;
        work.committing = true;
        const reply = work.connection.request('fixture_save_commit', {
          context: work.context,
          token,
          action,
          ...work.values,
        });
        work.values = undefined;
        return { reply };
      });
      if (!pending) return { state: 'denied' };
      const reply = await pending.reply;
      if (
        !reply ||
        !live(work) ||
        (reply.ok && reply.result.action !== action)
      ) {
        markSaveOutcomeUnknown();
        work.connection.close();
        return { state: 'unknown' };
      }
      if (!reply.ok) return { state: saveError(reply.code) };
      return { state: action === 'save' ? 'saved' : 'updated' };
    } catch {
      if (!work.committing) return { state: 'denied' };
      markSaveOutcomeUnknown();
      work.connection.close();
      return { state: 'unknown' };
    } finally {
      await clearSave(work, !work.committing);
    }
  }

  async function dismissSave(
    sender: Sender,
    token: string,
    never: boolean,
  ): Promise<SaveResult> {
    const binding = await verifiedPopup(sender);
    const work = saving;
    if (
      !work ||
      binding !== work.popup ||
      work.review?.token !== token ||
      work.confirming
    )
      return { state: 'denied' };
    const cancellation = clearSave(work, true);
    if (never) await setSavePrompts(false);
    await cancellation;
    if (!never) return { state: 'dismissed' };
    return { state: 'disabled' };
  }

  async function enableSave(sender: Sender): Promise<SaveResult> {
    const observed = epoch;
    const binding = await verifiedPopup(sender);
    if (
      !binding ||
      !(await currentLogin(binding.windowId)) ||
      epoch !== observed
    )
      return { state: 'denied' };
    await setSavePrompts(true);
    return { state: 'ready' };
  }

  browser.permissions.onAdded.addListener(invalidate);
  browser.permissions.onRemoved.addListener(invalidate);
  browser.tabs.onActivated.addListener(invalidate);
  browser.tabs.onRemoved.addListener(invalidate);
  browser.tabs.onReplaced.addListener(invalidate);
  browser.windows.onFocusChanged.addListener((windowId) => {
    invalidateWork();
    const source = offerWindowId;
    if (windowId === source || source === undefined) return;
    clearTimeout(offerFocusTimer);
    if (windowId !== browser.windows.WINDOW_ID_NONE) {
      clearOffer();
      return;
    }
    // Edge can report WINDOW_ID_NONE while opening its own toolbar popup.
    // Only the value-free hint may wait briefly for the verified popup bind.
    offerFocusTimer = setTimeout(() => {
      if (offerWindowId !== source) return;
      if (boundPopup?.windowId !== source) clearOffer();
      else void validOffer(source).catch(clearOffer);
    }, 450);
  });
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
          invalidateWork();
          previous?.port.disconnect();
          port.postMessage({ kind: 'ready' });
          void Promise.resolve(checkingOffer)
            .then(() => validOffer(surface.windowId))
            .then((offer) => {
              if (
                offer &&
                boundPopup?.port === port &&
                submissionOffer === offer
              )
                showOffer(surface.windowId, offer.id);
            })
            .catch(() => {});
          if (saveOutcomeUnknown)
            port.postMessage({ kind: 'save-outcome-unknown' });
        })
        .catch(close);
    });
  });
  browser.runtime.onMessage.addListener((message: unknown, sender, respond) => {
    if (
      hasKeys(message, 'op', 'id') &&
      isFixtureId(message.id) &&
      sender.id === browser.runtime.id &&
      sender.origin === FIXTURE_ORIGIN &&
      sender.tab?.incognito === false &&
      sender.frameId === 0 &&
      sender.documentLifecycle === 'active'
    ) {
      if (message.op === 'fixture:submission-hint' && !checkingOffer) {
        checkingOffer = makeOffer(sender, message.id)
          .catch(() => {})
          .finally(() => {
            checkingOffer = undefined;
          });
      }
      if (
        message.op === 'fixture:submission-clear' &&
        submissionOffer?.id === message.id &&
        submissionOffer.target.tabId === sender.tab.id &&
        submissionOffer.target.documentId === sender.documentId
      )
        clearOffer();
      return;
    }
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
    let save: Promise<SaveResult> | undefined;
    if (hasKeys(message, 'op')) {
      if (message.op === 'fixture:native-save-start') save = startSave(sender);
      if (message.op === 'fixture:native-save-enable')
        save = enableSave(sender);
    } else if (
      hasKeys(message, 'op', 'offer') &&
      message.op === 'fixture:native-save-offer' &&
      isFixtureId(message.offer)
    ) {
      save = startSave(sender, message.offer);
    } else if (hasKeys(message, 'op', 'token') && isFixtureId(message.token)) {
      if (message.op === 'fixture:native-save-dismiss')
        save = dismissSave(sender, message.token, false);
      if (message.op === 'fixture:native-save-never')
        save = dismissSave(sender, message.token, true);
    } else if (
      hasKeys(message, 'op', 'token', 'action') &&
      message.op === 'fixture:native-save-confirm' &&
      isFixtureId(message.token) &&
      isFixtureSaveAction(message.action)
    ) {
      save = confirmSave(sender, message.token, message.action);
    }
    if (save) {
      void save.then(respond, () => respond({ state: 'denied' }));
      return true;
    }
  });
  return invalidate;
}
