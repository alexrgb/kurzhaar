// API keys: the shared format, issuing over HTTP, and what the services' view shows.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { hashOf, isWellFormed, newApiKey, prefixOf } from '../src/apikeys.ts';
import { connect, skip } from './db.ts';
import { addUser, owner, withRig, type Browser } from './rig.ts';

const VECTORS = JSON.parse(
  readFileSync(join(dirname(fileURLToPath(import.meta.url)), '..', '..', '..', '..', '..', 'contracts', 'api-keys', 'vectors.json'), 'utf8'),
) as { vectors: { key: string; prefix: string; hash: string }[]; malformed: { key: string }[] };

interface KeyBody {
  id: string;
  key?: string;
  prefix: string;
  scopes: string[];
  siteIds: string[];
  expiresAt: string | null;
  revokedAt: string | null;
}

async function issue(b: Browser, body: Record<string, unknown>): Promise<Response> {
  return b.req('POST', '/admin/v1/api-keys', { name: 'Reporting', scopes: ['read:stats'], ...body });
}

async function site(b: Browser): Promise<string> {
  const res = await b.req('POST', '/admin/v1/sites', { name: 'Blog' });
  return ((await res.json()) as { id: string }).id;
}

// verifies: REQ-ADMIN-NP2N.S1 (the admin's key code gives every shared vector's prefix and hash)
test('the key format follows the shared vectors', () => {
  for (const v of VECTORS.vectors) {
    assert.ok(isWellFormed(v.key), v.key);
    assert.equal(prefixOf(v.key), v.prefix);
    assert.equal(hashOf(v.key), v.hash);
  }
  for (const m of VECTORS.malformed) assert.ok(!isWellFormed(m.key), m.key);
  const keys = new Set<string>();
  for (let i = 0; i < 2000; i++) {
    const k = newApiKey();
    assert.ok(isWellFormed(k), k);
    keys.add(k);
  }
  assert.equal(keys.size, 2000);
});

// verifies: REQ-ADMIN-NP2N.S2 (the response holds the full key; the database only its prefix and hash)
// verifies: REQ-AUTH-SBHM.S1 (the key is shown once; later reads show only the prefix)
test('a key is shown once and stored as prefix and hash', { skip }, () =>
  withRig(async (r) => {
    const o = await owner(r);
    const s = await site(o);
    const expiresAt = new Date(r.now.ms + 30 * 86_400_000).toISOString();
    const res = await issue(o, { scopes: ['read:stats', 'stream:read'], siteIds: [s], expiresAt });
    assert.equal(res.status, 201);
    const created = (await res.json()) as KeyBody;
    assert.ok(isWellFormed(created.key!));
    assert.equal(created.prefix, prefixOf(created.key!));
    assert.deepEqual(created.scopes, ['read:stats', 'stream:read']);
    assert.deepEqual(created.siteIds, [s]);
    assert.equal(created.expiresAt, expiresAt);

    const listed = (await (await o.req('GET', '/admin/v1/api-keys')).json()) as KeyBody[];
    assert.equal(listed.length, 1);
    assert.equal(listed[0]!.key, undefined);
    assert.equal(listed[0]!.prefix, created.prefix);

    const { rows } = await r.db.admin.query('SELECT * FROM api_keys');
    assert.equal(rows[0].hash, hashOf(created.key!));
    assert.ok(!JSON.stringify(rows).includes(created.key!));
    const audit = await r.db.admin.query("SELECT target, details FROM audit_log WHERE action = 'api_key.create'");
    assert.equal(audit.rows[0].target, created.prefix);
    assert.ok(!JSON.stringify(audit.rows).includes(created.key!) && !JSON.stringify(audit.rows).includes(rows[0].hash));
    assert.ok(!r.output.join('').includes(created.key!));
  }));

// verifies: REQ-ADMIN-NP2N.S3 (an unknown scope: 400 and no key)
// verifies: REQ-ADMIN-NP2N.S4 (an unknown site: 400)
test('scopes, sites and expiry are checked', { skip }, () =>
  withRig(async (r) => {
    const o = await owner(r);
    const s = await site(o);
    await o.req('DELETE', `/admin/v1/sites/${s}`);
    for (const body of [
      { scopes: ['write:everything'] },
      { scopes: [] },
      { scopes: 'read:stats' },
      { siteIds: ['nosuchsite'] },
      { siteIds: [s] },
      { expiresAt: new Date(r.now.ms - 1000).toISOString() },
      { expiresAt: 'tomorrow' },
      { name: '' },
    ]) {
      assert.equal((await issue(o, body)).status, 400, JSON.stringify(body));
    }
    assert.equal((await r.db.admin.query('SELECT count(*)::int AS n FROM api_keys')).rows[0].n, 0);
  }));

// verifies: REQ-AUTH-ZDDT.S1 (the audit log has the actor, the key prefix and the time)
// verifies: REQ-ADMIN-M6W0.S3 (the services' channel hears of it)
test('revoking a key', { skip }, () =>
  withRig(async (r) => {
    const o = await owner(r);
    const created = (await (await issue(o, {})).json()) as KeyBody;
    const listener = await connect(r.db.migrateUrl);
    let heard = 0;
    listener.on('notification', (n) => {
      if (n.channel === 'kurzhaar_api_keys') heard++;
    });
    await listener.query('LISTEN kurzhaar_api_keys');
    try {
      assert.equal((await o.req('DELETE', `/admin/v1/api-keys/${created.id}`)).status, 204);
      assert.equal((await o.req('DELETE', `/admin/v1/api-keys/${created.id}`)).status, 404);
      await listener.query('SELECT 1');
      assert.ok(heard >= 1);
    } finally {
      await listener.end();
    }
    const { rows } = await r.db.admin.query('SELECT prefix, revoked_at FROM service_api_keys');
    assert.equal(rows[0].prefix, created.prefix);
    assert.ok(rows[0].revoked_at instanceof Date);
    const me = (await (await o.req('GET', '/admin/v1/me')).json()) as { id: string };
    const entry = (await r.db.admin.query("SELECT actor, target, at FROM audit_log WHERE action = 'api_key.revoke'")).rows[0];
    assert.deepEqual([entry.actor, entry.target], [me.id, created.prefix]);
    assert.ok(entry.at instanceof Date);
  }));

test('viewers have no access to keys, admins issue and revoke them', { skip }, () =>
  withRig(async (r) => {
    const viewer = await addUser(r, 'viewer');
    assert.equal((await viewer.req('GET', '/admin/v1/api-keys')).status, 403);
    assert.equal((await issue(viewer, {})).status, 403);
    const admin = await addUser(r, 'admin', 'admin@example.com');
    const created = (await (await issue(admin, {})).json()) as KeyBody;
    assert.equal((await viewer.req('DELETE', `/admin/v1/api-keys/${created.id}`)).status, 403);
    assert.equal((await admin.req('DELETE', `/admin/v1/api-keys/${created.id}`)).status, 204);
  }));
