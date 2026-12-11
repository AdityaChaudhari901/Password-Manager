import { FIXTURE_ORIGIN } from '../site-access.ts';

export const approvalLifetime = 30_000;

export interface PopupContext {
  contextId: string;
  documentId?: string;
  incognito: boolean;
}

export function selectPopupContext(
  contexts: PopupContext[],
  senderDocumentId?: string,
): string | undefined {
  const filtered = contexts.filter(
    (context) =>
      !context.incognito &&
      (senderDocumentId === undefined ||
        context.documentId === senderDocumentId),
  );
  return filtered.length === 1 ? filtered[0]?.contextId : undefined;
}

export interface FillTarget {
  tabId: number;
  documentId: string;
  url: string;
}

export interface FillApproval extends FillTarget {
  id: string;
  popupContextId: string;
  expires: number;
}

export function isFixtureLogin(url: string): boolean {
  return url === `${FIXTURE_ORIGIN}/login`;
}

export function isLocalAction(action: string, base: string): boolean {
  const url = URL.parse(action, base);
  return (
    !!url &&
    url.protocol === 'http:' &&
    url.origin === FIXTURE_ORIGIN &&
    !url.username &&
    !url.password
  );
}

export function matchesApproval(
  approval: FillApproval,
  current: FillTarget,
  popupContextId: string,
  id: string,
  now: number,
): boolean {
  return (
    now < approval.expires &&
    id === approval.id &&
    popupContextId === approval.popupContextId &&
    current.tabId === approval.tabId &&
    current.documentId === approval.documentId &&
    current.url === approval.url &&
    isFixtureLogin(current.url)
  );
}
