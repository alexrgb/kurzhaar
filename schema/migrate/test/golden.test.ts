// verifies: REQ-METRICS-9N0K Golden dataset (identical numbers in the api and dashboard databases)
// verifies: REQ-METRICS-63R7 Redelivery (the same batch twice counts once)
// Needs a ClickHouse server: set CLICKHOUSE_URL (e.g. http://127.0.0.1:8123). Skipped otherwise.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { ClickHouse, fromEnv } from '../src/clickhouse.ts';
import { migrate } from '../src/migrate.ts';
import { SCHEMA_DIR, loadTargets, renderQuery } from '../src/render.ts';

const skip = process.env.CLICKHOUSE_URL ? false : 'CLICKHOUSE_URL is not set';
const targets = loadTargets();
const dir = join(SCHEMA_DIR, '..', 'contracts', 'golden', 'basic');
const events = readFileSync(join(dir, 'events.ndjson'), 'utf8').trim().split('\n').map((l) => JSON.parse(l) as object);
const expected = JSON.parse(readFileSync(join(dir, 'expected.json'), 'utf8')) as {
  rawEventCount: number;
  cases: { name: string; query: string; params: Record<string, string | number>; rows: Record<string, unknown>[] }[];
};

const DB = { raw: 'golden_raw', api: 'golden_api', dashboard: 'golden_dashboard' } as const;
const ch = new ClickHouse(fromEnv());

async function fresh(): Promise<void> {
  for (const db of Object.values(DB)) await ch.exec(`DROP DATABASE IF EXISTS ${db} SYNC`);
  for (const t of ['raw', 'api', 'dashboard'] as const) await migrate(ch, targets, t, DB[t]);
}

async function count(db: string): Promise<number> {
  const [r] = await ch.query<{ n: number }>(`SELECT count() AS n FROM ${db}.events`);
  return r!.n;
}

test('migrate is idempotent and refuses a changed migration', { skip }, async () => {
  await fresh();
  const again = await migrate(ch, targets, 'api', DB.api);
  assert.deepEqual(again.applied, []);
  assert.equal(again.skipped.length, targets.api.templates.length);
  await ch.exec(`ALTER TABLE ${DB.api}.schema_migrations UPDATE checksum = 'x' WHERE name = 'events' SETTINGS mutations_sync = 2`);
  await assert.rejects(migrate(ch, targets, 'api', DB.api), /changed after it was applied/);
});

test('golden dataset gives the expected numbers in both api and dashboard databases', { skip }, async () => {
  await fresh();
  for (const t of ['raw', 'api', 'dashboard'] as const) await ch.insert(`${DB[t]}.events`, events, 'golden-load');
  assert.equal(await count(DB.raw), expected.rawEventCount);
  // The golden events are older than 30 days, so the api and dashboard TTL drops their raw copies
  // at once while the rollups keep the numbers. Only the rollups are compared there.
  for (const t of ['api', 'dashboard'] as const) {
    for (const c of expected.cases) {
      const sql = renderQuery(targets, t, c.query, DB[t]);
      const rows = await ch.query(sql, c.params);
      assert.deepEqual(rows, c.rows, `${t}: ${c.name}`);
    }
  }
});

test('the same batch inserted twice with one token is counted once; a new token counts again', { skip }, async () => {
  await fresh();
  const totals = async () => {
    const sql = renderQuery(targets, 'api', 'totals', DB.api);
    return ch.query<{ views: number }>(sql, { site: 'acme', from: '2026-03-01 00:00:00', to: '2026-03-03 00:00:00' });
  };
  await ch.insert(`${DB.api}.events`, events, 'batch-1');
  await ch.insert(`${DB.api}.events`, events, 'batch-1');
  assert.equal((await totals())[0]!.views, 10);
  await ch.insert(`${DB.api}.events`, events, 'batch-2');
  assert.equal((await totals())[0]!.views, 20);
});

