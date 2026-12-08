import test from 'node:test';
import assert from 'node:assert/strict';
import pg from 'pg';
import { Metrics } from '../src/metrics.ts';
import { migrate } from '../src/migrate.ts';
import { SaltJobs, utcDay, type Logger } from '../src/salts.ts';
import { connect, createDb, skip, type TestDb } from './db.ts';

const DAY = 86_400_000;
const MIDNIGHT = Date.UTC(2027, 0, 15);

class Lines implements Logger {
  lines: string[] = [];
  log(m: string) {
    this.lines.push(m);
  }
  error(m: string) {
    this.lines.push(`ERROR ${m}`);
  }
}

interface Rig {
  db: TestDb;
  pool: pg.Pool;
  metrics: Metrics;
  log: Lines;
  now: { ms: number };
  jobs: SaltJobs;
}

/** The jobs as the service runs them: a login in kurzhaar_admin_app, with a controlled clock. */
async function withRig(f: (r: Rig) => Promise<void>, start = MIDNIGHT + 12 * 3_600_000): Promise<void> {
  const db = await createDb();
  const m = await connect(db.migrateUrl);
  await migrate(m);
  await m.end();
  const pool = new pg.Pool({ connectionString: await db.loginUrl('kurzhaar_admin_app') });
  const metrics = new Metrics();
  const log = new Lines();
  const now = { ms: start };
  const jobs = new SaltJobs(pool, metrics, log, () => now.ms);
  try {
    await f({ db, pool, metrics, log, now, jobs });
  } finally {
    await pool.end();
    await db.drop();
  }
}

async function salts(db: TestDb): Promise<Map<string, Buffer>> {
  const { rows } = await db.admin.query<{ day: string; salt: Buffer }>('SELECT day::text, salt FROM session_salts ORDER BY day');
  return new Map(rows.map((r) => [r.day, r.salt]));
}

test('utcDay cuts at UTC midnight', () => {
  assert.equal(utcDay(MIDNIGHT - 1), '2027-01-14');
  assert.equal(utcDay(MIDNIGHT), '2027-01-15');
});

// verifies: REQ-ADMIN-2F2V.S1 (an empty table gets random 32-byte salts for today and tomorrow)
test('an empty table gets today and tomorrow', { skip }, () =>
  withRig(async ({ db, jobs, metrics }) => {
    assert.equal(await jobs.run(), 'ok');
    const s = await salts(db);
    assert.deepEqual([...s.keys()], ['2027-01-15', '2027-01-16']);
    const [a, b] = [...s.values()];
    assert.equal(a!.length, 32);
    assert.equal(b!.length, 32);
    assert.notDeepEqual(a, b);
    assert.notDeepEqual(a, Buffer.alloc(32));
    assert.equal(metrics.saltsCreated, 2);
    assert.match(metrics.render(), /kurzhaar_admin_salt_job_runs_total\{result="ok"\} 1/);
  }));

// verifies: REQ-ADMIN-2F2V.S2 (an existing salt is left unchanged)
test('an existing salt is kept', { skip }, () =>
  withRig(async ({ db, jobs, now }) => {
    await jobs.run();
    const before = await salts(db);
    now.ms += DAY;
    await jobs.run();
    const after = await salts(db);
    assert.deepEqual(after.get('2027-01-16'), before.get('2027-01-16'));
    assert.ok(after.has('2027-01-17'));
  }));

// verifies: REQ-ADMIN-2F2V.S3 (two runners at once: one salt per day, both succeed)
test('two replicas at once make one salt per day', { skip }, () =>
  withRig(async ({ db, jobs, pool, metrics, log, now }) => {
    const other = new SaltJobs(pool, metrics, log, () => now.ms);
    const results = await Promise.all([jobs.run(), other.run(), jobs.run(), other.run()]);
    for (const r of results) assert.notEqual(r, 'error');
    assert.equal((await salts(db)).size, 2);
    // Whoever was skipped finds the salts there on its next run.
    assert.equal(await other.run(), 'ok');
    assert.equal((await salts(db)).size, 2);
  }));

// verifies: REQ-PRIVACY-E4TN.S6 (more than ten minutes past its day: overwritten, deleted, vacuumed)
// verifies: REQ-PRIVACY-E4TN.S1 (no salt remains after ten minutes past its day)
test('a salt goes ten minutes after its day', { skip }, () =>
  withRig(
    async ({ db, jobs, now, metrics }) => {
      await jobs.run(); // 15th and 16th
      now.ms = MIDNIGHT + DAY + 9 * 60_000; // 16th, 00:09
      await jobs.run();
      assert.deepEqual([...(await salts(db)).keys()], ['2027-01-15', '2027-01-16', '2027-01-17']);
      now.ms = MIDNIGHT + DAY + 10 * 60_000 + 1; // 16th, just after 00:10
      await jobs.run();
      assert.deepEqual([...(await salts(db)).keys()], ['2027-01-16', '2027-01-17']);
      assert.equal(metrics.saltsDeleted, 1);
    },
    MIDNIGHT + 12 * 3_600_000,
  ));

// verifies: REQ-ADMIN-2F2V.S5 (a failed run is logged and counted, the next one works)
test('a run while Postgres is unreachable is counted and the next one works', { skip }, () =>
  withRig(async ({ db, jobs, metrics, log }) => {
    const down = new pg.Pool({ connectionString: 'postgres://nobody:secret-pw@127.0.0.1:1/none', connectionTimeoutMillis: 500 });
    const failing = new SaltJobs(down, metrics, log);
    assert.equal(await failing.run(), 'error');
    await down.end();
    assert.equal(metrics.saltRuns.error, 1);
    assert.ok(log.lines.some((l) => l.startsWith('ERROR salt jobs failed')));
    assert.ok(!log.lines.join('\n').includes('secret-pw'));
    assert.match(metrics.render(), /result="error"\} 1/);
    assert.equal(await jobs.run(), 'ok');
    assert.equal((await salts(db)).size, 2);
  }));
