// Sites and site keys over HTTP, checked through the view the collector reads.
import test from 'node:test';
import assert from 'node:assert/strict';
import { isTimeZone, newSiteId, newSiteKey } from '../src/sites.ts';
import { connect, skip, type TestDb } from './db.ts';
import { addUser, auditActions, owner, withRig, type Browser } from './rig.ts';

interface SiteBody {
  id: string;
  name: string;
  timezone: string;
  enabled: boolean;
  keys: { key: string; revokedAt: string | null }[];
}

async function collectorKeys(db: TestDb): Promise<{ key: string; site_id: string }[]> {
  return (await db.admin.query('SELECT key, site_id FROM collector_site_keys ORDER BY key')).rows;
}

async function create(b: Browser, body: unknown = { name: 'Blog', timezone: 'Europe/Kyiv' }): Promise<SiteBody> {
  const res = await b.req('POST', '/admin/v1/sites', body);
  assert.equal(res.status, 201, await res.clone().text());
  return (await res.json()) as SiteBody;
}

test('generated ids and keys have their shapes, time zones are checked', () => {
  assert.match(newSiteId(), /^[a-z0-9]{12}$/);
  assert.match(newSiteKey(), /^[A-Za-z0-9_-]{24}$/);
  assert.ok(isTimeZone('Europe/Kyiv'));
  assert.ok(isTimeZone('UTC'));
  assert.ok(isTimeZone('America/Argentina/Buenos_Aires'));
  for (const tz of ['Mars/Olympus', '+02:00', '', 'Europe/Kyiv; DROP']) assert.ok(!isTimeZone(tz), tz);
});

// verifies: REQ-ADMIN-A5AQ.S1 (a new site has a generated id, is enabled and has one key)
test('creating a site gives it an id and a key the collector sees', { skip }, () =>
  withRig(async (r) => {
    const site = await create(await owner(r));
    assert.match(site.id, /^[a-z0-9]{12}$/);
    assert.equal(site.enabled, true);
    assert.equal(site.timezone, 'Europe/Kyiv');
    assert.equal(site.keys.length, 1);
    assert.deepEqual(await collectorKeys(r.db), [{ key: site.keys[0]!.key, site_id: site.id }]);
    const plain = await create(await owner(r), { name: 'Shop' });
    assert.equal(plain.timezone, 'UTC');
  }));

// verifies: REQ-ADMIN-A5AQ.S2 (renaming or a new time zone keeps the id; setting the id is rejected)
test('the site id never changes', { skip }, () =>
  withRig(async (r) => {
    const o = await owner(r);
    const site = await create(o);
    const res = await o.req('PATCH', `/admin/v1/sites/${site.id}`, { name: 'Journal', timezone: 'America/New_York' });
    assert.equal(res.status, 200);
    const updated = (await res.json()) as SiteBody;
    assert.deepEqual([updated.id, updated.name, updated.timezone, updated.enabled], [site.id, 'Journal', 'America/New_York', true]);
    assert.equal((await o.req('PATCH', `/admin/v1/sites/${site.id}`, { id: 'other' })).status, 400);
    assert.equal((await o.req('POST', '/admin/v1/sites', { id: 'mine', name: 'X' })).status, 400);
    const again = (await (await o.req('GET', `/admin/v1/sites/${site.id}`)).json()) as SiteBody;
    assert.equal(again.id, site.id);
    assert.equal(again.name, 'Journal');
  }));

// verifies: REQ-ADMIN-A5AQ.S3 (disabling hides the keys from the collector, enabling brings them back)
// verifies: REQ-ADMIN-8YFB.S1 (the change is recorded with actor, action, site and time)
// verifies: REQ-ADMIN-M6W0.S1 (the collector's channel hears of it after the commit)
test('disabling and enabling a site', { skip }, () =>
  withRig(async (r) => {
    const o = await owner(r);
    const site = await create(o);
    const listener = await connect(r.db.migrateUrl);
    let heard = 0;
    listener.on('notification', (n) => {
      if (n.channel === 'kurzhaar_sites') heard++;
    });
    await listener.query('LISTEN kurzhaar_sites');
    try {
      assert.equal((await o.req('PATCH', `/admin/v1/sites/${site.id}`, { enabled: false })).status, 200);
      assert.deepEqual(await collectorKeys(r.db), []);
      await listener.query('SELECT 1');
      assert.ok(heard >= 1);
      const me = (await (await o.req('GET', '/admin/v1/me')).json()) as { id: string };
      const entry = (await r.db.admin.query("SELECT actor, target, at FROM audit_log WHERE action = 'site.disable'")).rows[0];
      assert.equal(entry.actor, me.id);
      assert.equal(entry.target, site.id);
      assert.ok(entry.at instanceof Date);
      assert.equal((await o.req('PATCH', `/admin/v1/sites/${site.id}`, { enabled: true })).status, 200);
      assert.equal((await collectorKeys(r.db)).length, 1);
    } finally {
      await listener.end();
    }
  }));

