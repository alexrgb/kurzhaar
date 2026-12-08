#!/usr/bin/env node
import pg from 'pg';
import { start } from './app.ts';
import { ConfigError, loadConfig, required } from './config.ts';
import { migrate, MigrationError } from './migrate.ts';

const usage = `usage:
  kurzhaar-admin migrate    apply the Postgres migrations (KURZHAAR_ADMIN_MIGRATE_DATABASE_URL)
  kurzhaar-admin serve      run the service (KURZHAAR_ADMIN_DATABASE_URL, KURZHAAR_ADMIN_LISTEN,
                            KURZHAAR_ADMIN_METRICS_LISTEN)`;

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
  } else if (cmd === 'serve') {
    await start(loadConfig());
  } else {
    console.error(usage);
    process.exit(2);
  }
} catch (e) {
  if (e instanceof ConfigError || e instanceof MigrationError) {
    console.error(`kurzhaar-admin: ${e.message}`);
    process.exit(1);
  }
  // A driver error may quote the connection string; print only its message.
  console.error(`kurzhaar-admin: ${(e as Error).message}`);
  process.exit(1);
}