// verifies: REQ-INGEST-C5GW.S4 (a redelivery is still dropped after many other inserts, up to the window)
test('a redelivery is dropped after more inserts than the old window of 1000', { skip }, async () => {
  await fresh();
  const row = (n: number) => ({ site_id: 'win', ts: '2026-03-01 00:00:00.000', type: 0, session_hash: `s${n}` });
  await ch.insert(`${DB.raw}.events`, [row(0)], 'envelope-0');
  const others = Array.from({ length: 1500 }, (_, i) => i + 1);
  for (let i = 0; i < others.length; i += 50) {
    await Promise.all(others.slice(i, i + 50).map((n) => ch.insert(`${DB.raw}.events`, [row(n)], `envelope-${n}`)));
  }
  await ch.insert(`${DB.raw}.events`, [row(0)], 'envelope-0');
  const [r] = await ch.query<{ n: number }>(`SELECT count() AS n FROM ${DB.raw}.events WHERE session_hash = 's0'`);
  assert.equal(r!.n, 1);
  const [w] = await ch.query<{ ddl: string }>(`SELECT create_table_query AS ddl FROM system.tables WHERE database = '${DB.raw}' AND name = 'events'`);
  assert.match(w!.ddl, /non_replicated_deduplication_window = 100000/);
});

// verifies: REQ-COLLECT-H4Q0 Campaign fields (stored in separate columns; dimensions, engagement and performance too)
test('the new columns store dimensions and keep absent values NULL', { skip }, async () => {
  await fresh();
  await ch.insert(`${DB.raw}.events`, [
    {
      site_id: 'cols', ts: '2026-03-01 00:00:00.000', type: 0, session_hash: 'a', visit_id: 12345678901234567890,
      browser: 'Firefox', browser_major: 130, os: 'Linux', os_major: 6, device: 'desktop', bot: true,
      tags: ['x', 'y'], utm_source: 'news', gclid: 'abc', engaged_ms: 4200, scroll_pct: 80, lcp_ms: 1800, cls: 0.05,
    },
    { site_id: 'cols', ts: '2026-03-01 00:00:01.000', type: 1, session_hash: 'a' },
  ]);
  const rows = await ch.query<Record<string, unknown>>(
    `SELECT visit_id, browser, browser_major, device, bot, tags, utm_source, gclid, engaged_ms, lcp_ms, inp_ms, cls
     FROM ${DB.raw}.events WHERE site_id = 'cols' ORDER BY ts`,
  );
  assert.equal(rows[0]!.browser, 'Firefox');
  assert.equal(rows[0]!.device, 'desktop');
  assert.equal(rows[0]!.bot, true);
  assert.deepEqual(rows[0]!.tags, ['x', 'y']);
  assert.equal(rows[0]!.gclid, 'abc');
  assert.equal(rows[0]!.engaged_ms, 4200);
  assert.equal(rows[0]!.inp_ms, null);
  assert.equal(rows[1]!.engaged_ms, null);
  assert.equal(rows[1]!.visit_id, 0);
  assert.equal(rows[1]!.bot, false);
  assert.deepEqual(rows[1]!.tags, []);
});

test('a database that applied only `events` gets the new columns from the next migrate', { skip }, async () => {
  await fresh();
  const db = 'golden_upgrade';
  await ch.exec(`DROP DATABASE IF EXISTS ${db} SYNC`);
  const only = { ...targets, raw: { ...targets.raw, templates: ['events'] } };
  await migrate(ch, only, 'raw', db);
  const upgraded = await migrate(ch, targets, 'raw', db);
  assert.deepEqual(upgraded.applied, ['events_dimensions']);
  const [c] = await ch.query<{ n: number }>(`SELECT count() AS n FROM system.columns WHERE database = '${db}' AND table = 'events' AND name = 'visit_id'`);
  assert.equal(c!.n, 1);
  await ch.exec(`DROP DATABASE IF EXISTS ${db} SYNC`);
});

// verifies: REQ-INGEST-C5GW.S4 (the rollups drop a redelivery too, after more inserts than the old window)
test('a redelivery after 1500 other inserts is not counted again by the rollups', { skip }, async () => {
  await fresh();
  const ts = new Date().toISOString().replace('T', ' ').replace('Z', '');
  const row = (n: number) => ({ site_id: 'win', ts, type: 0, session_hash: `s${n}` });
  const views = async () => {
    const [r] = await ch.query<{ v: number }>(`SELECT sum(views) AS v FROM ${DB.api}.traffic_hourly WHERE site_id = 'win'`);
    return r!.v;
  };
  await ch.insert(`${DB.api}.events`, [row(0)], 'envelope-0');
  const others = Array.from({ length: 1500 }, (_, i) => i + 1);
  for (let i = 0; i < others.length; i += 50) {
    await Promise.all(others.slice(i, i + 50).map((n) => ch.insert(`${DB.api}.events`, [row(n)], `envelope-${n}`)));
  }
  assert.equal(await views(), 1501);
  await ch.insert(`${DB.api}.events`, [row(0)], 'envelope-0');
  assert.equal(await views(), 1501);
});
