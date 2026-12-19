import assert from 'node:assert/strict';
import test from 'node:test';
import { keyState, parseExpiry, passwordProblem, sectionsFor } from '../src/lib/rules.ts';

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

// verifies: REQ-WEB-4A00.S3 (a short password, two different new passwords or an unchanged one are refused before anything is sent)
test('a new password is checked before it is sent', () => {
  assert.match(passwordProblem('old-password-1', 'short', 'short')!, /at least 12/);
  assert.match(passwordProblem('old-password-1', 'a-long-new-password', 'a-long-new-passwore')!, /differ/);
  assert.match(passwordProblem('same-password-123', 'same-password-123', 'same-password-123')!, /differ from the current/);
  assert.equal(passwordProblem('old-password-1', 'a-long-new-password', 'a-long-new-password'), undefined);
});
