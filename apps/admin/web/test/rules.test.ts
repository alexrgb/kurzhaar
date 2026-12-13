import assert from 'node:assert/strict';
import test from 'node:test';
import { keyState, parseExpiry, sectionsFor } from '../src/lib/rules.ts';

// verifies: REQ-WEB-GM5B.S3 (controls a role may not use are not offered)
test('a viewer is offered nothing, an admin no users, an owner everything', () => {
  assert.deepEqual(sectionsFor('viewer'), []);
  assert.deepEqual(sectionsFor('admin'), ['sites', 'api-keys']);
  assert.deepEqual(sectionsFor('owner'), ['sites', 'api-keys', 'users']);
});

test('a key is revoked, expired or active', () => {
  const now = Date.parse('2026-03-01T00:00:00Z');
  assert.equal(keyState({ revokedAt: '2026-01-01T00:00:00Z', expiresAt: null }, now), 'revoked');
  assert.equal(keyState({ revokedAt: null, expiresAt: '2026-02-01T00:00:00Z' }, now), 'expired');
  assert.equal(keyState({ revokedAt: null, expiresAt: null }, now), 'active');
});

test('an expiry is empty, in the future, or refused', () => {
  const now = Date.parse('2026-03-01T00:00:00Z');
  assert.equal(parseExpiry('', now), undefined);
  assert.equal(parseExpiry('2026-03-02T10:30', now), '2026-03-02T10:30:00.000Z');
  assert.equal(parseExpiry('2026-02-01T10:30', now), null);
  assert.equal(parseExpiry('soon', now), null);
});
