// Shared by the tests: a signing key, a service started on a random port, a ClickHouse database
// made by the schema tool, and the golden datasets.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { generateKeyPairSync, sign, type KeyObject } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { start, type Running } from '../src/app.ts';
import { loadConfig } from '../src/config.ts';
import { Queries } from '../src/queries.ts';
import { ClickHouse } from '../src/clickhouse.ts';
import type { Site, Sites } from '../src/sites.ts';

const here = dirname(fileURLToPath(import.meta.url));
// dist/test -> the repository root
export const ROOT = join(here, '..', '..', '..', '..', '..');

export const CH_URL = process.env.KURZHAAR_TEST_CLICKHOUSE_URL;
export const skipClickHouse = CH_URL ? false : 'KURZHAAR_TEST_CLICKHOUSE_URL is not set';

const b64url = (b: Buffer | string) => Buffer.from(b).toString('base64url');

export class Signer {
  readonly privateKey: KeyObject;
  readonly publicHex: string;
  constructor() {
    const pair = generateKeyPairSync('ed25519');
    this.privateKey = pair.privateKey;
    const der = pair.publicKey.export({ format: 'der', type: 'spki' });
    this.publicHex = der.subarray(der.length - 32).toString('hex');
  }
  /** An access token in the admin backend's format. */
  token(nowS: number, over: Record<string, unknown> = {}, header: Record<string, unknown> = { alg: 'EdDSA', typ: 'JWT' }, key = this.privateKey): string {
    const claims = { sub: 'user-1', role: 'viewer', iat: nowS, exp: nowS + 900, iss: 'kurzhaar-admin', ...over };
    const body = `${b64url(JSON.stringify(header))}.${b64url(JSON.stringify(claims))}`;
    return `${body}.${b64url(sign(null, Buffer.from(body), key))}`;
  }
}

export const NOW_MS = 1_800_000_000_000;
export const NOW_S = NOW_MS / 1000;

export const SITE_IDS = ['acme', 'other', 'vis', 'vis2', 'nobody', 'fresh'];
export const fakeSites: Sites = {
  async list(): Promise<Site[]> {
    return SITE_IDS.map((id) => ({ id, name: id, timezone: 'UTC' }));
  },
  async find(id: string): Promise<Site | undefined> {
    return SITE_IDS.includes(id) ? { id, name: id, timezone: 'UTC' } : undefined;
  },
};

export interface Service {
  base: string;
  signer: Signer;
  running: Running;
  /** Every request the service sent to ClickHouse. */
  queries: string[];
  get(path: string, token?: string | null): Promise<{ status: number; body: any }>;
  close(): Promise<void>;
}

export interface ServiceOptions {
  clickhouse?: { url: string; user?: string; password?: string; database: string };
  sites?: Sites;
  clock?: () => number;
}

/** The service with a fake site list and the given ClickHouse account. */
export async function startService(o: ServiceOptions = {}): Promise<Service> {
  const signer = new Signer();
  const ch = o.clickhouse ?? { url: 'http://127.0.0.1:1', database: 'none' };
  const config = {
    ...loadConfig({
      KURZHAAR_DASHBOARD_POSTGRES_URL: 'postgres://unused:unused-secret@127.0.0.1:1/unused',
      KURZHAAR_DASHBOARD_CLICKHOUSE_URL: ch.url,
      ...(ch.user ? { KURZHAAR_DASHBOARD_CLICKHOUSE_USER: ch.user } : {}),
      ...(ch.password ? { KURZHAAR_DASHBOARD_CLICKHOUSE_PASSWORD: ch.password } : {}),
      KURZHAAR_DASHBOARD_CLICKHOUSE_DATABASE: ch.database,
      KURZHAAR_DASHBOARD_SESSION_PUBLIC_KEY: signer.publicHex,
    }),
    listen: { host: '127.0.0.1', port: 0 },
  };
  const queries: string[] = [];
  const counting = new Queries(new ClickHouse(config.clickhouse), config.clickhouse.database);
  // Count what reaches ClickHouse, by wrapping the methods the controller uses.
  for (const name of Object.getOwnPropertyNames(Object.getPrototypeOf(counting)).filter((n) => n !== 'constructor' && !n.startsWith('#'))) {
    const original = (counting as any)[name].bind(counting);
    (counting as any)[name] = (...args: unknown[]) => (queries.push(name), original(...args));
  }
  const running = await start(config, o.clock ?? (() => NOW_MS), { sites: o.sites ?? fakeSites, queries: counting });
  const base = (await running.app.getUrl()).replace('[::1]', '127.0.0.1');
  return {
    base,
    signer,
    running,
    queries,
    async get(path, token = signer.token(NOW_S)) {
      const res = await fetch(base + path, { headers: token === null ? {} : { cookie: `kz_access=${token}` } });
      const text = await res.text();
      let body: unknown;
      try {
        body = JSON.parse(text);
      } catch {
        body = text;
      }
      return { status: res.status, body };
    },
    close: () => running.close(),
  };
}

