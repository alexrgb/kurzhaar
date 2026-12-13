// The service over HTTP against a real Postgres, with an owner made by the bootstrap command,
// a controlled clock and the console captured.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { start, type Running } from '../src/app.ts';
import { loadConfig } from '../src/config.ts';
import { migrate } from '../src/migrate.ts';
import { connect, createDb, type TestDb } from './db.ts';

export const KEY = 'a1'.repeat(32);
export const CLI = join(dirname(fileURLToPath(import.meta.url)), '..', 'src', 'cli.js');
export const OWNER_PW = 'owner-password-123';

/** A browser: keeps cookies, sends the CSRF header unless told not to. */
export class Browser {
  jar = new Map<string, string>();
  constructor(private readonly base: string) {}

  async req(method: string, path: string, body?: unknown, opts: { csrf?: boolean } = {}): Promise<Response> {
    const headers: Record<string, string> = {};
    if (body !== undefined) headers['content-type'] = 'application/json';
    if (opts.csrf !== false) headers['x-kurzhaar-csrf'] = '1';
    if (this.jar.size) headers.cookie = [...this.jar].map(([k, v]) => `${k}=${v}`).join('; ');
    const res = await fetch(this.base + path, { method, headers, body: body === undefined ? undefined : JSON.stringify(body) });
    for (const c of res.headers.getSetCookie()) {
      const [pair, ...attrs] = c.split(';');
      const [k, v] = pair!.split('=') as [string, string];
      if (attrs.some((a) => a.trim() === 'Max-Age=0')) this.jar.delete(k);
      else this.jar.set(k, v);
    }
    return res;
  }

  signIn(email: string, password: string): Promise<Response> {
    return this.req('POST', '/admin/v1/auth/sign-in', { email, password });
  }
}

export interface Rig {
  db: TestDb;
  running: Running;
  base: string;
  now: { ms: number };
  output: string[];
  browser(): Browser;
}

export function runCli(args: string[], env: Record<string, string>, input: string): Promise<{ code: number; out: string }> {
  return new Promise((resolve) => {
    const child = execFile(process.execPath, [CLI, ...args], { env: { ...process.env, ...env } }, (err, stdout, stderr) =>
      resolve({ code: err ? ((err as { code?: number }).code ?? 1) : 0, out: stdout + stderr }),
    );
    child.stdin!.end(input);
  });
}

/** A migrated database, an owner made with the command, and the service with a controlled clock. */
export async function withRig(f: (r: Rig) => Promise<void>, env: Record<string, string> = {}): Promise<void> {
  const db = await createDb();
  const m = await connect(db.migrateUrl);
  await migrate(m);
  await m.end();
  const url = await db.loginUrl('kurzhaar_admin_app');
  const made = await runCli(['create-owner', '--email', 'owner@example.com'], { KURZHAAR_ADMIN_DATABASE_URL: url }, `${OWNER_PW}\n`);
  assert.equal(made.code, 0, made.out);
  const now = { ms: Date.now() };
  // Everything the service writes to the console, to look for secrets.
  const output: string[] = [];
  const write = { out: process.stdout.write.bind(process.stdout), err: process.stderr.write.bind(process.stderr) };
  process.stdout.write = ((chunk: unknown, ...rest: unknown[]) => (output.push(String(chunk)), write.out(chunk as string, ...(rest as []))));
  process.stderr.write = ((chunk: unknown, ...rest: unknown[]) => (output.push(String(chunk)), write.err(chunk as string, ...(rest as []))));
  const config = {
    ...loadConfig({ KURZHAAR_ADMIN_DATABASE_URL: url, KURZHAAR_ADMIN_SESSION_KEY: KEY, ...env }),
    listen: { host: '127.0.0.1', port: 0 },
    metricsListen: { host: '127.0.0.1', port: 0 },
  };
  const running = await start(config, () => now.ms);
  const base = (await running.app.getUrl()).replace('[::1]', '127.0.0.1');
  try {
    await f({ db, running, base, now, output, browser: () => new Browser(base) });
  } finally {
    process.stdout.write = write.out;
    process.stderr.write = write.err;
    await running.close();
    await db.drop();
  }
}

export async function owner(r: Rig): Promise<Browser> {
  const b = r.browser();
  assert.equal((await b.signIn('owner@example.com', OWNER_PW)).status, 204);
  return b;
}

export async function addUser(r: Rig, role: string, email = `${role}@example.com`, password = `${role}-password-123`): Promise<Browser> {
  const o = await owner(r);
  const res = await o.req('POST', '/admin/v1/users', { email, role, password });
  assert.equal(res.status, 201, await res.text());
  const b = r.browser();
  assert.equal((await b.signIn(email, password)).status, 204);
  return b;
}

export async function auditActions(db: TestDb): Promise<{ actor: string; action: string; details: Record<string, unknown> }[]> {
  return (await db.admin.query('SELECT actor, action, details FROM audit_log ORDER BY id')).rows;
}

