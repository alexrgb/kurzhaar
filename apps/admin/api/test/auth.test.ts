// Sign-in, sessions, roles, rate limits, the bootstrap command and the audit log, over HTTP
// against a real Postgres.
import test from 'node:test';
import assert from 'node:assert/strict';
import { createDb, connect, skip } from './db.ts';
import { migrate } from '../src/migrate.ts';
import { addUser, auditActions, KEY, owner, OWNER_PW, runCli, withRig } from './rig.ts';
import { loadConfig } from '../src/config.ts';
import { SessionKey } from '../src/tokens.ts';

// verifies: REQ-ADMIN-0FJJ.S1 (the command creates an owner, audited as system, password not printed)
test('create-owner makes an owner and records it', { skip }, () =>
  withRig(async (r) => {
    const { rows } = await r.db.admin.query("SELECT role FROM users WHERE email = 'owner@example.com'");
    assert.deepEqual(rows, [{ role: 'owner' }]);
    const [entry] = await auditActions(r.db);
    assert.equal(entry!.actor, 'system');
    assert.equal(entry!.action, 'user.create');
    const me = await (await owner(r)).req('GET', '/admin/v1/me');
    assert.equal(((await me.json()) as { role: string }).role, 'owner');
  }));

// verifies: REQ-ADMIN-0FJJ.S2 (a password under 12 characters creates nothing)
test('create-owner refuses a short password and never prints it', { skip }, async () => {
  const db = await createDb();
  try {
    const m = await connect(db.migrateUrl);
    await migrate(m);
    await m.end();
    const url = await db.loginUrl('kurzhaar_admin_app');
    const r = await runCli(['create-owner', '--email', 'a@example.com'], { KURZHAAR_ADMIN_DATABASE_URL: url }, 'short-pw\n');
    assert.notEqual(r.code, 0);
    assert.match(r.out, /at least 12 characters/);
    assert.ok(!r.out.includes('short-pw'));
    assert.equal((await db.admin.query('SELECT count(*)::int AS n FROM users')).rows[0].n, 0);
  } finally {
    await db.drop();
  }
});

// verifies: REQ-ADMIN-0FJJ.S3 (no sign-up, no default account, everything but health needs a session)
// verifies: REQ-ADMIN-AQKQ.S3 (no valid access token: 401, except sign-in, refresh and health)
test('without a session only health and sign-in answer', { skip }, () =>
  withRig(async (r) => {
    const b = r.browser();
    assert.equal((await b.req('GET', '/healthz')).status, 200);
    assert.equal((await b.req('GET', '/admin/v1/me')).status, 401);
    assert.equal((await b.req('GET', '/admin/v1/users')).status, 401);
    assert.equal((await b.req('POST', '/admin/v1/users', { email: 'x@example.com', role: 'owner', password: 'x'.repeat(20) })).status, 401);
    assert.equal((await b.req('POST', '/admin/v1/auth/sign-up', { email: 'x@example.com', password: 'x'.repeat(20) })).status, 404);
    assert.equal((await b.signIn('admin@example.com', 'admin')).status, 401);
    b.jar.set('kz_access', 'not.a.token');
    assert.equal((await b.req('GET', '/admin/v1/me')).status, 401);
  }));

// verifies: REQ-ADMIN-ZSQR.S1 (wrong password and unknown e-mail: same 401, similar time)
test('a wrong password and an unknown account look the same', { skip }, () =>
  withRig(async (r) => {
    const b = r.browser();
    const time = async (email: string) => {
      const t = performance.now();
      const res = await b.signIn(email, 'wrong-password-123');
      return { status: res.status, body: await res.text(), ms: performance.now() - t };
    };
    await time('owner@example.com'); // warm up
    const known = await time('owner@example.com');
    const unknown = await time('nobody@example.com');
    assert.equal(known.status, 401);
    assert.deepEqual([unknown.status, unknown.body], [known.status, known.body]);
    assert.ok(unknown.ms > known.ms / 3 && unknown.ms < known.ms * 3, `${known.ms} vs ${unknown.ms}`);
  }));

