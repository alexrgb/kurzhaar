// spec: REQ-ADMIN-91Y8
// Applies the numbered SQL files in migrations/ in order, each in its own transaction,
// and records each with a checksum in admin_schema_migrations (ADR-5F8M).
import { createHash } from 'node:crypto';
import { readdirSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import type pg from 'pg';

export const MIGRATIONS_DIR = join(dirname(fileURLToPath(import.meta.url)), '..', 'migrations');

/** Any number of the advisory lock space; the same in every run, so two runs wait for each other. */
const LOCK = 0x6b7a_6164; // "kzad"

export interface Migration {
  name: string;
  sql: string;
  checksum: string;
}

export interface MigrateResult {
  applied: string[];
  skipped: string[];
}

export class MigrationError extends Error {}

/** Reads `NNNN_name.sql` files, sorted by name. */
export function loadMigrations(dir: string = MIGRATIONS_DIR): Migration[] {
  return readdirSync(dir)
    .filter((f) => f.endsWith('.sql'))
    .sort()
    .map((name) => {
      if (!/^\d{4}_[a-z0-9_]+\.sql$/.test(name)) throw new MigrationError(`bad migration file name: ${name}`);
      const sql = readFileSync(join(dir, name), 'utf8');
      return { name, sql, checksum: createHash('sha256').update(sql).digest('hex') };
    });
}

/** Applies what is missing. Stops before applying anything when a recorded file changed or vanished. */
export async function migrate(client: pg.ClientBase, migrations: Migration[] = loadMigrations()): Promise<MigrateResult> {
  await client.query('SELECT pg_advisory_lock($1)', [LOCK]);
  try {
    await client.query(`CREATE TABLE IF NOT EXISTS admin_schema_migrations (
      name text PRIMARY KEY,
      checksum text NOT NULL,
      applied_at timestamptz NOT NULL DEFAULT now())`);
    const { rows } = await client.query<{ name: string; checksum: string }>(
      'SELECT name, checksum FROM admin_schema_migrations ORDER BY name',
    );
    const files = new Map(migrations.map((m) => [m.name, m]));
    for (const r of rows) {
      const m = files.get(r.name);
      if (!m) throw new MigrationError(`applied migration ${r.name} is missing from the migrations folder`);
      if (m.checksum !== r.checksum) throw new MigrationError(`applied migration ${r.name} has changed since it was applied`);
    }
    const done = new Set(rows.map((r) => r.name));
    const result: MigrateResult = { applied: [], skipped: [] };
    for (const m of migrations) {
      if (done.has(m.name)) {
        result.skipped.push(m.name);
        continue;
      }
      await client.query('BEGIN');
      try {
        await client.query(m.sql);
        await client.query('INSERT INTO admin_schema_migrations (name, checksum) VALUES ($1, $2)', [m.name, m.checksum]);
        await client.query('COMMIT');
      } catch (e) {
        await client.query('ROLLBACK');
        throw new MigrationError(`migration ${m.name} failed: ${(e as Error).message}`);
      }
      result.applied.push(m.name);
    }
    return result;
  } finally {
    await client.query('SELECT pg_advisory_unlock($1)', [LOCK]);
  }
}
