import assert from 'node:assert/strict';
import test from 'node:test';
import { createSession } from '@kurzhaar/web-shared/session';
import { createApi, Unauthorized } from '../src/lib/api.ts';

const admin = 'https://admin-api.x.org';
const app = 'https://app-api.x.org';

// verifies: REQ-WEB-BP8X.S2 (an expired session is renewed once; a refusal sends the user to sign in)
test('a read of the dashboard backend renews an expired session once', async () => {
  const calls: string[] = [];
  let expired = true;
  const fake = (async (url: string, init?: RequestInit) => {
    calls.push(`${init?.method ?? 'GET'} ${url}`);
    if (url.endsWith('/auth/refresh')) { expired = false; return new Response(null, { status: 204 }); }
    return expired ? new Response(null, { status: 401 }) : Response.json([{ id: 's', name: 'S', timezone: 'UTC' }]);
  }) as typeof fetch;
  const sites = await createApi(app, createSession(admin, fake)).sites();
  assert.equal(sites[0]!.id, 's');
  assert.deepEqual(calls, ['GET https://app-api.x.org/dashboard/v1/sites', 'POST https://admin-api.x.org/admin/v1/auth/refresh', 'GET https://app-api.x.org/dashboard/v1/sites']);
});

test('a failed renewal is Unauthorized, and a server error is not', async () => {
  const refused = (async () => new Response(null, { status: 401 })) as typeof fetch;
  await assert.rejects(createApi(app, createSession(admin, refused)).sites(), Unauthorized);
  const broken = (async () => new Response(null, { status: 500 })) as typeof fetch;
  await assert.rejects(createApi(app, createSession(admin, broken)).sites(), (e: Error) => !(e instanceof Unauthorized));
});

// verifies: REQ-WEB-4BVA.S2 (the previous period is read as a summary of its own dates)
test('the summary of a period is one read of the summary report', async () => {
  const calls: string[] = [];
  const fake = (async (url: string) => (calls.push(url), Response.json({ visitors: 1 }))) as typeof fetch;
  const s = await createApi(app, createSession(admin, fake)).summary('a b', '2026-02-25', '2026-03-03');
  assert.equal(s.visitors, 1);
  assert.deepEqual(calls, ['https://app-api.x.org/dashboard/v1/sites/a%20b/stats/summary?from=2026-02-25&to=2026-03-03']);
});
