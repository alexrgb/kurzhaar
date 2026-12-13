// The committed OpenAPI document must be what the service generates (REQ-DASHBOARD-KMCX).
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { buildDocument, drift, render } from '../src/openapi.ts';
import { ROOT } from './support.ts';

const COMMITTED = join(ROOT, 'contracts', 'openapi', 'dashboard-api.json');

// verifies: REQ-DASHBOARD-KMCX.S1 (a stale document fails the test and names the difference)
test('the committed contract is the generated one', async () => {
  const generated = await buildDocument();
  const committed = JSON.parse(readFileSync(COMMITTED, 'utf8'));
  const diff = drift(committed, generated);
  assert.deepEqual(diff, [], `contracts/openapi/dashboard-api.json is stale; run \`pnpm --filter @kurzhaar/dashboard-api openapi\`:\n${diff.join('\n')}`);
  assert.equal(readFileSync(COMMITTED, 'utf8'), render(generated));
});

test('a missing endpoint is named', async () => {
  const generated = await buildDocument();
  const committed = structuredClone(generated);
  delete committed.paths['/dashboard/v1/sites/{site}/freshness'];
  assert.deepEqual(drift(committed, generated), ['added, not in the committed document: GET /dashboard/v1/sites/{site}/freshness']);
});

test('every operation reads, and needs a session', async () => {
  const doc = await buildDocument();
  assert.ok(Object.keys(doc.paths).length >= 9);
  for (const [path, item] of Object.entries(doc.paths)) {
    assert.deepEqual(Object.keys(item), ['get'], path);
    assert.deepEqual((item as any).get.security, [{ session: [] }], path);
  }
});
