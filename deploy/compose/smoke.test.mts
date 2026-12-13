// End-to-end check of the minimal compose stack: the admin backend, its migrations and logins,
// and the collector reading sites from Postgres. Start the stack first, then run this file
// from deploy/compose (Node 24 or newer):
//   docker compose up -d --wait
//   node --test smoke.test.mts
// COMPOSE_PROJECT (default kurzhaar), COMPOSE_ENV_FILE, ADMIN_URL, COLLECTOR_URL, PUBLIC_API_URL, WEB_PORT and
// WEB_DOMAIN point it
// at another stack.
import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import http from 'node:http';
import { readFileSync } from 'node:fs';
import { randomBytes } from 'node:crypto';

const ADMIN = process.env.ADMIN_URL ?? 'http://127.0.0.1:8090';
const COLLECTOR = process.env.COLLECTOR_URL ?? 'http://127.0.0.1:8080';
const PUBLIC_API = process.env.PUBLIC_API_URL ?? 'http://127.0.0.1:8081';
// The web edge: reached on this machine's port WEB_PORT (default 80) with the host name set by hand,
// so that no name resolution is needed. WEB_DOMAIN is KURZHAAR_DOMAIN.
const WEB_PORT = Number(process.env.WEB_PORT ?? 80);
const WEB_DOMAIN = process.env.WEB_DOMAIN ?? 'kurzhaar.localhost';
const compose = [
  'compose',
  '-p',
  process.env.COMPOSE_PROJECT ?? 'kurzhaar',
  ...(process.env.COMPOSE_ENV_FILE ? ['--env-file', process.env.COMPOSE_ENV_FILE] : []),
];

function dc(args: string[], input?: string): string {
  return execFileSync('docker', [...compose, ...args], { input, encoding: 'utf8', stdio: ['pipe', 'pipe', 'pipe'] }).trim();
}

/** One value from Postgres, read as the database owner inside the postgres container. */
function sql(query: string): string {
  return dc(['exec', '-T', 'postgres', 'sh', '-c', 'psql -U "$POSTGRES_USER" -d "$POSTGRES_DB" -tA -c "$0"', query]);
}

function streamLength(): number {
  return Number(dc(['exec', '-T', 'redis', 'sh', '-c', 'redis-cli -a "$REDIS_PASSWORD" --no-auth-warning XLEN kurzhaar:events:0']));
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

// verifies: REQ-ADMIN-Y9T1.S1 (migrations applied, admin ready, today's and tomorrow's salts, collector ready)
test('the stack is up with its schema, salts and a ready collector', async () => {
  assert.equal(sql("SELECT count(*) FROM admin_schema_migrations WHERE name = '0001_initial.sql'"), '1');
  assert.equal((await fetch(`${ADMIN}/readyz`)).status, 200);
  assert.equal(sql('SELECT count(*) FROM collector_salts'), '2');
  assert.equal((await fetch(`${COLLECTOR}/readyz`)).status, 200);
  assert.equal((await fetch(`${PUBLIC_API}/readyz`)).status, 200);
});

// verifies: REQ-ADMIN-Y9T1.S3 (logins are members of their group only; passwords are not in the compose file)
test('each service logs in with a login of its own group only', () => {
  const groups = (login: string) =>
    sql(`SELECT string_agg(g.rolname, ',' ORDER BY g.rolname) FROM pg_auth_members m JOIN pg_roles g ON g.oid = m.roleid JOIN pg_roles u ON u.oid = m.member WHERE u.rolname = '${login}'`);
  assert.equal(groups('kurzhaar_collector_login'), 'kurzhaar_collector');
  assert.equal(groups('kurzhaar_admin'), 'kurzhaar_admin_app');
  assert.equal(groups('kurzhaar_api_login'), 'kurzhaar_service_reader');
  assert.equal(sql("SELECT rolsuper OR rolcreaterole OR rolcreatedb FROM pg_roles WHERE rolname IN ('kurzhaar_admin', 'kurzhaar_collector_login', 'kurzhaar_api_login') GROUP BY 1"), 'f');
  // A password in the compose file is only ever a development default inside ${VAR:-default}.
  const file = readFileSync(new URL('./docker-compose.yml', import.meta.url), 'utf8');
  for (const [i, line] of file.split('\n').entries()) {
    if (line.trim().startsWith('#')) continue;
    const bare = line.replace(/\$\{[^}]*\}/g, '');
    assert.doesNotMatch(bare, /(PASSWORD|SESSION_KEY|IDENTITY_KEY)\s*:\s*[^\s$]/, `line ${i + 1}: ${line.trim()}`);
    assert.doesNotMatch(bare, /:\/\/[^\s/@]*:[^\s/@$]+@/, `line ${i + 1}: ${line.trim()}`);
  }
});

