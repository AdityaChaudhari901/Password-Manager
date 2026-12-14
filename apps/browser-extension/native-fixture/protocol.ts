import {
  ERROR_MESSAGES,
  type ErrorCode,
  VERSION,
} from '../../../packages/types/protocol.ts';

export interface NativeContext {
  popupWindowId: number;
  popupContextId: string;
  tabId: number;
  frameId: 0;
  documentId: string;
  url: string;
  origin: string;
}

export interface FixtureChoice {
  id: string;
  label: string;
}

export interface FixtureValues {
  username: string;
  password: string;
}

export type FixtureSaveAction = 'save' | 'update';

export interface NativeRequests {
  status: Record<string, never>;
  fixture_candidates: { context: NativeContext };
  fixture_authorize: { context: NativeContext; choice: string };
  fixture_release: { context: NativeContext; grant: string };
  fixture_save_preview: { context: NativeContext; username: string };
  fixture_save_commit: FixtureValues & {
    context: NativeContext;
    token: string;
    action: FixtureSaveAction;
  };
  fixture_save_cancel: { context: NativeContext; token: string };
}

interface NativeResults {
  status: { state: 'unlocked' };
  fixture_candidates: { choices: FixtureChoice[] };
  fixture_authorize: { grant: string };
  fixture_release: FixtureValues;
  fixture_save_preview: { token: string; action: FixtureSaveAction };
  fixture_save_commit: { action: FixtureSaveAction };
  fixture_save_cancel: { cancelled: true };
}

export type NativeOperation = keyof NativeRequests;
export type NativeResult<Op extends NativeOperation> =
  | { ok: true; result: NativeResults[Op] }
  | { ok: false; code: ErrorCode };

export const enrollmentPortName = 'fixture:enrollment';
export const enrollmentPagePath = '/fixture-enrollment.html';
export const nativePopupPortName = 'fixture:toolbar-popup';

interface Fingerprints {
  leaf: string;
  issuer: string;
}

export type Offer = Fingerprints & {
  kind: 'offer';
  role: 'adapter';
  pem: string;
};
export type Review = Fingerprints & { kind: 'review'; role: 'service' };
export type EnrollmentReply =
  | Offer
  | Review
  | { kind: 'approved' | 'cancelled' | 'denied' };
export type EnrollmentRequest =
  | { op: 'offer' | 'cancel' }
  | { op: 'import'; pem: string }
  | ({ op: 'approve' } & Fingerprints);

export function hasKeys(
  value: unknown,
  ...keys: string[]
): value is Record<string, unknown> {
  if (typeof value !== 'object' || value === null || Array.isArray(value))
    return false;
  return (
    Reflect.ownKeys(value).length === keys.length &&
    keys.every((key) => Object.hasOwn(value, key))
  );
}

export function isFixtureId(value: unknown): value is string {
  return (
    typeof value === 'string' &&
    value.length === 36 &&
    /^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/.test(
      value,
    )
  );
}

export function isContextId(value: unknown): value is string {
  return (
    typeof value === 'string' &&
    value.length > 0 &&
    value.length <= 128 &&
    !/[^a-zA-Z0-9_-]/.test(value)
  );
}

function boundedText(value: unknown, limit: number): value is string {
  return (
    typeof value === 'string' &&
    value.length > 0 &&
    value.length <= limit &&
    !value.includes('\0') &&
    !/[\r\n]/u.test(value)
  );
}

export function isFixtureValues(value: unknown): value is FixtureValues {
  return (
    hasKeys(value, 'username', 'password') &&
    boundedText(value.username, 256) &&
    boundedText(value.password, 256)
  );
}

export function isFixtureSaveAction(
  value: unknown,
): value is FixtureSaveAction {
  return value === 'save' || value === 'update';
}

export function isFixtureSaveValues(
  value: unknown,
  marker: string,
): value is FixtureValues {
  const username = `synthetic-${marker}`;
  return (
    marker.length === 32 &&
    !/[^a-f0-9]/.test(marker) &&
    hasKeys(value, 'username', 'password') &&
    value.username === username &&
    typeof value.password === 'string' &&
    value.password.length === username.length + 17 &&
    value.password.startsWith(`${username}-`) &&
    !/[^a-f0-9]/.test(value.password.slice(username.length + 1))
  );
}

export function isFixtureChoice(value: unknown): value is FixtureChoice {
  return (
    hasKeys(value, 'id', 'label') &&
    isFixtureId(value.id) &&
    boundedText(value.label, 128)
  );
}

const encoder = new TextEncoder();
const versionOneLimit = 1024;

