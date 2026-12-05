// The column tables of docs/data-model.md must match the SQL templates.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { SCHEMA_DIR, loadTargets } from '../src/render.ts';

const doc = readFileSync(join(SCHEMA_DIR, '..', 'docs', 'data-model.md'), 'utf8');

/** Columns of the table under the heading ### `name`, as "column type". */
function documented(name: string): string[] {
  const start = doc.indexOf(`### \`${name}\``);
  assert.notEqual(start, -1, `no section for ${name}`);
  const end = doc.indexOf('\n### ', start + 4);
  const section = doc.slice(start, end === -1 ? undefined : end);
  return [...section.matchAll(/^\| `(\w+)` \| `([^`]+)` \|/gm)].map((m) => `${m[1]} ${m[2]}`);
}

/** Columns of every table the templates create or extend, as "column type". */
function declared(): Map<string, string[]> {
  const targets = loadTargets();
  const names = new Set(Object.values(targets).flatMap((t) => t.templates));
  const tables = new Map<string, string[]>();
  const column = /^\s*(?:ADD COLUMN IF NOT EXISTS\s+)?(\w+)\s+([A-Z]\w*(?:\(.*?\))?)(?=\s+DEFAULT\b|\s*,|\s*;|\s*$)/;
  // `events` first: later templates add columns to it.
  for (const name of targets.api.templates.filter((n) => names.has(n))) {
    const sql = readFileSync(join(SCHEMA_DIR, 'templates', `${name}.sql`), 'utf8')
      .replace(/--.*$/gm, '')
      .replaceAll('{{uniq}}', 'uniqCombined64');
    for (const statement of sql.split(';')) {
      const m = /(?:CREATE TABLE IF NOT EXISTS|ALTER TABLE)\s+\{\{database\}\}\.(\w+)/.exec(statement);
      if (!m) continue;
      const create = statement.includes('CREATE TABLE');
      const body = create ? statement.slice(statement.indexOf('(', m.index) + 1, statement.lastIndexOf('\nENGINE')) : statement;
      const columns = tables.get(m[1]!) ?? [];
      for (const line of body.split('\n')) {
        if (/^\s*(INDEX|ALTER)\b/.test(line)) continue;
        const c = column.exec(line);
        if (c) columns.push(`${c[1]} ${c[2]}`);
      }
      tables.set(m[1]!, columns);
    }
  }
  return tables;
}

test('docs/data-model.md lists every column of every ClickHouse table with its type', () => {
  const tables = declared();
  assert.deepEqual([...tables.keys()].sort(), ['countries_daily', 'events', 'pages_daily', 'referrers_daily', 'traffic_hourly', 'visits']);
  for (const [name, columns] of tables) assert.deepEqual(documented(name), columns, name);
});