// verifies: REQ-ADMIN-Y9T1.S2 (a site created through the API is collected within seconds, no restart)
// verifies: REQ-API-Q6JR.S1 (the collected view is read back through the public API with a new key)
test('a site created through the admin API is collected within seconds', async () => {
  const email = `smoke-${randomBytes(4).toString('hex')}@example.com`;
  const password = randomBytes(18).toString('base64url');
  dc(['run', '--rm', '-T', '--no-deps', 'admin', 'create-owner', '--email', email], `${password}\n`);

  const headers = { 'content-type': 'application/json', 'x-kurzhaar-csrf': '1' };
  const signIn = await fetch(`${ADMIN}/admin/v1/auth/sign-in`, { method: 'POST', headers, body: JSON.stringify({ email, password }) });
  assert.equal(signIn.status, 204);
  const setCookies = signIn.headers.getSetCookie();
  // The access cookie is shared by the whole domain; the refresh cookie stays on the admin API.
  assert.match(setCookies.find((c) => c.startsWith('kz_access='))!, new RegExp(`; Path=/; Domain=\\.${WEB_DOMAIN.replaceAll('.', '\\.')};`));
  assert.doesNotMatch(setCookies.find((c) => c.startsWith('kz_refresh='))!, /Domain=/);
  const cookie = setCookies.map((c) => c.split(';')[0]).join('; ');
  const created = await fetch(`${ADMIN}/admin/v1/sites`, { method: 'POST', headers: { ...headers, cookie }, body: JSON.stringify({ name: 'Smoke' }) });
  assert.equal(created.status, 201);
  const site = (await created.json()) as { id: string; keys: { key: string }[] };
  const key = site.keys[0]!.key;

  const before = streamLength();
  const started = Date.now();
  let queued = false;
  while (!queued && Date.now() - started < 10_000) {
    const res = await fetch(`${COLLECTOR}/v1/collect`, {
      method: 'POST',
      headers: {
        'content-type': 'text/plain;charset=UTF-8',
        'user-agent': 'Mozilla/5.0 (Macintosh; Intel Mac OS X 14_5) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Safari/605.1.15',
      },
      body: `v::1|k::${key}|s::1920x1080|l::uk\nts::1000|u::/`,
    });
    assert.equal(res.status, 202);
    await sleep(500);
    queued = streamLength() > before;
  }
  assert.ok(queued, 'the collector did not queue a batch for the new site within 10 seconds');

  const issued = await fetch(`${ADMIN}/admin/v1/api-keys`, {
    method: 'POST',
    headers: { ...headers, cookie },
    body: JSON.stringify({ name: 'Smoke', scopes: ['read:stats'], siteIds: [site.id] }),
  });
  assert.equal(issued.status, 201);
  const apiKey = ((await issued.json()) as { key: string }).key;

  // A range around today, so that a run at midnight finds the view too.
  const day = (offset: number) => new Date(Date.now() + offset * 86_400_000).toISOString().slice(0, 10);
  const url = `${PUBLIC_API}/v1/sites/${site.id}/stats/summary?from=${day(-1)}&to=${day(1)}`;
  let views = 0;
  let status = 0;
  const asked = Date.now();
  while (views < 1 && Date.now() - asked < 20_000) {
    const res = await fetch(url, { headers: { authorization: `Bearer ${apiKey}` } });
    status = res.status;
    if (res.ok) views = ((await res.json()) as { views: number }).views;
    if (views < 1) await sleep(500);
  }
  assert.ok(views >= 1, `the public API showed no view within 20 seconds (last status ${status})`);
  assert.equal((await fetch(url)).status, 401);

  // The dashboard backend answers the same session, through the web edge, with the same numbers.
  // verifies: REQ-DASHBOARD-1GGW.S1 (a user who signed in through the real admin backend is answered)
  // verifies: REQ-DASHBOARD-PMGN.S1 (the dashboard and the public API give the same numbers)
  const dashboard = `/dashboard/v1/sites/${site.id}/stats/summary?from=${day(-1)}&to=${day(1)}`;
  const mine = await viaWeb('app-api', dashboard, { cookie });
  assert.equal(mine.status, 200, mine.body);
  const publicNumbers = (await (await fetch(url, { headers: { authorization: `Bearer ${apiKey}` } })).json()) as Record<string, number>;
  assert.deepEqual(JSON.parse(mine.body), publicNumbers);
  assert.equal((await viaWeb('app-api', dashboard)).status, 401);
  assert.ok((JSON.parse((await viaWeb('app-api', '/dashboard/v1/sites', { cookie })).body) as { id: string }[]).some((s) => s.id === site.id));
});

function viaWeb(host: string, path: string, headers: Record<string, string> = {}): Promise<{ status: number; body: string }> {
  return new Promise((resolve, reject) => {
    const req = http.request({ host: '127.0.0.1', port: WEB_PORT, path, headers: { host: `${host}.${WEB_DOMAIN}`, ...headers } }, (res) => {
      let body = '';
      res.on('data', (c) => (body += c));
      res.on('end', () => resolve({ status: res.statusCode ?? 0, body }));
    });
    req.on('error', reject);
    req.end();
  });
}

// verifies: REQ-WEB-G7M4.S1 (the six hosts reach their services through the web edge in compose)
test('the web edge reaches every service by its host name', async () => {
  assert.match((await viaWeb('app', '/')).body, /<title>Kurzhaar<\/title>/);
  assert.match((await viaWeb('admin', '/users')).body, /<title>Kurzhaar admin<\/title>/);
  // The dashboard backend refuses a request without a session.
  assert.equal((await viaWeb('app-api', '/dashboard/v1/sites')).status, 401);
  assert.equal((await viaWeb('admin-api', '/readyz')).status, 200);
  assert.equal((await viaWeb('collect', '/readyz')).status, 200);
  assert.equal((await viaWeb('api', '/readyz')).status, 200);
  // The public API answers a request without a key itself, through the edge.
  assert.equal((await viaWeb('api', '/v1/sites')).status, 401);
});
