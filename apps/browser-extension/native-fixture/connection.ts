import { browser } from 'wxt/browser';
import {
  type EnrollmentRequest,
  enrollmentPagePath,
  enrollmentPortName,
  hasKeys,
  isFingerprint,
  isPublicChain,
  type NativeOperation,
  type NativeRequests,
  type NativeResult,
  nativeRequest,
  parseNativeResponse,
  type Review,
  readEnrollmentReply,
} from './protocol.ts';

type Port = ReturnType<typeof browser.runtime.connect>;
const exchangeTimeout = 8_000;
const connectionLifetime = 120_000;

class FixtureConnection {
  approved = false;
  closed = false;
  review: Review | undefined;
  readonly expires = performance.now() + connectionLifetime;
  private pending?: (message: unknown) => void;
  private lifetimeTimer: ReturnType<typeof setTimeout>;

  private readonly native: Port;
  private readonly onClose: () => void;

  constructor(native: Port, onClose: () => void) {
    this.native = native;
    this.onClose = onClose;
    this.lifetimeTimer = setTimeout(() => this.close(), connectionLifetime);
    native.onMessage.addListener((message) => {
      if (this.pending && this.alive()) this.pending(message);
      else this.close();
    });
    native.onDisconnect.addListener(() => {
      // Chromium exposes a transient error when the fixture exits.
      void browser.runtime.lastError;
      this.close(false);
    });
  }

  alive() {
    return !this.closed && performance.now() < this.expires;
  }

  close(disconnect = true) {
    if (this.closed) return;
    this.closed = true;
    this.approved = false;
    this.review = undefined;
    clearTimeout(this.lifetimeTimer);
    this.pending?.(undefined);
    if (disconnect) this.native.disconnect();
    this.onClose();
  }

  private exchange<Result>(
    message: object,
    parse: (reply: unknown) => Result | undefined,
  ): Promise<Result | undefined> {
    if (!this.alive() || this.pending) return Promise.resolve(undefined);
    return new Promise((resolve) => {
      const timer = setTimeout(() => this.close(), exchangeTimeout);
      this.pending = (reply) => {
        clearTimeout(timer);
        this.pending = undefined;
        const result = this.alive() ? parse(reply) : undefined;
        if (result === undefined) this.close();
        resolve(result);
      };
      try {
        this.native.postMessage(message);
      } catch {
        this.close();
      }
    });
  }

  control(request: EnrollmentRequest) {
    return this.exchange(request, (reply) =>
      readEnrollmentReply(reply, request.op),
    );
  }

  request<Op extends NativeOperation>(
    op: Op,
    payload: NativeRequests[Op],
  ): Promise<NativeResult<Op> | undefined> {
    const id = crypto.randomUUID();
    const message = nativeRequest(id, op, payload);
    if (!this.approved || !message) return Promise.resolve(undefined);
    return this.exchange(message, (reply) =>
      parseNativeResponse(reply, id, op),
    );
  }
}

export function installFixtureEnrollment(host: string, invalidate: () => void) {
  let current: FixtureConnection | undefined;
  const url = browser.runtime.getURL('/').slice(0, -1) + enrollmentPagePath;

  browser.runtime.onConnect.addListener((page) => {
    if (page.name !== enrollmentPortName) return;
    const sender = page.sender;
    if (
      sender?.id !== browser.runtime.id ||
      sender.url !== url ||
      sender.frameId !== 0 ||
      sender.documentLifecycle !== 'active' ||
      sender.tab?.incognito !== false
    ) {
      page.disconnect();
      return;
    }
    let connection: FixtureConnection | undefined;
    let attached = true;
    let busy = false;
    function report(reply: object) {
      if (!attached) return;
      try {
        page.postMessage(reply);
      } catch {
        attached = false;
        if (connection && !connection.approved) connection.close();
      }
    }
    page.onDisconnect.addListener(() => {
      attached = false;
      if (connection && !connection.approved) connection.close();
    });
    page.onMessage.addListener((message: unknown) => {
      if (!attached || busy) return;
      busy = true;
      void (async () => {
        if (hasKeys(message, 'op') && message.op === 'offer' && !connection) {
          current?.close();
          invalidate();
          const opened = new FixtureConnection(
            browser.runtime.connectNative(host),
            () => {
              if (current !== opened) return;
              current = undefined;
              invalidate();
              report({ kind: 'closed' });
            },
          );
          current = connection = opened;
          const reply = await opened.control({ op: 'offer' });
          if (reply?.kind === 'offer') report(reply);
          else opened.close();
          return;
        }
        const active = connection;
        if (!active?.alive() || current !== active) return;
        if (hasKeys(message, 'op') && message.op === 'cancel') {
          const reply = await active.control({ op: 'cancel' });
          if (reply) report(reply);
          active.close();
          return;
        }
        if (
          !active.approved &&
          hasKeys(message, 'op', 'pem') &&
          message.op === 'import' &&
          isPublicChain(message.pem)
        ) {
          active.review = undefined;
          const reply = await active.control({
            op: 'import',
            pem: message.pem,
          });
          if (reply?.kind === 'review') active.review = reply;
          if (reply) report(reply);
          return;
        }
        if (
          !active.approved &&
          active.review &&
          hasKeys(message, 'op', 'leaf', 'issuer') &&
          message.op === 'approve' &&
          isFingerprint(message.leaf) &&
          isFingerprint(message.issuer) &&
          message.leaf === active.review.leaf &&
          message.issuer === active.review.issuer
        ) {
          active.review = undefined;
          const reply = await active.control({
            op: 'approve',
            leaf: message.leaf,
            issuer: message.issuer,
          });
          if (reply?.kind === 'approved' && active.alive())
            active.approved = true;
          if (reply) report(reply);
          return;
        }
        if (
          hasKeys(message, 'op') &&
          message.op === 'status' &&
          active.approved
        ) {
          const reply = await active.request('status', {});
          if (current !== active || !active.approved || !active.alive()) {
            active.close();
            return;
          }
          report({
            kind: reply?.ok
              ? 'unlocked'
              : reply?.code === 'VAULT_LOCKED'
                ? 'locked'
                : 'denied',
          });
          return;
        }
        report({ kind: 'denied' });
      })()
        .catch(() => {
          if (connection) connection.close();
          else report({ kind: 'closed' });
        })
        .finally(() => {
          busy = false;
        });
    });
  });

  return () => (current?.approved && current.alive() ? current : undefined);
}
