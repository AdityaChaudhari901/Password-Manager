import assert from 'node:assert/strict';
import { once } from 'node:events';
import { after, before, test } from 'node:test';
import { startFixtures } from './server.mjs';

let server;
let origin;

before(async () => {
  server = startFixtures(0);
  await once(server, 'listening');
  const { address, port } = server.address();
  assert.equal(address, '127.0.0.1');
  origin = `http://${address}:${port}`;
});

after(() => server?.[Symbol.asyncDispose]());

test('serves the synthetic login and registration pages with submissions disabled', async () => {
  for (const [path, field] of [
    ['/login', 'current-password'],
    ['/signup', 'new-password'],
  ]) {
    const response = await fetch(origin + path);
    assert.equal(response.status, 200);
    assert.match(
      response.headers.get('content-security-policy'),
      /form-action 'none'/,
    );
    const html = await response.text();
    assert.match(html, /Synthetic fixture/);
    assert.ok(html.includes(`autocomplete="${field}"`));
  }
});

test('rejects submission requests', async () => {
  const response = await fetch(`${origin}/login`, { method: 'POST' });
  assert.equal(response.status, 405);
});

test('serves only fixture routes', async () => {
  const response = await fetch(`${origin}/package.json`);
  assert.equal(response.status, 404);
});