// verifies: REQ-ADMIN-ZSQR.S2 (access token older than 15 minutes: 401; refresh issues a new pair)
test('an expired access token is refreshed', { skip }, () =>
  withRig(async (r) => {
    const b = await owner(r);
    const cookie = (await b.signIn('owner@example.com', OWNER_PW)).headers.getSetCookie().join('\n');
    assert.match(cookie, /kz_access=[^;]+; Path=\/; Max-Age=900; HttpOnly; Secure; SameSite=Strict/);
    assert.match(cookie, /kz_refresh=[^;]+; Path=\/admin\/v1\/auth; Max-Age=604800; HttpOnly; Secure; SameSite=Strict/);
    r.now.ms += 15 * 60_000 + 1000;
    assert.equal((await b.req('GET', '/admin/v1/me')).status, 401);
    const old = b.jar.get('kz_refresh');
    assert.equal((await b.req('POST', '/admin/v1/auth/refresh')).status, 204);
    assert.notEqual(b.jar.get('kz_refresh'), old);
    assert.equal((await b.req('GET', '/admin/v1/me')).status, 200);
    const stored = (await r.db.admin.query('SELECT token_hash FROM refresh_sessions')).rows.map((x) => x.token_hash);
    assert.ok(!stored.includes(b.jar.get('kz_refresh')), 'only hashes are stored');
    r.now.ms += 7 * 24 * 3600_000 + 1000;
    assert.equal((await b.req('POST', '/admin/v1/auth/refresh')).status, 401);
  }));

// verifies: REQ-ADMIN-ZSQR.S3 (a reused refresh token is rejected and every session of the user ends)
test('a reused refresh token ends all sessions', { skip }, () =>
  withRig(async (r) => {
    const b = await owner(r);
    const other = await owner(r);
    const stolen = b.jar.get('kz_refresh')!;
    assert.equal((await b.req('POST', '/admin/v1/auth/refresh')).status, 204);
    const thief = r.browser();
    thief.jar.set('kz_refresh', stolen);
    assert.equal((await thief.req('POST', '/admin/v1/auth/refresh')).status, 401);
    assert.equal((await b.req('POST', '/admin/v1/auth/refresh')).status, 401);
    assert.equal((await other.req('POST', '/admin/v1/auth/refresh')).status, 401);
    assert.ok((await auditActions(r.db)).some((e) => e.action === 'session.reuse'));
  }));

// verifies: REQ-ADMIN-ZSQR.S4 (sign-out and a disabled user end the sessions)
test('sign-out and disabling a user end their sessions', { skip }, () =>
  withRig(async (r) => {
    const b = await owner(r);
    assert.equal((await b.req('POST', '/admin/v1/auth/sign-out')).status, 204);
    assert.equal(b.jar.size, 0);

    const o = await owner(r);
    const refresh = o.jar.get('kz_refresh')!;
    await o.req('POST', '/admin/v1/auth/sign-out');
    o.jar.set('kz_refresh', refresh);
    assert.equal((await o.req('POST', '/admin/v1/auth/refresh')).status, 401);

    const admin = await addUser(r, 'admin');
    const me = (await (await admin.req("GET", "/admin/v1/me")).json()) as { id: string; role: string };
    const res = await (await owner(r)).req('PATCH', `/admin/v1/users/${me.id}`, { disabled: true });
    assert.equal(res.status, 200);
    assert.equal((await admin.req('GET', '/admin/v1/me')).status, 401, 'the access token stops at once');
    assert.equal((await admin.req('POST', '/admin/v1/auth/refresh')).status, 401);
    assert.equal((await admin.signIn('admin@example.com', 'admin-password-123')).status, 401);
  }));

// verifies: REQ-ADMIN-ZSQR.S5 (a state change without the CSRF header: 403)
test('a state change needs the CSRF header', { skip }, () =>
  withRig(async (r) => {
    const b = await owner(r);
    const res = await b.req('POST', '/admin/v1/users', { email: 'v@example.com', role: 'viewer', password: 'x'.repeat(20) }, { csrf: false });
    assert.equal(res.status, 403);
    assert.equal((await r.browser().req('POST', '/admin/v1/auth/sign-in', { email: 'owner@example.com', password: OWNER_PW }, { csrf: false })).status, 403);
    assert.equal((await r.db.admin.query("SELECT count(*)::int AS n FROM users WHERE email = 'v@example.com'")).rows[0].n, 0);
  }));

