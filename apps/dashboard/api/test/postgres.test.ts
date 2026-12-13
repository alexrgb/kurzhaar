// The login of the dashboard backend against a real Postgres with the admin migrations
// (KURZHAAR_TEST_POSTGRES_URL, a superuser URL): it reads the site list and nothing else.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import pg from 'pg';
import { PgSites, SitesUnavailable } from '../src/sites.ts';
import { ROOT } from './support.ts';

const SERVER = process.env.KURZHAAR_TEST_POSTGRES_URL;
const skip = SERVER ? false : 'KURZHAAR_TEST_POSTGRES_URL is not set';

function urlFor(user: string, password: string, database: string): string {
  const u = new URL(SERVER!);
  u.username = user;
  u.password = password;
  u.pathname = `/${database}`;
  return u.toString();
}

// verifies: REQ-DASHBOARD-XPJ4.S1 (the login reads the site list and nothing else)
test('the dashboard role can read the site list and nothing else', { skip }, async () => {
  const n = `${process.pid}_${Date.now() % 1_000_000}`;
  const name = `kz_dash_pg_${n}`;
  const owner = `kz_dash_owner_${n}`;
  const login = `kz_dash_login_${n}`;
  const server = new pg.Client({ connectionString: SERVER });
  await server.connect();
  await server.query(`CREATE ROLE ${owner} LOGIN CREATEROLE PASSWORD 'pw'`);
  await server.query(`CREATE DATABASE ${name} OWNER ${owner}`);
  const dir = join(ROOT, 'apps', 'admin', 'api', 'migrations');
  const migrator = new pg.Client({ connectionString: urlFor(owner, 'pw', name) });
  await migrator.connect();
  for (const file of readdirSync(dir).filter((f) => f.endsWith('.sql')).sort()) await migrator.query(readFileSync(join(dir, file), 'utf8'));
  await migrator.query("INSERT INTO sites (id, name) VALUES ('b-site', 'Beta'), ('a-site', 'Alpha'), ('gone', 'Deleted')");
  await migrator.query("UPDATE sites SET deleted_at = now() WHERE id = 'gone'");
  await server.query(`CREATE ROLE ${login} LOGIN PASSWORD 'pw-secret' IN ROLE kurzhaar_dashboard`);
  const pool = new pg.Pool({ connectionString: urlFor(login, 'pw-secret', name), max: 2 });
  try {
    const sites = new PgSites(pool);
    assert.deepEqual(await sites.list(), [
      { id: 'a-site', name: 'Alpha', timezone: 'UTC' },
      { id: 'b-site', name: 'Beta', timezone: 'UTC' },
    ]);
    assert.equal((await sites.find('b-site'))?.name, 'Beta');
    assert.equal(await sites.find('gone'), undefined);
    assert.equal(await sites.find("a-site' OR 1=1 --"), undefined);
    for (const table of ['sites', 'site_keys', 'users', 'api_keys', 'refresh_sessions', 'audit_log', 'session_salts', 'collector_site_keys', 'service_api_keys']) {
      await assert.rejects(pool.query(`SELECT 1 FROM ${table} LIMIT 1`), /permission denied/, table);
    }
    await assert.rejects(pool.query("INSERT INTO sites (id, name) VALUES ('x', 'X')"), /permission denied/);
    await assert.rejects(pool.query('CREATE TABLE t (x int)'), /permission denied/);
    const who = (await pool.query("SELECT rolsuper OR rolcreaterole OR rolcreatedb AS powerful FROM pg_roles WHERE rolname = current_user")).rows[0];
    assert.equal(who.powerful, false);
  } finally {
    await pool.end();
    await migrator.end();
    await server.query(`DROP DATABASE ${name} WITH (FORCE)`);
    await server.query(`DROP ROLE ${login}`);
    await server.query(`DROP ROLE ${owner}`);
    await server.end();
  }
});

// verifies: REQ-DASHBOARD-XPJ4.S2 (an unreachable database is "unavailable", and the connection string is not logged)
test('an unreachable Postgres is reported without its address or password', async () => {
  const output: string[] = [];
  const write = process.stderr.write.bind(process.stderr);
  process.stderr.write = ((c: unknown, ...r: unknown[]) => (output.push(String(c)), write(c as string, ...(r as [])))) as typeof process.stderr.write;
  const pool = new pg.Pool({ connectionString: 'postgres://dash:topsecret-pw@127.0.0.1:1/kz', max: 1, connectionTimeoutMillis: 1000 });
  pool.on('error', () => undefined);
  try {
    await assert.rejects(new PgSites(pool).list(), SitesUnavailable);
    assert.ok(!output.join('').includes('topsecret-pw'));
  } finally {
    process.stderr.write = write;
    await pool.end();
  }
});
