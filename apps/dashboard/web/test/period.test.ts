import assert from 'node:assert/strict';
import test from 'node:test';
import { checkRange, intervalFor, rangeFor, readSelection, writeSelection } from '../src/lib/period.ts';

const NOW = Date.UTC(2026, 2, 10, 23, 59, 59);

// verifies: REQ-WEB-NC60.S1 (a user chooses today, 7 days, 30 days or two dates)
test('the presets end today in UTC and the dates are checked as the API checks them', () => {
  assert.deepEqual(rangeFor('today', NOW), { from: '2026-03-10', to: '2026-03-10' });
  assert.deepEqual(rangeFor('7d', NOW), { from: '2026-03-04', to: '2026-03-10' });
  assert.deepEqual(rangeFor('30d', NOW), { from: '2026-02-09', to: '2026-03-10' });
  assert.equal(checkRange('2026-02-30', '2026-03-01').ok, false);
  assert.equal(checkRange('2026-03-05', '2026-03-01').ok, false);
  assert.equal(checkRange('2025-01-01', '2026-03-01').ok, false); // more than 400 days
  assert.equal(checkRange('2026-03-01', '2026-03-01').ok, true);
  assert.equal(checkRange('1969-12-31', '1970-01-01').ok, false);
});

test('a short period is by the hour and a longer one by the day', () => {
  assert.equal(intervalFor({ from: '2026-03-10', to: '2026-03-10' }), 'hour');
  assert.equal(intervalFor({ from: '2026-03-04', to: '2026-03-10' }), 'day');
});

test('the selection survives the address and falls back to 7 days', () => {
  const s = readSelection('?site=a&period=custom&from=2026-01-01&to=2026-01-31', NOW);
  assert.equal(writeSelection(s), '?site=a&period=custom&from=2026-01-01&to=2026-01-31');
  assert.equal(readSelection('?period=bogus', NOW).preset, '7d');
  assert.equal(writeSelection({ site: undefined, preset: '30d', from: '', to: '' }), '?period=30d');
});
