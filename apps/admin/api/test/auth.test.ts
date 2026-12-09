// Sign-in, sessions, roles, rate limits, the bootstrap command and the audit log, over HTTP
// against a real Postgres.
import test from 'node:test';
import assert from 'node:assert/strict';
import { createDb, connect, skip } from './db.ts';
import { migrate } from '../src/migrate.ts';
import { addUser, auditActions, owner, OWNER_PW, runCli, withRig } from './rig.ts';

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
    assert.match(cookie, /kz_access=[^;]+; Path=\/admin; Max-Age=900; HttpOnly; Secure; SameSite=Strict/);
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
