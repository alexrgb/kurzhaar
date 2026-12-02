// verifies: REQ-METRICS-C3TZ Bounce and visit duration (golden dataset visits)
// verifies: REQ-METRICS-C3TZ.S2 (engaged time of the last page is added to the duration)
// verifies: REQ-METRICS-C3TZ.S3 (a custom event is not a bounce)
// verifies: REQ-METRICS-C3TZ.S4 (a visit that crosses midnight is counted once, on the day it starts)
// verifies: REQ-METRICS-R6AA Entry and exit pages
// verifies: REQ-METRICS-R6AA.S2 (events inserted in several batches and out of order)
// verifies: REQ-METRICS-63R7 Redelivery (visit rollup counts a redelivered batch once)
// Needs a ClickHouse server: set CLICKHOUSE_URL. Skipped otherwise.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { ClickHouse, fromEnv } from '../src/clickhouse.ts';
import { migrate } from '../src/migrate.ts';
import { SCHEMA_DIR, loadTargets, renderQuery } from '../src/render.ts';

const skip = process.env.CLICKHOUSE_URL ? false : 'CLICKHOUSE_URL is not set';
const targets = loadTargets();
const dir = join(SCHEMA_DIR, '..', 'contracts', 'golden', 'visits');
const events = readFileSync(join(dir, 'events.ndjson'), 'utf8').trim().split('\n').map((l) => JSON.parse(l) as object);
const expected = JSON.parse(readFileSync(join(dir, 'expected.json'), 'utf8')) as {
  rawEventCount: number;
  cases: { name: string; query: string; params: Record<string, string | number>; rows: Record<string, unknown>[] }[];
};

const DB = { api: 'golden_visits_api', dashboard: 'golden_visits_dashboard' } as const;
const ch = new ClickHouse(fromEnv());

async function fresh(): Promise<void> {
  for (const db of Object.values(DB)) await ch.exec(`DROP DATABASE IF EXISTS ${db} SYNC`);
  for (const t of ['api', 'dashboard'] as const) await migrate(ch, targets, t, DB[t]);
}

async function check(t: 'api' | 'dashboard'): Promise<void> {
  for (const c of expected.cases) {
    const rows = await ch.query(renderQuery(targets, t, c.query, DB[t]), c.params);
    assert.deepEqual(rows, c.rows, `${t}: ${c.name}`);
  }
}

test('the visits dataset gives the expected numbers in api and dashboard', { skip }, async () => {
  await fresh();
  for (const t of ['api', 'dashboard'] as const) await ch.insert(`${DB[t]}.events`, events, 'visits-load');
  assert.equal(events.length, expected.rawEventCount);
  for (const t of ['api', 'dashboard'] as const) await check(t);
});

test('the same events in many small batches, in reverse order, give the same numbers', { skip }, async () => {
  await fresh();
  const reversed = [...events].reverse();
  for (const t of ['api', 'dashboard'] as const) {
    for (let i = 0; i < reversed.length; i += 2) await ch.insert(`${DB[t]}.events`, reversed.slice(i, i + 2), `batch-${i}`);
    await ch.exec(`OPTIMIZE TABLE ${DB[t]}.visits FINAL`);
    await check(t);
  }
});

test('a redelivered batch does not change the visit numbers', { skip }, async () => {
  await fresh();
  await ch.insert(`${DB.api}.events`, events, 'once');
  await ch.insert(`${DB.api}.events`, events, 'once');
  await check('api');
});
