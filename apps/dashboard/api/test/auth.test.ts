// Who is answered: only a request with an unexpired access token of the admin backend.
import test from 'node:test';
import assert from 'node:assert/strict';
import { generateKeyPairSync } from 'node:crypto';
import { NOW_S, startService } from './support.ts';

const URL_OK = '/dashboard/v1/sites';
const STATS = '/dashboard/v1/sites/acme/stats/summary?from=2026-03-01&to=2026-03-02';

// verifies: REQ-DASHBOARD-1GGW.S1 (every role is answered)
test('a user of any role is answered', async () => {
  const s = await startService();
  try {
    for (const role of ['viewer', 'admin', 'owner']) {
      assert.equal((await s.get(URL_OK, s.signer.token(NOW_S, { role }))).status, 200, role);
    }
  } finally {
    await s.close();
  }
});

// verifies: REQ-DASHBOARD-1GGW.S2 (a missing, expired, foreign, changed or odd token is 401 and no query runs)
test('anything but a valid unexpired token is 401 and no query runs', async () => {
  const s = await startService();
  try {
    const other = generateKeyPairSync('ed25519').privateKey;
    const good = s.signer.token(NOW_S);
    const [h, p, sig] = good.split('.') as [string, string, string];
    const claims = JSON.parse(Buffer.from(p, 'base64url').toString());
    const forged = Buffer.from(JSON.stringify({ ...claims, role: 'owner' })).toString('base64url');
    const bad: [string, string | null][] = [
      ['no cookie', null],
      ['empty', ''],
      ['not a token', 'abc'],
      ['expired', s.signer.token(NOW_S - 901)],
      ['expires now', s.signer.token(NOW_S - 900)],
      ['another key', s.signer.token(NOW_S, {}, undefined, other)],
      ['changed claims', `${h}.${forged}.${sig}`],
      ['another issuer', s.signer.token(NOW_S, { iss: 'someone' })],
      ['no subject', s.signer.token(NOW_S, { sub: undefined })],
      ['no role', s.signer.token(NOW_S, { role: undefined })],
      ['alg none', `${Buffer.from('{"alg":"none"}').toString('base64url')}.${p}.`],
      ['alg HS256', s.signer.token(NOW_S, {}, { alg: 'HS256', typ: 'JWT' })],
      ['two parts', `${h}.${p}`],
    ];
    for (const [name, token] of bad) {
      for (const path of [URL_OK, STATS, '/dashboard/v1/sites/acme/freshness']) {
        const r = await s.get(path, token);
        assert.equal(r.status, 401, `${name}: ${path}`);
        assert.deepEqual(r.body, { statusCode: 401, message: 'not signed in' }, name);
      }
    }
    assert.deepEqual(s.queries, []);
    // The same token is fine until it expires.
    assert.equal((await s.get(URL_OK, s.signer.token(NOW_S - 899))).status, 200);
  } finally {
    await s.close();
  }
});

// verifies: REQ-DASHBOARD-1GGW.S1 (the token is read from the cookie only)
test('a token in a header or the address is not read', async () => {
  const s = await startService();
  try {
    const token = s.signer.token(NOW_S);
    for (const init of [{ headers: { authorization: `Bearer ${token}` } }, { headers: { 'x-kz-access': token } }]) {
      assert.equal((await fetch(s.base + URL_OK, init)).status, 401);
    }
    assert.equal((await fetch(`${s.base}${URL_OK}?kz_access=${token}`)).status, 401);
    // Other cookies around it do not matter.
    const res = await fetch(s.base + URL_OK, { headers: { cookie: `a=1; kz_access=${token}; b=2` } });
    assert.equal(res.status, 200);
  } finally {
    await s.close();
  }
});

test('the health endpoints need no session and the service writes nothing', async () => {
  const s = await startService();
  try {
    assert.equal((await s.get('/healthz', null)).status, 200);
    // Postgres is not reachable in this rig, so the service is alive but not ready.
    assert.ok([200, 503].includes((await s.get('/readyz', null)).status));
    for (const method of ['POST', 'PUT', 'PATCH', 'DELETE']) {
      const res = await fetch(s.base + URL_OK, { method, headers: { cookie: `kz_access=${s.signer.token(NOW_S)}`, 'x-kurzhaar-csrf': '1' } });
      assert.equal(res.status, 404, method);
    }
  } finally {
    await s.close();
  }
});
