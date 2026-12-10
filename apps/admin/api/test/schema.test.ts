// The views, roles and notifications that are the contract with the Rust services.
import test from 'node:test';
import assert from 'node:assert/strict';
import type pg from 'pg';
import { migrate } from '../src/migrate.ts';
import { connect, createDb, skip, type TestDb } from './db.ts';

/** The collector's own check (services/collector/src/postgres.rs, PRIVILEGES). */
const COLLECTOR_PRIVILEGES = `SELECT
    COALESCE((SELECT bool_or(has_table_privilege(c.oid, 'INSERT,UPDATE,DELETE,TRUNCATE'))
        FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE c.relkind IN ('r','p','v','m','f')
        AND n.nspname NOT IN ('pg_catalog','information_schema') AND n.nspname !~ '^pg_'), false) AS can_write,
    COALESCE((SELECT bool_or(has_schema_privilege(n.oid, 'CREATE')) FROM pg_namespace n
        WHERE n.nspname NOT IN ('pg_catalog','information_schema') AND n.nspname !~ '^pg_'), false)
        OR has_database_privilege(current_database(), 'CREATE') AS can_create,
    COALESCE((SELECT rolsuper FROM pg_roles WHERE rolname = current_user), false) AS superuser`;

async function migrated(): Promise<TestDb> {
  const db = await createDb();
  const m = await connect(db.migrateUrl);
  await migrate(m);
  await m.end();
  return db;
}

async function withDb(f: (db: TestDb) => Promise<void>): Promise<void> {
  const db = await migrated();
  try {
    await f(db);
  } finally {
    await db.drop();
  }
}

async function site(c: pg.Client, id: string, key: string, extra = ''): Promise<void> {
  await c.query(`INSERT INTO sites (id, name) VALUES ($1, $1)`, [id]);
  await c.query(`INSERT INTO site_keys (key, site_id) VALUES ($1, $2)`, [key, id]);
  if (extra) await c.query(extra, [id]);
}

// verifies: REQ-ADMIN-7GC4.S1
test('collector_site_keys holds only usable keys of enabled, not deleted sites', { skip }, () =>
  withDb(async ({ admin }) => {
    await site(admin, 'live', 'key_live_1');
    await admin.query(`INSERT INTO site_keys (key, site_id) VALUES ('key_live_2', 'live')`);
    await admin.query(`UPDATE site_keys SET revoked_at = now() WHERE key = 'key_live_2'`);
    await site(admin, 'off', 'key_off_1', 'UPDATE sites SET enabled = false WHERE id = $1');
    await site(admin, 'gone', 'key_gone_1', 'UPDATE sites SET deleted_at = now() WHERE id = $1');
    const { rows } = await admin.query('SELECT key, site_id FROM collector_site_keys');
    assert.deepEqual(rows, [{ key: 'key_live_1', site_id: 'live' }]);
  }));

// verifies: REQ-ADMIN-7GC4.S2
test('collector_salts holds today and tomorrow only', { skip }, () =>
  withDb(async ({ admin }) => {
    await admin.query(`INSERT INTO session_salts (day, salt)
      SELECT d, gen_random_bytes_32 FROM (
        SELECT ((now() AT TIME ZONE 'UTC')::date + o) AS d, decode(repeat('ab', 32), 'hex') AS gen_random_bytes_32
        FROM generate_series(-1, 2) o) s`);
    const { rows } = await admin.query(`SELECT day - (now() AT TIME ZONE 'UTC')::date AS offset FROM collector_salts ORDER BY day`);
    assert.deepEqual(rows.map((r) => r.offset), [0, 1]);
  }));

// verifies: REQ-ADMIN-7GC4.S3
test('service_api_keys shows revoked keys and no full key', { skip }, () =>
  withDb(async ({ admin }) => {
    await admin.query(`INSERT INTO api_keys (prefix, hash, name, scopes, revoked_at)
      VALUES ('kz_live_AbC1', repeat('0', 64), 'k', '{read:stats}', now())`);
    const { rows, fields } = await admin.query('SELECT * FROM service_api_keys');
    assert.deepEqual(fields.map((f) => f.name), ['prefix', 'hash', 'scopes', 'site_ids', 'expires_at', 'revoked_at']);
    assert.equal(rows.length, 1);
    assert.ok(rows[0].revoked_at instanceof Date);
  }));

// verifies: REQ-API-M0SM.S2 (the view lists every site that is not deleted)
test('service_sites lists every site that is not deleted, for the service reader', { skip }, () =>
  withDb(async (db) => {
    await site(db.admin, 'live', 'key_live_1');
    await site(db.admin, 'off', 'key_off_1', 'UPDATE sites SET enabled = false WHERE id = $1');
    await site(db.admin, 'gone', 'key_gone_1', 'UPDATE sites SET deleted_at = now() WHERE id = $1');
    const reader = await db.login('kurzhaar_service_reader');
    const { rows, fields } = await reader.query('SELECT * FROM service_sites ORDER BY id');
    assert.deepEqual(fields.map((f) => f.name), ['id', 'name', 'timezone']);
    assert.deepEqual(rows.map((r) => r.id), ['live', 'off']);
    const collector = await db.login('kurzhaar_collector');
    await assert.rejects(collector.query('SELECT * FROM service_sites'), /permission denied/);
  }));

