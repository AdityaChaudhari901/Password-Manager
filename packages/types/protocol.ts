export const VERSION = 1;

export const ERROR_MESSAGES = {
  HOST_UNAVAILABLE: 'The native host is unavailable.',
  PROTOCOL_MISMATCH: 'The protocol version is unsupported.',
  VAULT_LOCKED: 'Unlock the vault to continue.',
  UNAUTHORIZED: 'The request is not authorized.',
  ORIGIN_MISMATCH: 'The origin does not match.',
  STALE_CONTEXT: 'The browser context has changed.',
  INVALID_INPUT: 'The request is invalid.',
  CONFLICT: 'The record has changed.',
  INTEGRITY_FAILURE: 'The integrity check failed.',
  IO_FAILURE: 'The operation could not be completed.',
  RATE_LIMITED: 'Try again later.',
} as const;

export type ErrorCode = keyof typeof ERROR_MESSAGES;

export interface Request {
  version: typeof VERSION;
  id: string;
  op: 'ping' | 'status';
  payload: Record<string, never>;
}

export type Response = {
  version: typeof VERSION;
  id: string;
} & (
  | { ok: true; result: 'pong' | 'synthetic' }
  | { ok: false; error: { code: ErrorCode; message: string } }
);

function hasKeys(
  value: unknown,
  ...keys: string[]
): value is Record<string, unknown> {
  if (typeof value !== 'object' || value === null || Array.isArray(value))
    return false;
  const prototype: unknown = Object.getPrototypeOf(value);
  if (prototype !== null && prototype !== Object.prototype) return false;
  return (
    Reflect.ownKeys(value).length === keys.length &&
    keys.every((key) => Object.hasOwn(value, key))
  );
}

function isId(value: unknown): value is string {
  return (
    typeof value === 'string' &&
    value.length >= 1 &&
    value.length <= 64 &&
    !/[^a-zA-Z0-9_-]/.test(value)
  );
}

export function isRequest(value: unknown): value is Request {
  return (
    hasKeys(value, 'version', 'id', 'op', 'payload') &&
    value.version === VERSION &&
    isId(value.id) &&
    (value.op === 'ping' || value.op === 'status') &&
    hasKeys(value.payload)
  );
}

export function isResponse(value: unknown): value is Response {
  if (hasKeys(value, 'version', 'id', 'ok', 'result')) {
    return (
      value.version === VERSION &&
      isId(value.id) &&
      value.ok === true &&
      (value.result === 'pong' || value.result === 'synthetic')
    );
  }
  if (
    !hasKeys(value, 'version', 'id', 'ok', 'error') ||
    value.version !== VERSION ||
    !isId(value.id) ||
    value.ok !== false
  ) {
    return false;
  }
  const error = value.error;
  if (
    !hasKeys(error, 'code', 'message') ||
    typeof error.code !== 'string' ||
    !Object.hasOwn(ERROR_MESSAGES, error.code)
  ) {
    return false;
  }
  return error.message === ERROR_MESSAGES[error.code as ErrorCode];
}
