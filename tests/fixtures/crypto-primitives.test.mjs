import assert from 'node:assert/strict';
import { argon2Sync, createCipheriv, createDecipheriv } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

// Independently check the public fixtures before the Rust core consumes them.
const { argon2id, aes256Gcm } = JSON.parse(
  readFileSync(new URL('./crypto-primitives.json', import.meta.url), 'utf8'),
);

function decode(hex) {
  assert.match(hex, /^(?:[0-9a-f]{2})+$/);
  return Buffer.from(hex, 'hex');
}

test('the public Argon2id fixture matches RFC 9106 section 5.3', () => {
  const expected = decode(argon2id.tagHex);
  const result = argon2Sync('argon2id', {
    message: decode(argon2id.passwordHex),
    nonce: decode(argon2id.saltHex),
    memory: argon2id.memoryKiB,
    passes: argon2id.iterations,
    parallelism: argon2id.parallelism,
    secret: decode(argon2id.secretHex),
    associatedData: decode(argon2id.associatedDataHex),
    tagLength: expected.length,
  });
  assert.deepEqual(result, expected);
});

const key = decode(aes256Gcm.keyHex);
const nonce = decode(aes256Gcm.nonceHex);
const aad = decode(aes256Gcm.associatedDataHex);
const plaintext = decode(aes256Gcm.plaintextHex);
const ciphertext = decode(aes256Gcm.ciphertextHex);
const tag = decode(aes256Gcm.tagHex);

function decipher(associatedData, authTag) {
  const context = createDecipheriv('aes-256-gcm', key, nonce, {
    authTagLength: 16,
  });
  context.setAAD(associatedData);
  context.setAuthTag(authTag);
  return context;
}

test('the public AES-256-GCM fixture matches NIST example 5', () => {
  const cipher = createCipheriv('aes-256-gcm', key, nonce, {
    authTagLength: 16,
  });
  cipher.setAAD(aad);
  assert.deepEqual(
    Buffer.concat([cipher.update(plaintext), cipher.final()]),
    ciphertext,
  );
  assert.deepEqual(cipher.getAuthTag(), tag);

  const context = decipher(aad, tag);
  assert.deepEqual(
    Buffer.concat([context.update(ciphertext), context.final()]),
    plaintext,
  );
});

test('AES-256-GCM rejects changes to AAD, ciphertext, and the tag', () => {
  const flipFirstByte = (bytes) => {
    const copy = Buffer.from(bytes);
    copy[0] ^= 1;
    return copy;
  };
  for (const [label, associatedData, encrypted, authTag] of [
    ['AAD', flipFirstByte(aad), ciphertext, tag],
    ['ciphertext', aad, flipFirstByte(ciphertext), tag],
    ['tag', aad, ciphertext, flipFirstByte(tag)],
  ]) {
    const context = decipher(associatedData, authTag);
    context.update(encrypted);
    assert.throws(() => context.final(), undefined, label);
  }
});
