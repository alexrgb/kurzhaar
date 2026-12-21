import assert from 'node:assert/strict';
import test from 'node:test';
import { checkRange, intervalFor, previousRange, rangeFor, readSelection, writeSelection } from '../src/lib/period.ts';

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
  assert.equal(writeSelection({ site: undefined, preset: '30d', from: '', to: '', compare: false }), '?period=30d');
});

// verifies: REQ-WEB-4BVA.S1 (the previous period has the same length and ends the day before)
test('the previous period has the same length and ends the day before', () => {
  assert.deepEqual(previousRange({ from: '2026-03-10', to: '2026-03-10' }), { from: '2026-03-09', to: '2026-03-09' });
  assert.deepEqual(previousRange(rangeFor('7d', NOW)), { from: '2026-02-25', to: '2026-03-03' });
  assert.deepEqual(previousRange({ from: '2026-03-01', to: '2026-03-31' }), { from: '2026-01-29', to: '2026-02-28' });
  assert.deepEqual(previousRange({ from: '2024-03-01', to: '2024-03-01' }), { from: '2024-02-29', to: '2024-02-29' });
});

// verifies: REQ-WEB-4BVA.S3 (a previous period before 1970 is unavailable)
test('a previous period before 1970 is unavailable', () => {
  assert.equal(previousRange({ from: '1970-01-02', to: '1970-01-10' }), undefined);
  assert.deepEqual(previousRange({ from: '1970-01-02', to: '1970-01-02' }), { from: '1970-01-01', to: '1970-01-01' });
});

// verifies: REQ-WEB-4BVA.S4 (the choice is kept in the address; off leaves no trace)
test('the comparison is kept in the address only when on', () => {
  const on = readSelection('?site=a&period=30d&compare=1', NOW);
  assert.equal(on.compare, true);
  assert.equal(writeSelection(on), '?site=a&period=30d&compare=1');
  const off = readSelection('?site=a&period=30d', NOW);
  assert.equal(off.compare, false);
  assert.equal(writeSelection(off), '?site=a&period=30d');
});
