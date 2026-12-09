import test from 'node:test';
import assert from 'node:assert/strict';
import { inspect } from 'node:util';
import { start } from '../src/app.ts';
import { ConfigError, loadConfig, maskUrl } from '../src/config.ts';
import { migrate } from '../src/migrate.ts';
import { connect, createDb, skip } from './db.ts';

const KEY = 'b2'.repeat(32);

// verifies: REQ-ADMIN-KB5M.S2 (the configuration prints with its secrets masked)
test('the configuration hides the database URL', () => {
  const c = loadConfig({ KURZHAAR_ADMIN_DATABASE_URL: 'postgres://u:hunter2@h/db', KURZHAAR_ADMIN_SESSION_KEY: KEY });
  for (const s of [String(c.databaseUrl), JSON.stringify(c), inspect(c)]) {
    assert.ok(!s.includes('hunter2'), s);
    assert.ok(!s.toLowerCase().includes(KEY), s);
  }
  assert.equal(maskUrl('postgres://u:hunter2@h/db'), 'postgres://u:***@h/db');
});

test('a missing or malformed variable is named, not printed', () => {
  assert.throws(() => loadConfig({}), (e) => e instanceof ConfigError && /KURZHAAR_ADMIN_DATABASE_URL is not set/.test(e.message));
  assert.throws(
    () => loadConfig({ KURZHAAR_ADMIN_DATABASE_URL: 'x', KURZHAAR_ADMIN_SESSION_KEY: KEY, KURZHAAR_ADMIN_LISTEN: 'nonsense' }),
    /KURZHAAR_ADMIN_LISTEN must be host:port/,
  );
  assert.deepEqual(
    loadConfig({ KURZHAAR_ADMIN_DATABASE_URL: 'x', KURZHAAR_ADMIN_SESSION_KEY: KEY, KURZHAAR_ADMIN_LISTEN: '[::1]:81' }).listen,
    { host: '::1', port: 81 },
  );
});

// verifies: REQ-ADMIN-KB5M.S1 (a missing or invalid session key stops the start and is named, not printed)
test('the session key is required and checked', () => {
  assert.throws(() => loadConfig({ KURZHAAR_ADMIN_DATABASE_URL: 'x' }), /KURZHAAR_ADMIN_SESSION_KEY is not set/);
  assert.throws(
    () => loadConfig({ KURZHAAR_ADMIN_DATABASE_URL: 'x', KURZHAAR_ADMIN_SESSION_KEY: 'not-a-key-zz' }),
    (e) => e instanceof ConfigError && /KURZHAAR_ADMIN_SESSION_KEY must be 64 hex/.test(e.message) && !e.message.includes('not-a-key-zz'),
  );
});

test('the service answers health checks, serves metrics and creates the salts at start', { skip }, async () => {
  const db = await createDb();
  const m = await connect(db.migrateUrl);
  await migrate(m);
  await m.end();
  const config = {
    ...loadConfig({ KURZHAAR_ADMIN_DATABASE_URL: await db.loginUrl('kurzhaar_admin_app'), KURZHAAR_ADMIN_SESSION_KEY: KEY }),
    listen: { host: '127.0.0.1', port: 0 },
    metricsListen: { host: '127.0.0.1', port: 0 },
  };
  const running = await start(config);
  try {
    const base = await running.app.getUrl();
    const metricsPort = (running.metricsServer.address() as { port: number }).port;
    assert.equal((await fetch(`${base}/healthz`)).status, 200);
    assert.equal((await fetch(`${base}/readyz`)).status, 200);
    // The salts are visible before the run that made them has finished and been counted.
    let n = 0;
    for (let i = 0; i < 50 && (n < 2 || running.metrics.saltRuns.ok < 1); i++) {
      n = (await db.admin.query('SELECT count(*)::int AS n FROM collector_salts')).rows[0].n;
      await new Promise((r) => setTimeout(r, 100));
    }
    assert.equal(n, 2);
    const text = await (await fetch(`http://127.0.0.1:${metricsPort}/metrics`)).text();
    assert.match(text, /kurzhaar_admin_salt_job_runs_total\{result="ok"\} 1/);
    assert.equal((await fetch(`http://127.0.0.1:${metricsPort}/other`)).status, 404);
  } finally {
    await running.close();
    await db.drop();
  }
});
