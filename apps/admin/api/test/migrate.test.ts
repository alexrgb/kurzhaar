import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { loadMigrations, migrate, MigrationError } from '../src/migrate.ts';
import { connect, createDb, skip } from './db.ts';

function folder(files: Record<string, string>): string {
  const dir = mkdtempSync(join(tmpdir(), 'kz-migrations-'));
  for (const [name, sql] of Object.entries(files)) writeFileSync(join(dir, name), sql);
  return dir;
}

test('migration file names are numbered and checked', () => {
  assert.ok(loadMigrations().length > 0);
  assert.throws(() => loadMigrations(folder({ 'initial.sql': 'SELECT 1' })), MigrationError);
});

// verifies: REQ-ADMIN-91Y8.S1, REQ-ADMIN-91Y8.S2
test('a fresh database gets every migration once', { skip }, async () => {
  const db = await createDb();
  try {
    const c = await connect(db.migrateUrl);
    const first = await migrate(c);
    const all = loadMigrations();
    assert.deepEqual(first.applied, all.map((m) => m.name));
    const { rows } = await c.query('SELECT name, checksum FROM admin_schema_migrations ORDER BY name');
    assert.deepEqual(rows, all.map((m) => ({ name: m.name, checksum: m.checksum })));
    const second = await migrate(c);
    assert.deepEqual(second, { applied: [], skipped: all.map((m) => m.name) });
    await c.end();
  } finally {
    await db.drop();
  }
});

// verifies: REQ-ADMIN-91Y8.S3
test('a changed applied file stops the run before anything is applied', { skip }, async () => {
  const db = await createDb();
  try {
    const c = await connect(db.migrateUrl);
    await migrate(c, loadMigrations(folder({ '0001_a.sql': 'CREATE TABLE a (x int)' })));
    const changed = loadMigrations(folder({ '0001_a.sql': 'CREATE TABLE a (x bigint)', '0002_b.sql': 'CREATE TABLE b (x int)' }));
    await assert.rejects(migrate(c, changed), /0001_a\.sql has changed/);
    const { rows } = await c.query("SELECT to_regclass('b') AS b");
    assert.equal(rows[0].b, null);
    await c.end();
  } finally {
    await db.drop();
  }
});

// verifies: REQ-ADMIN-91Y8.S4
test('a failing migration is rolled back and not recorded', { skip }, async () => {
  const db = await createDb();
  try {
    const c = await connect(db.migrateUrl);
    const dir = folder({ '0001_a.sql': 'CREATE TABLE a (x int)', '0002_b.sql': 'CREATE TABLE b (x int); SELECT no_such_function()' });
    await assert.rejects(migrate(c, loadMigrations(dir)), /migration 0002_b\.sql failed/);
    const { rows } = await c.query("SELECT to_regclass('a') AS a, to_regclass('b') AS b");
    assert.equal(rows[0].a, 'a');
    assert.equal(rows[0].b, null);
    const names = await c.query('SELECT name FROM admin_schema_migrations');
    assert.deepEqual(names.rows, [{ name: '0001_a.sql' }]);
    await c.end();
  } finally {
    await db.drop();
  }
});

// verifies: REQ-ADMIN-91Y8.S5
test('the service role cannot change the schema or create roles', { skip }, async () => {
  const db = await createDb();
  try {
    const m = await connect(db.migrateUrl);
    await migrate(m);
    await m.end();
    const app = await db.login('kurzhaar_admin_app');
    for (const sql of [
      'CREATE TABLE x (y int)',
      'ALTER TABLE sites ADD COLUMN y int',
      'DROP VIEW collector_salts',
      'CREATE ROLE kz_should_not_exist',
      'CREATE SCHEMA kz_should_not_exist',
    ]) {
      await assert.rejects(app.query(sql), /permission denied|must be owner/, sql);
    }
  } finally {
    await db.drop();
  }
});