// verifies: REQ-ADMIN-PFAE.S1 (one account guessed: 429 even with the right password, until the window passes)
test('guessing one account is throttled', { skip }, () =>
  withRig(async (r) => {
    const b = r.browser();
    for (let i = 0; i < 5; i++) assert.equal((await b.signIn('owner@example.com', `guess-${i}-xxxxxx`)).status, 401);
    assert.equal((await b.signIn('owner@example.com', OWNER_PW)).status, 429);
    r.now.ms += 15 * 60_000 + 1000;
    assert.equal((await b.signIn('owner@example.com', OWNER_PW)).status, 204);
  }));

// verifies: REQ-ADMIN-PFAE.S2 (one address failing many accounts: 429)
test('one address failing many accounts is throttled', { skip }, () =>
  withRig(async (r) => {
    const b = r.browser();
    for (let i = 0; i < 20; i++) assert.equal((await b.signIn(`user${i}@example.com`, 'wrong-password-1')).status, 401);
    assert.equal((await b.signIn('owner@example.com', OWNER_PW)).status, 429);
  }));

// verifies: REQ-ADMIN-AQKQ.S2 (an admin cannot manage users)
test('only owners manage users', { skip }, () =>
  withRig(async (r) => {
    const admin = await addUser(r, 'admin');
    assert.equal((await admin.req('GET', '/admin/v1/users')).status, 403);
    assert.equal((await admin.req('POST', '/admin/v1/users', { email: 'x@example.com', role: 'owner', password: 'x'.repeat(20) })).status, 403);
    const viewer = await addUser(r, 'viewer');
    assert.equal((await viewer.req('GET', '/admin/v1/me')).status, 200);
    assert.equal((await viewer.req('GET', '/admin/v1/users')).status, 403);
  }));

// verifies: REQ-ADMIN-AQKQ.S4 (the last active owner cannot be demoted or disabled)
// verifies: REQ-ADMIN-8YFB.S2 (a rejected change leaves no audit entry)
test('the last owner stays', { skip }, () =>
  withRig(async (r) => {
    const o = await owner(r);
    const me = (await (await o.req("GET", "/admin/v1/me")).json()) as { id: string; role: string };
    const before = (await auditActions(r.db)).length;
    assert.equal((await o.req('PATCH', `/admin/v1/users/${me.id}`, { role: 'admin' })).status, 409);
    assert.equal((await o.req('PATCH', `/admin/v1/users/${me.id}`, { disabled: true })).status, 409);
    assert.equal((await auditActions(r.db)).length, before);
    // With a second owner, the first may step down.
    await o.req('POST', '/admin/v1/users', { email: 'o2@example.com', role: 'owner', password: 'second-owner-pw' });
    assert.equal((await o.req('PATCH', `/admin/v1/users/${me.id}`, { role: 'admin' })).status, 200);
    assert.equal((await o.req('GET', '/admin/v1/users')).status, 403, 'the new role applies at once');
  }));

// verifies: REQ-ADMIN-8YFB.S1 (sign-ins and user changes are recorded with actor and target)
// verifies: REQ-ADMIN-8YFB.S3 (entries hold the e-mail, never a password or a hash)
// verifies: REQ-ADMIN-KB5M.S3 (no password, cookie or token in the service's output)
test('audit entries and logs hold no secrets', { skip }, () =>
  withRig(async (r) => {
    const o = await owner(r);
    const me = (await (await o.req("GET", "/admin/v1/me")).json()) as { id: string; role: string };
    await o.req('POST', '/admin/v1/users', { email: 'v@example.com', role: 'viewer', password: 'viewer-password-123' });
    await r.browser().signIn('v@example.com', 'wrong-password-999');
    const entries = await auditActions(r.db);
    assert.ok(entries.some((e) => e.action === 'user.sign_in' && e.actor === me.id));
    const created = entries.find((e) => e.action === 'user.create' && e.details.email === 'v@example.com');
    assert.deepEqual(created?.details, { email: 'v@example.com', role: 'viewer' });
    const text = JSON.stringify(entries) + r.output.join('');
    const { rows } = await r.db.admin.query('SELECT password_hash FROM users');
    for (const secret of [OWNER_PW, 'viewer-password-123', 'wrong-password-999', o.jar.get('kz_access')!, o.jar.get('kz_refresh')!, ...rows.map((x) => x.password_hash)]) {
      assert.ok(!text.includes(secret), `a secret leaked: ${secret.slice(0, 6)}…`);
    }
  }));

