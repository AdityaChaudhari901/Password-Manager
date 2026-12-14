import { browser } from 'wxt/browser';
import {
  approvalLifetime,
  type FillApproval,
  type FillTarget,
  isFixtureLogin,
  matchesApproval,
  selectPopupContext,
} from '../autofill/fill-policy';
import {
  fixtureAccess,
  fixtureModeKey,
  fixtureScenarioKey,
  readFixturePreferences,
  savePromptsKey,
} from '../fixture-settings';
import { installNativeFill } from '../native-fixture/fill';
import {
  FIXTURE_MATCHES,
  FIXTURE_ORIGIN,
  isEnabledFixture,
  isFixtureIdentifier,
  readMode,
} from '../site-access';

const scriptId = 'synthetic-fixture-detector';

export default defineBackground(() => {
  let pending: FillApproval | undefined;
  let sequence = 0;
  const nativeHost = import.meta.env.PASSWORD_MANAGER_NATIVE_FIXTURE_HOST;
  const invalidateNative = nativeHost
    ? installNativeFill(nativeHost, currentLogin)
    : undefined;

  async function canFill() {
    return (
      (await readMode(fixtureAccess)) === 'enabled' &&
      (nativeHost || (await readFixturePreferences()).scenario === 'ready')
    );
  }

  async function currentLogin(
    popupWindowId?: number,
  ): Promise<FillTarget | undefined> {
    if (!(await canFill())) return;
    const [tab] = await browser.tabs.query({
      active: true,
      lastFocusedWindow: true,
    });
    const url = tab?.url;
    if (
      tab?.id === undefined ||
      tab.incognito ||
      (popupWindowId !== undefined && tab.windowId !== popupWindowId) ||
      !url ||
      !isFixtureLogin(url)
    )
      return;
    return currentTopDocument(tab.id, url);
  }

  async function currentTopDocument(tabId: number, url: string) {
    const [frame] = await browser.scripting.executeScript({
      target: { tabId, frameIds: [0] },
      func: () => location.href,
    });
    if (frame?.frameId === 0 && frame.documentId && frame.result === url) {
      return { tabId, documentId: frame.documentId, url };
    }
  }

  async function prepareFill(
    popupContextId: string,
  ): Promise<string | undefined> {
    const request = ++sequence;
    pending = undefined;
    const target = await currentLogin();
    if (!target || request !== sequence) return;
    const id = crypto.randomUUID();
    const prepared = await browser.tabs.sendMessage(
      target.tabId,
      { op: 'fixture:prepare', id },
      { documentId: target.documentId },
    );
    if (prepared !== true || request !== sequence) return;
    pending = {
      ...target,
      id,
      popupContextId,
      expires: performance.now() + approvalLifetime,
    };
    return id;
  }

  async function commitFill(
    popupContextId: string,
    id: string,
  ): Promise<boolean> {
    const approval = pending;
    if (
      !approval ||
      approval.popupContextId !== popupContextId ||
      approval.id !== id
    )
      return false;
    pending = undefined;
    return fixtureAccess.serialize(async () => {
      const current = await currentLogin();
      if (
        !current ||
        !matchesApproval(
          approval,
          current,
          popupContextId,
          id,
          performance.now(),
        )
      )
        return false;
      if (!(await canFill())) return false;
      const [tab] = await browser.tabs.query({
        active: true,
        lastFocusedWindow: true,
      });
      if (tab?.id !== current.tabId || tab.url !== current.url) return false;
      return (
        (await browser.tabs.sendMessage(
          current.tabId,
          { op: 'fixture:fill', id },
          { documentId: current.documentId },
        )) === true
      );
    });
  }

  function syncRegistration() {
    void fixtureAccess
      .serialize(async () => {
        const mode = await readMode(fixtureAccess);
        const registered = await browser.scripting.getRegisteredContentScripts({
          ids: [scriptId],
        });
        const [active] = registered;
        if (mode === 'enabled') {
          const script = {
            id: scriptId,
            js: ['content-scripts/fixture.js'],
            matches: FIXTURE_MATCHES,
            allFrames: false,
            persistAcrossSessions: false,
            runAt: 'document_idle' as const,
          };
          if (!active) {
            await browser.scripting.registerContentScripts([script]);
          } else if (
            active.matches?.length !== FIXTURE_MATCHES.length ||
            FIXTURE_MATCHES.some((match) => !active.matches?.includes(match))
          ) {
            await browser.scripting.updateContentScripts([script]);
          }
        } else {
          if (registered.length)
            await browser.scripting.unregisterContentScripts({
              ids: [scriptId],
            });
          if ((await fixtureAccess.read()) === 'enabled')
            await fixtureAccess.write('disabled');
        }
      })
      .catch(() =>
        console.error('Synthetic fixture registration could not be updated.'),
      );
  }

  browser.runtime.onStartup.addListener(syncRegistration);
  browser.runtime.onInstalled.addListener(syncRegistration);
  browser.permissions.onAdded.addListener(syncRegistration);
  browser.permissions.onRemoved.addListener(syncRegistration);
  browser.storage.onChanged.addListener((changes, area) => {
    if (area !== 'local') return;
    if (Object.hasOwn(changes, savePromptsKey)) invalidateNative?.();
    if (Object.hasOwn(changes, fixtureModeKey)) {
      invalidateNative?.();
      syncRegistration();
    }
    if (Object.hasOwn(changes, fixtureScenarioKey)) {
      sequence += 1;
      pending = undefined;
    }
  });
  browser.runtime.onMessage.addListener((message, sender, respond) => {
    if (
      !nativeHost &&
      (message?.op === 'fixture:prepare' || message?.op === 'fixture:fill')
    ) {
      const popupUrl = browser.runtime.getURL('/popup.html');
      if (
        sender.id !== browser.runtime.id ||
        sender.tab !== undefined ||
        sender.url !== popupUrl
      )
        return;
      void (async () => {
        const contexts = await browser.runtime.getContexts({
          contextTypes: ['POPUP'],
          documentUrls: [popupUrl],
        });
        const popupContextId = selectPopupContext(contexts, sender.documentId);
        if (!popupContextId) return false;
        if (message.op === 'fixture:prepare')
          return prepareFill(popupContextId);
        return typeof message.id === 'string' && message.id.length === 36
          ? commitFill(popupContextId, message.id)
          : false;
      })().then(respond, () => respond(false));
      return true;
    }
    if (message !== 'fixture:check' && message !== 'fixture:open') return;
    void (async () => {
      if (
        sender.id !== browser.runtime.id ||
        sender.frameId !== 0 ||
        sender.origin !== FIXTURE_ORIGIN ||
        sender.documentLifecycle !== 'active' ||
        sender.tab?.incognito !== false ||
        sender.tab.id === undefined ||
        !isEnabledFixture(sender.url ?? '', await readMode(fixtureAccess), true)
      )
        return false;
      if (message === 'fixture:check') return true;
      const tab = await browser.tabs.get(sender.tab.id);
      if (!tab.active || !tab.url || tab.url !== sender.url) return false;
      if (isFixtureIdentifier(tab.url)) {
        const document = await currentTopDocument(sender.tab.id, tab.url);
        if (!document || document.documentId !== sender.documentId)
          return false;
      }
      await browser.action.openPopup({ windowId: tab.windowId });
      return true;
    })().then(respond, () => respond(false));
    return true;
  });
  syncRegistration();
});
