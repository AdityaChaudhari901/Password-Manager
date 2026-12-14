import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';

const pages = new Map(
  ['identifier', 'login', 'signup'].map((name) => [
    `/${name}`,
    readFileSync(new URL(`./${name}.html`, import.meta.url)),
  ]),
);

export function startFixtures(port) {
  return createServer((request, response) => {
    if (request.method !== 'GET') {
      response.writeHead(405, { Allow: 'GET' }).end();
      return;
    }
    const page = pages.get(request.url);
    if (!page) {
      response.writeHead(404).end();
      return;
    }
    response
      .writeHead(200, {
        'Content-Type': 'text/html; charset=utf-8',
        'Content-Security-Policy':
          "default-src 'none'; form-action 'none'; base-uri 'none'; frame-ancestors 'none'",
        'Cache-Control': 'no-store',
      })
      .end(page);
  }).listen(port, '127.0.0.1');
}

if (import.meta.main) {
  startFixtures(4174).once('listening', () => {
    console.log(
      'Synthetic fixtures: http://127.0.0.1:4174/identifier, /login and /signup',
    );
  });
}
