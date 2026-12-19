import assert from 'node:assert/strict';
import test from 'node:test';
import { createSession } from '@kurzhaar/web-shared/session';
import { createApi, Failed } from '../src/lib/api.ts';

const admin = 'https://admin-api.x.org';

function recorder(answer: (url: string, init: RequestInit) => Response) {
  const calls: { method: string; url: string; body?: unknown; csrf?: string }[] = [];
  const fake = (async (url: string, init: RequestInit = {}) => {
    calls.push({ method: init.method ?? 'GET', url, body: init.body ? JSON.parse(init.body as string) : undefined, csrf: (init.headers as Record<string, string> | undefined)?.['x-kurzhaar-csrf'] });
    return answer(url, init);
  }) as typeof fetch;
  return { calls, api: createApi(admin, createSession(admin, fake)) };
}

// verifies: REQ-WEB-GM5B.S1 (create, rename, delete a site; add and revoke a site key)
test('the site calls use the admin API paths and carry the CSRF header on changes', async () => {
  const { calls, api } = recorder(() => Response.json({}, { status: 200 }));
  await api.createSite('Shop', 'Europe/Kyiv');
  await api.updateSite('a b', { name: 'Shop 2' });
  await api.addSiteKey('s1');
  await api.revokeSiteKey('s1', 'k_1');
  await api.sites();
  assert.deepEqual(calls.map((c) => `${c.method} ${c.url.slice(admin.length)}`), [
    'POST /admin/v1/sites', 'PATCH /admin/v1/sites/a%20b', 'POST /admin/v1/sites/s1/keys', 'DELETE /admin/v1/sites/s1/keys/k_1', 'GET /admin/v1/sites',
  ]);
  assert.deepEqual(calls[0]!.body, { name: 'Shop', timezone: 'Europe/Kyiv' });
  assert.equal(calls[0]!.csrf, '1');
  assert.equal(calls[4]!.csrf, undefined);
});

// verifies: REQ-WEB-GM5B.S4 (an owner adds a user, changes a role or disables a user)
test('the user calls send the role, the password and the disabled flag', async () => {
  const { calls, api } = recorder(() => Response.json({}));
  await api.createUser('a@b.c', 'admin', 'long-enough-password');
  await api.updateUser('u1', { role: 'viewer' });
  await api.updateUser('u1', { disabled: true });
  assert.deepEqual(calls.map((c) => c.body), [{ email: 'a@b.c', role: 'admin', password: 'long-enough-password' }, { role: 'viewer' }, { disabled: true }]);
});

// verifies: REQ-WEB-GM5B.S2 (the key is shown once and can be revoked)
test('an API key is created with its scopes and sites and revoked by id', async () => {
  const { calls, api } = recorder((_u, init) => (init.method === 'DELETE' ? new Response(null, { status: 204 }) : Response.json({ key: 'kz_live_x' }, { status: 201 })));
  const made = await api.createApiKey({ name: 'ci', scopes: ['read:stats'], siteIds: ['s1'] });
  assert.equal(made.key, 'kz_live_x');
  await api.revokeApiKey('id-1');
  assert.deepEqual(calls[0]!.body, { name: 'ci', scopes: ['read:stats'], siteIds: ['s1'] });
  assert.equal(calls[1]!.url, `${admin}/admin/v1/api-keys/id-1`);
});

test('a refusal carries the server message', async () => {
  const { api } = recorder(() => Response.json({ statusCode: 400, message: ['name must be shorter'] }, { status: 400 }));
  await assert.rejects(api.createSite('x', 'UTC'), (e: Failed) => e.message === 'name must be shorter' && e.status === 400);
  const { api: plain } = recorder(() => new Response('oops', { status: 500 }));
  await assert.rejects(plain.sites(), (e: Failed) => e.message === 'The server answered 500.');
});

// verifies: REQ-WEB-4A00.S2 (the form sends the current and the new password to the admin API with the CSRF header)
test('the password change is a POST of both passwords, and a refusal carries the server reason', async () => {
  const { calls, api } = recorder(() => new Response(null, { status: 204 }));
  await api.changePassword('old-password-123', 'new-password-456');
  assert.equal(`${calls[0]!.method} ${calls[0]!.url.slice(admin.length)}`, 'POST /admin/v1/me/password');
  assert.deepEqual(calls[0]!.body, { currentPassword: 'old-password-123', newPassword: 'new-password-456' });
  assert.equal(calls[0]!.csrf, '1');
  const refused = recorder(() => Response.json({ statusCode: 403, message: 'the current password is wrong' }, { status: 403 }));
  await assert.rejects(refused.api.changePassword('x', 'y'), (e: unknown) => e instanceof Failed && e.status === 403 && /current password is wrong/.test(e.message));
});
