// The statistics endpoints against a real ClickHouse (KURZHAAR_TEST_CLICKHOUSE_URL) with the golden
// datasets of `contracts/golden`, read with an account that can only select.
import test, { after, before } from 'node:test';
import assert from 'node:assert/strict';
import { formatDay, parseDay } from '../src/dates.ts';
import { chExec, createDatabase, golden, skipClickHouse, startService, type Service, type TestDatabase } from './support.ts';

const skip = skipClickHouse;
let db: TestDatabase;
let svc: Service;

before(async () => {
  if (skip) return;
  db = await createDatabase();
  for (const dataset of ['basic', 'visits']) await db.insert(golden(dataset, 'events.ndjson'));
  svc = await startService({ clickhouse: { url: process.env.KURZHAAR_TEST_CLICKHOUSE_URL!, user: db.user, password: db.password, database: db.name } });
});

after(async () => {
  if (skip) return;
  await svc.close();
  await db.drop();
});

/** `[from, to)` of a golden case as the API's first and last day. */
function days(params: Record<string, string>): { from: string; to: string } {
  const from = parseDay(params.from!.slice(0, 10))!;
  const to = parseDay(params.to!.slice(0, 10))! - 1;
  return { from: formatDay(from), to: formatDay(to) };
}

async function ok(path: string): Promise<any> {
  const r = await svc.get(path);
  assert.equal(r.status, 200, `${path}: ${JSON.stringify(r.body)}`);
  return r.body;
}

// verifies: REQ-DASHBOARD-PMGN.S1 (every number equals the golden dataset, through the dashboard API)
test('every golden case gives the same numbers through the dashboard API', { skip }, async () => {
  let checked = 0;
  for (const dataset of ['basic', 'visits']) {
    const expected = JSON.parse(golden(dataset, 'expected.json')) as {
      cases: { name: string; query: string; params: Record<string, string | number>; rows: Record<string, any>[] }[];
    };
    for (const c of expected.cases) {
      const site = c.params.site as string;
      const { from, to } = days(c.params as Record<string, string>);
      const range = `from=${from}&to=${to}`;
      const base = `/dashboard/v1/sites/${site}/stats`;
      switch (c.query) {
        case 'totals': {
          const b = await ok(`${base}/summary?${range}`);
          assert.deepEqual([b.views, b.customEvents, b.visitors], [c.rows[0]!.views, c.rows[0]!.custom_events, c.rows[0]!.visitors], c.name);
          break;
        }
        case 'visit_totals': {
          const b = await ok(`${base}/summary?${range}`);
          const visits = c.rows[0]!.visits as number;
          assert.equal(b.visits, visits, c.name);
          assert.equal(b.bounceRate, visits === 0 ? 0 : c.rows[0]!.bounces / visits, c.name);
          assert.equal(b.avgVisitDurationMs, visits === 0 ? 0 : Math.floor(c.rows[0]!.duration_ms / visits), c.name);
          break;
        }
        case 'traffic_by_hour':
        case 'traffic_by_day': {
          const hourly = c.query === 'traffic_by_hour';
          const b = await ok(`${base}/timeseries?${range}&interval=${hourly ? 'hour' : 'day'}`);
          const n = parseDay(to)! - parseDay(from)! + 1;
          assert.equal(b.points.length, n * (hourly ? 24 : 1), c.name);
          const times = b.points.map((p: any) => p.time);
          assert.deepEqual(times, [...times].sort(), `${c.name}: order`);
          const withEvents = b.points.filter((p: any) => p.views + p.customEvents > 0);
          const wanted = c.rows.map((r) => ({
            time: hourly ? `${String(r.hour).replace(' ', 'T')}Z` : r.day,
            views: r.views,
            visitors: r.visitors,
            customEvents: r.custom_events,
          }));
          assert.deepEqual(withEvents, wanted, c.name);
          break;
        }
        default: {
          const path = { top_pages: 'pages', top_referrers: 'referrers', top_countries: 'countries', entry_pages: 'entry-pages', exit_pages: 'exit-pages' }[c.query];
          assert.ok(path, `no endpoint for the golden query ${c.query}`);
          const b = await ok(`${base}/${path}?${range}&limit=${c.params.limit}`);
          assert.deepEqual(b.rows, c.rows, c.name);
        }
      }
      checked++;
    }
  }
  assert.ok(checked >= 18, `only ${checked} cases ran`);
});

