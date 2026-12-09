// The committed OpenAPI document must be what the service generates (REQ-ADMIN-1D0D).
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { buildDocument, drift, render } from '../src/openapi.ts';

const COMMITTED = join(dirname(fileURLToPath(import.meta.url)), '..', '..', '..', '..', '..', 'contracts', 'openapi', 'admin-api.json');

// verifies: REQ-ADMIN-1D0D.S1 (the committed document equals the generated one, or the test names the difference)
test('the committed contract is the generated one', async () => {
  const generated = await buildDocument();
  const committed = JSON.parse(readFileSync(COMMITTED, 'utf8'));
  const diff = drift(committed, generated);
  assert.deepEqual(diff, [], `contracts/openapi/admin-api.json is stale; run \`pnpm --filter @kurzhaar/admin-api openapi\`:\n${diff.join('\n')}`);
  assert.equal(readFileSync(COMMITTED, 'utf8'), render(generated));
});

// verifies: REQ-ADMIN-1D0D.S1 (an endpoint added without regenerating is named)
test('a missing endpoint is named', async () => {
  const generated = await buildDocument();
  const committed = structuredClone(generated);
  delete committed.paths['/admin/v1/api-keys/{id}'];
  committed.paths['/admin/v1/sites']!.post!.summary = 'edited';
  assert.deepEqual(drift(committed, generated), [
    'added, not in the committed document: DELETE /admin/v1/api-keys/{id}',
    'changed: POST /admin/v1/sites',
  ]);
});

test('every call outside sign-in needs a session, and every change the CSRF header', async () => {
  const doc = await buildDocument();
  assert.ok(Object.keys(doc.paths).length > 0);
  for (const [path, item] of Object.entries(doc.paths)) {
    for (const [method, op] of Object.entries(item) as [string, { security?: unknown[]; parameters?: { name: string; in: string; required?: boolean }[] }][]) {
      const where = `${method.toUpperCase()} ${path}`;
      if (!path.startsWith('/admin/v1/auth/')) assert.deepEqual(op.security, [{ session: [] }], where);
      if (method !== 'get') {
        assert.ok(op.parameters?.some((p) => p.in === 'header' && p.name === 'X-Kurzhaar-CSRF' && p.required), where);
      }
    }
  }
});