function withinApplicationLimit(value: unknown) {
  return encoder.encode(JSON.stringify(value)).length <= versionOneLimit;
}

export function nativeRequest<Op extends NativeOperation>(
  id: string,
  op: Op,
  payload: NativeRequests[Op],
) {
  const request = { version: VERSION, id, op, payload };
  return withinApplicationLimit(request)
    ? { op: 'request', request }
    : undefined;
}

function isResult<Op extends NativeOperation>(
  op: Op,
  value: unknown,
): value is NativeResults[Op] {
  switch (op) {
    case 'status':
      return hasKeys(value, 'state') && value.state === 'unlocked';
    case 'fixture_candidates':
      return (
        hasKeys(value, 'choices') &&
        Array.isArray(value.choices) &&
        value.choices.length <= 1 &&
        value.choices.every(isFixtureChoice)
      );
    case 'fixture_authorize':
      return hasKeys(value, 'grant') && isFixtureId(value.grant);
    case 'fixture_release':
      return isFixtureValues(value);
    case 'fixture_save_preview':
      return (
        hasKeys(value, 'token', 'action') &&
        isFixtureId(value.token) &&
        isFixtureSaveAction(value.action)
      );
    case 'fixture_save_commit':
      return hasKeys(value, 'action') && isFixtureSaveAction(value.action);
    case 'fixture_save_cancel':
      return hasKeys(value, 'cancelled') && value.cancelled === true;
  }
}

export function parseNativeResponse<Op extends NativeOperation>(
  message: unknown,
  id: string,
  op: Op,
): NativeResult<Op> | undefined {
  if (!hasKeys(message, 'kind', 'response') || message.kind !== 'response')
    return;
  const reply = message.response;
  if (
    (hasKeys(reply, 'version', 'id', 'op', 'ok', 'result') ||
      hasKeys(reply, 'version', 'id', 'op', 'ok', 'error')) &&
    reply.version === VERSION &&
    reply.id === id &&
    reply.op === op &&
    withinApplicationLimit(reply)
  ) {
    if (reply.ok === true && isResult(op, reply.result))
      return { ok: true, result: reply.result };
    if (
      reply.ok === false &&
      hasKeys(reply.error, 'code', 'message') &&
      typeof reply.error.code === 'string' &&
      Object.hasOwn(ERROR_MESSAGES, reply.error.code)
    ) {
      const code = reply.error.code as ErrorCode;
      if (reply.error.message === ERROR_MESSAGES[code])
        return { ok: false, code };
    }
  }
}

export function isFingerprint(value: unknown): value is string {
  return (
    typeof value === 'string' &&
    value.length === 64 &&
    /^[a-f0-9]{64}$/.test(value)
  );
}

export function isPublicChain(value: unknown): value is string {
  if (typeof value !== 'string' || value.length > 4096) return false;
  const [leaf, issuer, rest, ...extra] = value
    .trim()
    .split('-----END CERTIFICATE-----');
  return (
    rest === '' &&
    extra.length === 0 &&
    [leaf, issuer].every((certificate) =>
      /^-----BEGIN CERTIFICATE-----\r?\n[A-Za-z0-9+/=][A-Za-z0-9+/=\r\n]*\n$/.test(
        certificate?.trimStart() ?? '',
      ),
    ) &&
    encoder.encode(value).length <= 4096
  );
}

export function readEnrollmentReply(
  value: unknown,
  op: EnrollmentRequest['op'],
): EnrollmentReply | undefined {
  if (hasKeys(value, 'kind')) {
    if (
      value.kind === 'denied' ||
      (value.kind === 'approved' && op === 'approve') ||
      (value.kind === 'cancelled' && op === 'cancel')
    )
      return { kind: value.kind };
  }
  if (
    op === 'offer' &&
    hasKeys(value, 'kind', 'role', 'pem', 'leaf', 'issuer') &&
    value.kind === 'offer' &&
    value.role === 'adapter' &&
    isPublicChain(value.pem) &&
    isFingerprint(value.leaf) &&
    isFingerprint(value.issuer)
  )
    return {
      kind: 'offer',
      role: 'adapter',
      pem: value.pem,
      leaf: value.leaf,
      issuer: value.issuer,
    };
  if (
    op === 'import' &&
    hasKeys(value, 'kind', 'role', 'leaf', 'issuer') &&
    value.kind === 'review' &&
    value.role === 'service' &&
    isFingerprint(value.leaf) &&
    isFingerprint(value.issuer)
  )
    return {
      kind: 'review',
      role: 'service',
      leaf: value.leaf,
      issuer: value.issuer,
    };
}