// verifies: REQ-WEB-BP8X.S4 (one access cookie for both apps: on the whole domain, on every path; the refresh cookie stays on the admin API)
test('with a cookie domain the access cookie is shared and the refresh cookie is not', { skip }, () =>
  withRig(
    async (r) => {
      const b = r.browser();
      const res = await b.signIn('owner@example.com', OWNER_PW);
      const set = res.headers.getSetCookie();
      const access = set.find((c) => c.startsWith('kz_access='))!;
      const refresh = set.find((c) => c.startsWith('kz_refresh='))!;
      assert.match(access, /; Path=\/; Domain=\.kurzhaar\.localhost; Max-Age=900; HttpOnly; Secure; SameSite=Strict$/);
      assert.doesNotMatch(refresh, /Domain=/);
      assert.match(refresh, /; Path=\/admin\/v1\/auth;/);
      const out = (await b.req('POST', '/admin/v1/auth/sign-out')).headers.getSetCookie();
      assert.match(out.find((c) => c.startsWith('kz_access='))!, /Domain=\.kurzhaar\.localhost; Max-Age=0/);
    },
    { KURZHAAR_ADMIN_COOKIE_DOMAIN: '.kurzhaar.localhost' },
  ));

test('a cookie domain must be a plain lowercase domain', () => {
  const base = { KURZHAAR_ADMIN_DATABASE_URL: 'postgres://u@h/d', KURZHAAR_ADMIN_SESSION_KEY: KEY };
  assert.equal(loadConfig({ ...base, KURZHAAR_ADMIN_COOKIE_DOMAIN: '.example.org' }).cookieDomain, '.example.org');
  assert.equal(loadConfig(base).cookieDomain, undefined);
  for (const bad of ['example.org; Path=/', 'Example.org', 'localhost', 'a b.example.org', '.']) {
    assert.throws(() => loadConfig({ ...base, KURZHAAR_ADMIN_COOKIE_DOMAIN: bad }), /KURZHAAR_ADMIN_COOKIE_DOMAIN/, bad);
  }
});

// verifies: REQ-DASHBOARD-1GGW.S3 (the command prints the public key and never the seed)
test('session-public-key prints the public half only', async () => {
  const r = await runCli(['session-public-key'], { KURZHAAR_ADMIN_SESSION_KEY: KEY }, '');
  assert.equal(r.code, 0, r.out);
  const printed = r.out.trim();
  assert.match(printed, /^[0-9a-f]{64}$/);
  assert.equal(printed, SessionKey.fromHex('k', KEY).publicKeyHex());
  assert.ok(!r.out.includes(KEY));
  const bad = await runCli(['session-public-key'], { KURZHAAR_ADMIN_SESSION_KEY: 'nope' }, '');
  assert.notEqual(bad.code, 0);
  assert.ok(!bad.out.includes('nope'));
});

const NEW_PW = 'brand-new-password-456';
const change = (b: ReturnType<typeof Object>, current: string, next: string, opts?: { csrf?: boolean }) =>
  (b as { req: (m: string, p: string, body?: unknown, o?: { csrf?: boolean }) => Promise<Response> }).req(
    'POST',
    '/admin/v1/me/password',
    { currentPassword: current, newPassword: next },
    opts,
  );

