#!/usr/bin/env node
import pg from 'pg';
import { start } from './app.ts';
import { createUser } from './auth.ts';
import { inTransaction } from './db.ts';
import { ConfigError, loadConfig, required } from './config.ts';
import { migrate, MigrationError } from './migrate.ts';
import { buildDocument, render } from './openapi.ts';
import { SessionKey } from './tokens.ts';

const usage = `usage:
  kurzhaar-admin migrate    apply the Postgres migrations (KURZHAAR_ADMIN_MIGRATE_DATABASE_URL)
  kurzhaar-admin serve      run the service (KURZHAAR_ADMIN_DATABASE_URL, KURZHAAR_ADMIN_SESSION_KEY,
                            KURZHAAR_ADMIN_LISTEN, KURZHAAR_ADMIN_METRICS_LISTEN)
  kurzhaar-admin create-owner --email ADDRESS
                            create an owner; the password is read from standard input
                            (KURZHAAR_ADMIN_DATABASE_URL)
  kurzhaar-admin session-public-key
                            print the public key of the session key (KURZHAAR_ADMIN_SESSION_KEY), for the
                            dashboard backend's KURZHAAR_DASHBOARD_SESSION_PUBLIC_KEY
  kurzhaar-admin openapi    print the OpenAPI document of the admin API
  kurzhaar-admin healthcheck
                            exit 0 when the service on this host is ready (KURZHAAR_ADMIN_LISTEN)`;

/** Standard input without its final line break. */
async function readStdin(): Promise<string> {
  const chunks: Buffer[] = [];
  for await (const chunk of process.stdin) chunks.push(chunk as Buffer);
  return Buffer.concat(chunks).toString('utf8').replace(/\r?\n$/, '');
}

const [cmd] = process.argv.slice(2);

try {
  if (cmd === 'migrate') {
    const url = required(process.env, 'KURZHAAR_ADMIN_MIGRATE_DATABASE_URL');
    const client = new pg.Client({ connectionString: url.expose() });
    await client.connect();
    try {
      const r = await migrate(client);
      console.log(`applied [${r.applied.join(', ')}], already applied [${r.skipped.join(', ')}]`);
    } finally {
      await client.end();
    }
  } else if (cmd === 'create-owner') {
    // spec: REQ-ADMIN-0FJJ
    const i = process.argv.indexOf('--email');
    const email = i > 0 ? process.argv[i + 1] : undefined;
    if (!email) {
      console.error(usage);
      process.exit(2);
    }
    const url = required(process.env, 'KURZHAAR_ADMIN_DATABASE_URL');
    if (process.stdin.isTTY) process.stderr.write('password (input is not hidden; pipe it in to keep it off the screen): ');
    const password = await readStdin();
    const pool = new pg.Pool({ connectionString: url.expose(), max: 1 });
    try {
      const user = await inTransaction(pool, (c) => createUser(c, 'system', email, 'owner', password));
      console.log(`created owner ${user.email} (${user.id})`);
    } finally {
      await pool.end();
    }
  } else if (cmd === 'healthcheck') {
    // For images without curl: ask the service listening on this host for /readyz.
    const port = (process.env.KURZHAAR_ADMIN_LISTEN ?? '0.0.0.0:8090').split(':').pop();
    const res = await fetch(`http://127.0.0.1:${port}/readyz`, { signal: AbortSignal.timeout(3000) }).catch(() => undefined);
    process.exit(res?.ok ? 0 : 1);
  } else if (cmd === 'session-public-key') {
    // Only the public half: 64 hex characters. The seed itself is never printed.
    const key = SessionKey.fromHex('KURZHAAR_ADMIN_SESSION_KEY', required(process.env, 'KURZHAAR_ADMIN_SESSION_KEY').expose());
    console.log(key.publicKeyHex());
  } else if (cmd === 'openapi') {
    process.stdout.write(render(await buildDocument()));
  } else if (cmd === 'serve') {
    await start(loadConfig());
  } else {
    console.error(usage);
    process.exit(2);
  }
} catch (e) {
  const status = (e as { getStatus?: () => number }).getStatus?.();
  if (status) {
    // A refusal from the user rules (weak password, existing e-mail).
    console.error(`kurzhaar-admin: ${(e as { message: string }).message}`);
    process.exit(1);
  }
  if (e instanceof ConfigError || e instanceof MigrationError) {
    console.error(`kurzhaar-admin: ${e.message}`);
    process.exit(1);
  }
  // A driver error may quote the connection string; print only its message.
  console.error(`kurzhaar-admin: ${(e as Error).message}`);
  process.exit(1);
}