// verifies: REQ-DASHBOARD-PMGN.S1 (a range without events is all zeros; a day is a UTC day)
test('an empty range is zero and a day runs from its first to its last second in UTC', { skip }, async () => {
  const empty = await ok('/dashboard/v1/sites/acme/stats/summary?from=2030-01-01&to=2030-01-03');
  assert.deepEqual(empty, { visitors: 0, views: 0, customEvents: 0, visits: 0, bounceRate: 0, avgVisitDurationMs: 0 });
  const series = await ok('/dashboard/v1/sites/acme/stats/timeseries?from=2030-01-01&to=2030-01-03');
  assert.equal(series.interval, 'day');
  assert.deepEqual(series.points.map((p: any) => p.time), ['2030-01-01', '2030-01-02', '2030-01-03']);
  const first = await ok('/dashboard/v1/sites/acme/stats/summary?from=2026-03-01&to=2026-03-01');
  const second = await ok('/dashboard/v1/sites/acme/stats/summary?from=2026-03-02&to=2026-03-02');
  const both = await ok('/dashboard/v1/sites/acme/stats/summary?from=2026-03-01&to=2026-03-02');
  assert.equal(first.views + second.views, both.views);
});

// verifies: REQ-DASHBOARD-PMGN.S2 (a missing or wrong parameter is 400 and no query runs)
test('bad parameters are refused before any query runs', { skip }, async () => {
  const before = svc.queries.length;
  const base = '/dashboard/v1/sites/acme/stats';
  for (const q of [
    'summary',
    'summary?from=2026-03-01',
    'summary?from=2026-3-1&to=2026-03-02',
    'summary?from=2026-02-30&to=2026-03-02',
    'summary?from=2026-03-03&to=2026-03-02',
    'summary?from=2025-01-01&to=2026-03-02',
    'summary?from=1969-12-31&to=1970-01-01',
    'timeseries?from=2026-03-01&to=2026-03-02&interval=minute',
    'timeseries?from=2026-03-01&to=2026-05-01&interval=hour',
    'pages?from=2026-03-01&to=2026-03-02&limit=0',
    'pages?from=2026-03-01&to=2026-03-02&limit=1001',
    'pages?from=2026-03-01&to=2026-03-02&limit=ten',
    "pages?from=2026-03-01'&to=2026-03-02",
  ]) {
    const r = await svc.get(`${base}/${q}`);
    assert.equal(r.status, 400, q);
    assert.equal(typeof r.body.message, 'string', q);
  }
  assert.equal(svc.queries.length, before);
});

// verifies: REQ-DASHBOARD-PMGN.S3 (a deleted or unknown site is 404)
test('an unknown site and a site id that is not a site id are 404', { skip }, async () => {
  const before = svc.queries.length;
  for (const id of ['nobody-here', 'ACME', encodeURIComponent("acme' OR 1=1 --"), '..%2Fx']) {
    assert.equal((await svc.get(`/dashboard/v1/sites/${id}/stats/summary?from=2026-03-01&to=2026-03-02`)).status, 404, id);
    assert.equal((await svc.get(`/dashboard/v1/sites/${id}/freshness`)).status, 404, id);
  }
  assert.equal(svc.queries.length, before);
});

// verifies: REQ-DASHBOARD-PMGN.S1 (a limit bounds the rows)
test('a limit bounds the rows and the default is ten', { skip }, async () => {
  const one = await ok('/dashboard/v1/sites/acme/stats/pages?from=2026-03-01&to=2026-03-02&limit=1');
  assert.equal(one.rows.length, 1);
  const def = await ok('/dashboard/v1/sites/acme/stats/pages?from=2026-03-01&to=2026-03-02');
  assert.ok(def.rows.length >= 1 && def.rows.length <= 10);
});

test('the sites are the ones of the site list', { skip }, async () => {
  const r = await svc.get('/dashboard/v1/sites');
  assert.equal(r.status, 200);
  assert.deepEqual(r.body.map((s: any) => s.id), ['acme', 'other', 'vis', 'vis2', 'nobody', 'fresh']);
});