// verifies: REQ-ADMIN-7GC4.S4
test('the reader roles read their views and nothing else', { skip }, () =>
  withDb(async (db) => {
    await site(db.admin, 's', 'key_s_1');
    const collector = await db.login('kurzhaar_collector');
    assert.equal((await collector.query('SELECT * FROM collector_site_keys')).rows.length, 1);
    await collector.query('SELECT * FROM collector_salts');
    await assert.rejects(collector.query('SELECT * FROM sites'), /permission denied/);
    await assert.rejects(collector.query('SELECT * FROM service_api_keys'), /permission denied/);
    await assert.rejects(collector.query(`INSERT INTO sites (id, name) VALUES ('x', 'x')`), /permission denied/);
    assert.deepEqual((await collector.query(COLLECTOR_PRIVILEGES)).rows[0], { can_write: false, can_create: false, superuser: false });

    const reader = await db.login('kurzhaar_service_reader');
    await reader.query('SELECT * FROM service_api_keys');
    await assert.rejects(reader.query('SELECT * FROM api_keys'), /permission denied/);
    await assert.rejects(reader.query('SELECT * FROM collector_salts'), /permission denied/);
    assert.deepEqual((await reader.query(COLLECTOR_PRIVILEGES)).rows[0], { can_write: false, can_create: false, superuser: false });
  }));

/** Collects notifications on `channel` until the returned function is called. */
async function listen(url: string, channel: string): Promise<{ client: pg.Client; received: () => Promise<number> }> {
  const client = await connect(url);
  let count = 0;
  client.on('notification', (n) => {
    if (n.channel === channel) count++;
  });
  await client.query(`LISTEN ${channel}`);
  return {
    client,
    async received() {
      // A round trip delivers anything sent before it.
      await client.query('SELECT 1');
      await new Promise((r) => setTimeout(r, 100));
      return count;
    },
  };
}

// verifies: REQ-ADMIN-M6W0.S1, REQ-ADMIN-M6W0.S2, REQ-ADMIN-M6W0.S3
test('changes to sites, site keys and API keys notify on commit only', { skip }, () =>
  withDb(async (db) => {
    const url = db.migrateUrl;
    const sites = await listen(url, 'kurzhaar_sites');
    const keys = await listen(url, 'kurzhaar_api_keys');
    try {
      await site(db.admin, 's', 'key_s_1');
      const afterCreate = await sites.received();
      assert.ok(afterCreate >= 1);

      await db.admin.query('BEGIN');
      await db.admin.query(`UPDATE sites SET enabled = false WHERE id = 's'`);
      await db.admin.query('ROLLBACK');
      assert.equal(await sites.received(), afterCreate);

      await db.admin.query(`UPDATE sites SET enabled = false WHERE id = 's'`);
      assert.equal(await sites.received(), afterCreate + 1);

      assert.equal(await keys.received(), 0);
      await db.admin.query(`INSERT INTO api_keys (prefix, hash, name, scopes) VALUES ('kz_live_AbC1', repeat('0', 64), 'k', '{read:stats}')`);
      await db.admin.query(`UPDATE api_keys SET revoked_at = now()`);
      assert.equal(await keys.received(), 2);
    } finally {
      await sites.client.end();
      await keys.client.end();
    }
  }));

// verifies: REQ-ADMIN-8YFB.S4
test('the service role can only append to the audit log', { skip }, () =>
  withDb(async (db) => {
    const app = await db.login('kurzhaar_admin_app');
    await app.query(`INSERT INTO audit_log (actor, action, target) VALUES ('system', 'test', 'x')`);
    assert.equal((await app.query('SELECT * FROM audit_log')).rows.length, 1);
    await assert.rejects(app.query(`UPDATE audit_log SET actor = 'someone'`), /permission denied/);
    await assert.rejects(app.query('DELETE FROM audit_log'), /permission denied/);
    await assert.rejects(app.query('TRUNCATE audit_log'), /permission denied/);
  }));

// verifies: REQ-ADMIN-2F2V.S4
test('session_salts is unlogged and the service can vacuum it', { skip }, () =>
  withDb(async (db) => {
    const { rows } = await db.admin.query(`SELECT relpersistence FROM pg_class WHERE oid = 'session_salts'::regclass`);
    assert.equal(rows[0].relpersistence, 'u');
    const app = await db.login('kurzhaar_admin_app');
    await app.query(`INSERT INTO session_salts VALUES ('2000-01-01', decode(repeat('ab', 32), 'hex'))`);
    await app.query(`DELETE FROM session_salts`);
    await app.query('VACUUM session_salts');
    await assert.rejects(app.query(`INSERT INTO session_salts VALUES ('2000-01-02', '\\x00')`), /check constraint/);
  }));