// verifies: REQ-ADMIN-A5AQ.S4 (a deleted site has a deletion time, is hidden, its keys leave the view)
test('deleting a site', { skip }, () =>
  withRig(async (r) => {
    const o = await owner(r);
    const site = await create(o);
    const kept = await create(o, { name: 'Kept' });
    assert.equal((await o.req('DELETE', `/admin/v1/sites/${site.id}`)).status, 204);
    assert.equal((await o.req('GET', `/admin/v1/sites/${site.id}`)).status, 404);
    assert.equal((await o.req('PATCH', `/admin/v1/sites/${site.id}`, { enabled: true })).status, 404);
    assert.equal((await o.req('DELETE', `/admin/v1/sites/${site.id}`)).status, 404);
    const list = (await (await o.req('GET', '/admin/v1/sites')).json()) as SiteBody[];
    assert.deepEqual(list.map((s) => s.id), [kept.id]);
    assert.deepEqual((await collectorKeys(r.db)).map((k) => k.site_id), [kept.id]);
    const { rows } = await r.db.admin.query('SELECT deleted_at FROM sites WHERE id = $1', [site.id]);
    assert.ok(rows[0].deleted_at instanceof Date);
  }));

// verifies: REQ-ADMIN-A5AQ.S5 (a time zone that is not an IANA name: 400)
test('an invalid time zone is rejected', { skip }, () =>
  withRig(async (r) => {
    const o = await owner(r);
    assert.equal((await o.req('POST', '/admin/v1/sites', { name: 'X', timezone: 'Mars/Olympus' })).status, 400);
    assert.equal((await o.req('POST', '/admin/v1/sites', { name: 'X', timezone: '+02:00' })).status, 400);
    assert.equal((await o.req('POST', '/admin/v1/sites', { name: '' })).status, 400);
    const site = await create(o);
    assert.equal((await o.req('PATCH', `/admin/v1/sites/${site.id}`, { timezone: 'Nowhere' })).status, 400);
    assert.equal((await r.db.admin.query('SELECT count(*)::int AS n FROM sites')).rows[0].n, 1);
  }));

// verifies: REQ-ADMIN-X930.S1 (a second key, then revoking the first: no gap)
// verifies: REQ-ADMIN-X930.S3 (a revoked key leaves the view and cannot come back)
test('replacing a site key', { skip }, () =>
  withRig(async (r) => {
    const o = await owner(r);
    const site = await create(o);
    const first = site.keys[0]!.key;
    const res = await o.req('POST', `/admin/v1/sites/${site.id}/keys`);
    assert.equal(res.status, 201);
    const second = ((await res.json()) as { key: string }).key;
    assert.deepEqual((await collectorKeys(r.db)).map((k) => k.key).sort(), [first, second].sort());
    assert.equal((await o.req('DELETE', `/admin/v1/sites/${site.id}/keys/${first}`)).status, 204);
    assert.deepEqual((await collectorKeys(r.db)).map((k) => k.key), [second]);
    assert.equal((await o.req('DELETE', `/admin/v1/sites/${site.id}/keys/${first}`)).status, 404);
    assert.equal((await o.req('PATCH', `/admin/v1/sites/${site.id}/keys/${first}`, { revokedAt: null })).status, 404);
    const keys = ((await (await o.req('GET', `/admin/v1/sites/${site.id}`)).json()) as SiteBody).keys;
    assert.ok(keys.find((k) => k.key === first)?.revokedAt);
    const actions = (await auditActions(r.db)).map((e) => e.action);
    assert.ok(actions.includes('site_key.create') && actions.includes('site_key.revoke'));
  }));

// verifies: REQ-ADMIN-X930.S2 (keys are random, URL-safe and unique across sites)
test('site keys are unique and URL-safe', { skip }, () =>
  withRig(async (r) => {
    const o = await owner(r);
    const keys = new Set<string>();
    for (let i = 0; i < 5; i++) {
      const site = await create(o, { name: `S${i}` });
      for (const k of site.keys) {
        assert.match(k.key, /^[A-Za-z0-9_-]{24}$/);
        keys.add(k.key);
      }
    }
    assert.equal(keys.size, 5);
  }));

// verifies: REQ-ADMIN-AQKQ.S1 (a viewer cannot create, change or delete a site or a key)
test('a viewer reads and changes nothing in the admin part', { skip }, () =>
  withRig(async (r) => {
    const site = await create(await owner(r));
    const viewer = await addUser(r, 'viewer');
    assert.equal((await viewer.req('GET', '/admin/v1/me')).status, 200);
    for (const [method, path, body] of [
      ['GET', '/admin/v1/sites', undefined],
      ['GET', `/admin/v1/sites/${site.id}`, undefined],
      ['POST', '/admin/v1/sites', { name: 'X' }],
      ['PATCH', `/admin/v1/sites/${site.id}`, { enabled: false }],
      ['DELETE', `/admin/v1/sites/${site.id}`, undefined],
      ['POST', `/admin/v1/sites/${site.id}/keys`, undefined],
      ['DELETE', `/admin/v1/sites/${site.id}/keys/${site.keys[0]!.key}`, undefined],
    ] as const) {
      assert.equal((await viewer.req(method, path, body)).status, 403, `${method} ${path}`);
    }
    assert.equal((await collectorKeys(r.db)).length, 1);
    assert.equal((await r.db.admin.query('SELECT count(*)::int AS n FROM sites WHERE enabled')).rows[0].n, 1);
    const admin = await addUser(r, 'admin');
    assert.equal((await admin.req('POST', '/admin/v1/sites', { name: 'By admin' })).status, 201);
  }));