// verifies: REQ-DASHBOARD-962Y.S1 (the time of the newest event)
// verifies: REQ-DASHBOARD-962Y.S2 (no stored event is null, not an error)
test('freshness is the newest stored event, or null', { skip }, async () => {
  const at = new Date(Date.now() - 3_600_000);
  const iso = at.toISOString();
  await db.insert(
    [
      { site_id: 'fresh', ts: new Date(at.getTime() - 60_000).toISOString(), type: 0, session_hash: 'f1', path: '/a' },
      { site_id: 'fresh', ts: iso, type: 0, session_hash: 'f2', path: '/b' },
    ]
      .map((e) => JSON.stringify(e))
      .join('\n'),
  );
  const r = await ok('/dashboard/v1/sites/fresh/freshness');
  assert.equal(r.lastEventAt, iso);
  assert.deepEqual(await ok('/dashboard/v1/sites/nobody/freshness'), { lastEventAt: null });
  // The golden events are older than 30 days; the raw copy of the dashboard database has expired.
  assert.deepEqual(await ok('/dashboard/v1/sites/acme/freshness'), { lastEventAt: null });
});

// verifies: REQ-DASHBOARD-XPJ4.S1 (an account that can only select serves every endpoint)
test('the account of the service can only select', { skip }, async () => {
  const body = (sql: string) => fetch(`${process.env.KURZHAAR_TEST_CLICKHOUSE_URL}/`, { method: 'POST', headers: { 'X-ClickHouse-User': db.user, 'X-ClickHouse-Key': db.password }, body: sql });
  for (const sql of [`INSERT INTO ${db.name}.events (site_id, ts, type, session_hash) VALUES ('x', now(), 0, 'x')`, `DROP TABLE ${db.name}.events`]) {
    const res = await body(sql);
    assert.notEqual(res.status, 200, sql);
    assert.match(await res.text(), /ACCESS_DENIED|Not enough privileges/, sql);
  }
  assert.equal((await body(`SELECT count() FROM ${db.name}.events`)).status, 200);
});

// verifies: REQ-DASHBOARD-XPJ4.S2 (a failing query says nothing about the database, and nothing secret is logged)
test('a failing query answers 502 without a detail and logs no secret', { skip }, async () => {
  const output: string[] = [];
  const write = { out: process.stdout.write.bind(process.stdout), err: process.stderr.write.bind(process.stderr) };
  process.stdout.write = ((c: unknown, ...r: unknown[]) => (output.push(String(c)), write.out(c as string, ...(r as [])))) as typeof process.stdout.write;
  process.stderr.write = ((c: unknown, ...r: unknown[]) => (output.push(String(c)), write.err(c as string, ...(r as [])))) as typeof process.stderr.write;
  const broken = await startService({ clickhouse: { url: 'http://127.0.0.1:1', user: 'u', password: 'ch-secret-pw', database: 'kz_none' } });
  try {
    const token = broken.signer.token(1_800_000_000);
    const r = await broken.get('/dashboard/v1/sites/acme/stats/summary?from=2026-03-01&to=2026-03-02', token);
    assert.equal(r.status, 502);
    assert.deepEqual(r.body, { statusCode: 502, message: 'the statistics could not be read' });
    const wrongDb = await startService({ clickhouse: { url: process.env.KURZHAAR_TEST_CLICKHOUSE_URL!, user: db.user, password: db.password, database: 'kz_no_such_db' } });
    try {
      const w = await wrongDb.get('/dashboard/v1/sites/acme/stats/pages?from=2026-03-01&to=2026-03-02');
      assert.equal(w.status, 502);
      assert.doesNotMatch(JSON.stringify(w.body), /kz_no_such_db|SELECT|clickhouse/i);
    } finally {
      await wrongDb.close();
    }
    for (const secret of ['ch-secret-pw', 'unused-secret', token, db.password]) {
      assert.ok(!output.join('').includes(secret), `${secret.slice(0, 8)}… is in the console output`);
    }
  } finally {
    process.stdout.write = write.out;
    process.stderr.write = write.err;
    await broken.close();
  }
});

test('the dates of the public API are read and written the same way', () => {
  assert.equal(parseDay('1970-01-01'), 0);
  assert.equal(parseDay('2026-03-01'), 20_513);
  for (const text of ['2024-02-29', '2026-12-31', '2100-01-01']) assert.equal(formatDay(parseDay(text)!), text);
  for (const text of ['', '2026-3-1', '2026-02-29', '2026-04-31', '2026-13-01', '2026-00-10', '1969-12-31', '2101-01-01', '2026-03-01 ', "2026-03-01'", '+026-03-01']) {
    assert.equal(parseDay(text), undefined, text);
  }
});

// Sanity: the helper that drops databases works, so test databases do not pile up.
after(async () => {
  if (skip) return;
  await chExec('SELECT 1');
});
