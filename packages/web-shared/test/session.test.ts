import assert from 'node:assert/strict';
import test from 'node:test';
import { createSession, siblingOrigin } from '../src/session.ts';

const admin = 'https://admin-api.x.org';

test('the other hosts are named from the host of the page, port included', () => {
  assert.equal(siblingOrigin({ protocol: 'https:', host: 'app.x.org:8443' }, 'app-api'), 'https://app-api.x.org:8443');
  assert.equal(siblingOrigin({ protocol: 'http:', host: 'admin.kurzhaar.localhost' }, 'admin-api'), 'http://admin-api.kurzhaar.localhost');
});

// verifies: REQ-WEB-BP8X.S1 (one sign-in: a state change carries the cookie and the CSRF header)
test('a state change carries the CSRF header and the cookie', async () => {
  let seen: RequestInit | undefined;
  const fake = (async (_u: string, init?: RequestInit) => { seen = init; return new Response(null, { status: 204 }); }) as typeof fetch;
  assert.equal(await createSession(admin, fake).signIn('a@b.c', 'pw'), 'ok');
  assert.equal((seen!.headers as Record<string, string>)['x-kurzhaar-csrf'], '1');
  assert.equal(seen!.credentials, 'include');
  const throttled = (async () => new Response(null, { status: 429 })) as typeof fetch;
  assert.equal(await createSession(admin, throttled).signIn('a@b.c', 'pw'), 'throttled');
});

test('a GET has no CSRF header and a body is sent as JSON', async () => {
  const seen: RequestInit[] = [];
  const fake = (async (_u: string, init?: RequestInit) => { seen.push(init!); return new Response(null, { status: 204 }); }) as typeof fetch;
  const s = createSession(admin, fake);
  await s.call('https://x/y');
  await s.call('https://x/y', { method: 'PATCH', body: { name: 'n' } });
  assert.equal(seen[0]!.headers, undefined);
  assert.equal(seen[1]!.body, '{"name":"n"}');
  assert.equal((seen[1]!.headers as Record<string, string>)['x-kurzhaar-csrf'], '1');
});

test('me is undefined without a session and the renewal happens once', async () => {
  let refreshes = 0;
  const fake = (async (url: string) => { if (url.endsWith('/refresh')) refreshes++; return new Response(null, { status: 401 }); }) as typeof fetch;
  assert.equal(await createSession(admin, fake).me(), undefined);
  assert.equal(refreshes, 1);
});