// verifies: REQ-ADMIN-73C6.S1 (a user of any role changes their own password; other sessions end; this browser stays in; audited without the password)
test('every role changes its own password and the other sessions end', { skip }, () =>
  withRig(async (r) => {
    // A viewer, who has no other section, can change the password too (made first: the owner's changes below).
    const viewer = await addUser(r, 'viewer');
    const here = await owner(r);
    const elsewhere = await owner(r);
    assert.equal((await change(here, OWNER_PW, NEW_PW)).status, 204);
    // This browser has fresh cookies and is still in.
    assert.equal((await here.req('GET', '/admin/v1/me')).status, 200);
    assert.equal((await here.req('POST', '/admin/v1/auth/refresh')).status, 204);
    // The other browser cannot renew its session any more.
    elsewhere.jar.delete('kz_access');
    assert.equal((await elsewhere.req('POST', '/admin/v1/auth/refresh')).status, 401);
    // Only the new password signs in.
    assert.equal((await r.browser().signIn('owner@example.com', OWNER_PW)).status, 401);
    assert.equal((await r.browser().signIn('owner@example.com', NEW_PW)).status, 204);
    const entries = (await r.db.admin.query("SELECT actor, target, details FROM audit_log WHERE action = 'user.password_change'")).rows;
    assert.equal(entries.length, 1);
    assert.equal(entries[0].actor, entries[0].target);
    assert.ok(!JSON.stringify(entries).includes(NEW_PW) && !JSON.stringify(entries).includes(OWNER_PW));
    assert.equal((await change(viewer, 'viewer-password-123', NEW_PW)).status, 204);
    assert.equal((await r.browser().signIn('viewer@example.com', NEW_PW)).status, 204);
    assert.ok(!r.output.join('').includes(NEW_PW));
  }));

// verifies: REQ-ADMIN-73C6.S2 (a wrong current password: 403, nothing changes, no audit entry)
test('a wrong current password changes nothing', { skip }, () =>
  withRig(async (r) => {
    const b = await owner(r);
    assert.equal((await change(b, 'not-the-password-1', NEW_PW)).status, 403);
    assert.equal((await r.browser().signIn('owner@example.com', OWNER_PW)).status, 204);
    assert.equal((await r.browser().signIn('owner@example.com', NEW_PW)).status, 401);
    assert.equal((await r.db.admin.query("SELECT count(*)::int AS n FROM audit_log WHERE action = 'user.password_change'")).rows[0].n, 0);
  }));

// verifies: REQ-ADMIN-73C6.S3 (many wrong current passwords: 429 even with the right one, until the window passes)
test('guessing the current password through a session is throttled', { skip }, () =>
  withRig(async (r) => {
    const b = await owner(r);
    for (let i = 0; i < 5; i++) assert.equal((await change(b, `guess-${i}-xxxxxx`, NEW_PW)).status, 403);
    assert.equal((await change(b, OWNER_PW, NEW_PW)).status, 429);
    r.now.ms += 15 * 60_000 + 1000;
    // The access token (15 minutes) has expired by now: renew, then change.
    assert.equal((await b.req('POST', '/admin/v1/auth/refresh')).status, 204);
    assert.equal((await change(b, OWNER_PW, NEW_PW)).status, 204);
  }));

// verifies: REQ-ADMIN-73C6.S4 (a short new password or the same one: 400, nothing changes)
test('an unusable new password is refused', { skip }, () =>
  withRig(async (r) => {
    const b = await owner(r);
    assert.equal((await change(b, OWNER_PW, 'short')).status, 400);
    assert.equal((await change(b, OWNER_PW, OWNER_PW)).status, 400);
    assert.equal((await b.req('POST', '/admin/v1/me/password', { currentPassword: OWNER_PW })).status, 400);
    assert.equal((await r.browser().signIn('owner@example.com', OWNER_PW)).status, 204);
    assert.equal((await r.db.admin.query("SELECT count(*)::int AS n FROM audit_log WHERE action = 'user.password_change'")).rows[0].n, 0);
  }));

// verifies: REQ-ADMIN-73C6.S5 (no session: 401; no CSRF header: 403)
test('changing the password needs a session and the CSRF header', { skip }, () =>
  withRig(async (r) => {
    assert.equal((await change(r.browser(), OWNER_PW, NEW_PW)).status, 401);
    const b = await owner(r);
    assert.equal((await change(b, OWNER_PW, NEW_PW, { csrf: false })).status, 403);
    assert.equal((await r.browser().signIn('owner@example.com', OWNER_PW)).status, 204);
  }));