// ---- ClickHouse

export function chAdminHeaders(): Record<string, string> {
  const h: Record<string, string> = {};
  if (process.env.KURZHAAR_TEST_CLICKHOUSE_USER) h['X-ClickHouse-User'] = process.env.KURZHAAR_TEST_CLICKHOUSE_USER;
  if (process.env.KURZHAAR_TEST_CLICKHOUSE_PASSWORD) h['X-ClickHouse-Key'] = process.env.KURZHAAR_TEST_CLICKHOUSE_PASSWORD;
  return h;
}

export async function chExec(sql: string): Promise<void> {
  const res = await fetch(CH_URL!, { method: 'POST', headers: chAdminHeaders(), body: sql });
  assert.equal(res.status, 200, await res.text());
}

let counter = 0;

export interface TestDatabase {
  name: string;
  user: string;
  password: string;
  insert(ndjson: string): Promise<void>;
  drop(): Promise<void>;
}

function schema(args: string[]): Promise<void> {
  const cli = join(ROOT, 'schema', 'migrate', 'src', 'cli.ts');
  const url = new URL(CH_URL!);
  return new Promise((resolve, reject) =>
    execFile(
      process.execPath,
      [cli, ...args],
      {
        env: {
          ...process.env,
          CLICKHOUSE_URL: CH_URL!,
          CLICKHOUSE_USER: process.env.KURZHAAR_TEST_CLICKHOUSE_USER ?? url.username,
          CLICKHOUSE_PASSWORD: process.env.KURZHAAR_TEST_CLICKHOUSE_PASSWORD ?? url.password,
        },
      },
      (err, _out, stderr) => (err ? reject(new Error(stderr)) : resolve()),
    ),
  );
}

/** A dashboard database made by the schema tool, and an account that can only select from it. */
export async function createDatabase(): Promise<TestDatabase> {
  const n = `${process.pid}_${Date.now() % 1_000_000}_${counter++}`;
  const name = `kz_dash_test_${n}`;
  const user = `${name}_reader`;
  const password = 'reader-password';
  await chExec(`DROP DATABASE IF EXISTS ${name} SYNC`);
  await schema(['migrate', 'dashboard', '--database', name]);
  await chExec(`CREATE USER ${user} IDENTIFIED BY '${password}'`);
  await chExec(`GRANT SELECT ON ${name}.* TO ${user}`);
  return {
    name,
    user,
    password,
    async insert(ndjson) {
      const q = encodeURIComponent(`INSERT INTO ${name}.events SETTINGS date_time_input_format = 'best_effort' FORMAT JSONEachRow`);
      const res = await fetch(`${CH_URL}/?query=${q}`, { method: 'POST', headers: chAdminHeaders(), body: ndjson });
      assert.equal(res.status, 200, await res.text());
    },
    async drop() {
      await chExec(`DROP DATABASE IF EXISTS ${name} SYNC`);
      await chExec(`DROP USER IF EXISTS ${user}`);
    },
  };
}

export function golden(dataset: string, file: string): string {
  return readFileSync(join(ROOT, 'contracts', 'golden', dataset, file), 'utf8');
}
