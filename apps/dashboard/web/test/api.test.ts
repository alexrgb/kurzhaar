import assert from 'node:assert/strict';
import test from 'node:test';
import { createApi, siblingOrigin, Unauthorized } from '../src/lib/api.ts';

const origins = { app: 'https://app-api.x.org', admin: 'https://admin-api.x.org' };

test('the other hosts are named from the host of the page, port included', () => {
  assert.equal(siblingOrigin({ protocol: 'https:', host: 'app.x.org:8443' }, 'app-api'), 'https://app-api.x.org:8443');
});

// verifies: REQ-WEB-BP8X.S2 (an expired session is renewed once; a refusal sends the user to sign in)
test('an expired session is renewed once and the read is repeated', async () => {
  const calls: string[] = [];
  let expired = true;
  const fake = (async (url: string, init?: RequestInit) => {
    calls.push(`${init?.method ?? 'GET'} ${url}`);
    if (url.endsWith('/auth/refresh')) { expired = false; return new Response(null, { status: 204 }); }
    return expired ? new Response(null, { status: 401 }) : Response.json([{ id: 's', name: 'S', timezone: 'UTC' }]);
  }) as typeof fetch;
  const sites = await createApi(origins, fake).sites();
  assert.equal(sites[0]!.id, 's');
  assert.deepEqual(calls, ['GET https://app-api.x.org/dashboard/v1/sites', 'POST https://admin-api.x.org/admin/v1/auth/refresh', 'GET https://app-api.x.org/dashboard/v1/sites']);
});

test('a failed renewal is Unauthorized, and a server error is not', async () => {
  const refused = (async () => new Response(null, { status: 401 })) as typeof fetch;
  await assert.rejects(createApi(origins, refused).sites(), Unauthorized);
  const broken = (async () => new Response(null, { status: 500 })) as typeof fetch;
  await assert.rejects(createApi(origins, broken).sites(), (e: Error) => !(e instanceof Unauthorized));
});

test('a state change carries the CSRF header and the cookie', async () => {
  let seen: RequestInit | undefined;
  const fake = (async (_u: string, init?: RequestInit) => { seen = init; return new Response(null, { status: 204 }); }) as typeof fetch;
  assert.equal(await createApi(origins, fake).signIn('a@b.c', 'pw'), 'ok');
  assert.equal((seen!.headers as Record<string, string>)['x-kurzhaar-csrf'], '1');
  assert.equal(seen!.credentials, 'include');
  const throttled = (async () => new Response(null, { status: 429 })) as typeof fetch;
  assert.equal(await createApi(origins, throttled).signIn('a@b.c', 'pw'), 'throttled');
});
