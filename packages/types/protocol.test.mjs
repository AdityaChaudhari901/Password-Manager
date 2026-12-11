import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { isRequest, isResponse } from './protocol.ts';

const fixtures = JSON.parse(
  readFileSync(
    new URL('../../tests/fixtures/protocol.json', import.meta.url),
    'utf8',
  ),
);

test('accepts shared v1 requests and rejects mismatches', () => {
  for (const message of fixtures.requests.valid)
    assert.ok(isRequest(message), JSON.stringify(message));
  for (const message of [
    ...fixtures.requests.invalid,
    ...fixtures.requests.mismatch,
  ]) {
    assert.equal(isRequest(message), false, JSON.stringify(message));
  }
});

test('accepts shared replies and fixed errors and rejects mismatches', () => {
  for (const message of fixtures.responses.valid)
    assert.ok(isResponse(message), JSON.stringify(message));
  for (const [code, message] of Object.entries(fixtures.errors)) {
    assert.ok(
      isResponse({ version: 1, id: 'id', ok: false, error: { code, message } }),
      code,
    );
  }
  for (const message of [
    ...fixtures.responses.invalid,
    ...fixtures.responses.mismatch,
  ]) {
    assert.equal(isResponse(message), false, JSON.stringify(message));
  }
});
