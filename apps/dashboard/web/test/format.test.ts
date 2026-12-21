import assert from 'node:assert/strict';
import test from 'node:test';
import { labelIndexes, model, niceMax } from '../src/lib/chart-model.ts';
import { ago, change, formatDuration, formatNumber, formatPercent, formatUtc } from '../src/lib/format.ts';

test('numbers, shares and durations read well', () => {
  assert.equal(formatNumber(1234567), '1,234,567');
  assert.equal(formatPercent(0.4567), '45.7%');
  assert.equal(formatDuration(0), '0s');
  assert.equal(formatDuration(83_000), '1m 23s');
  assert.equal(formatUtc('2026-03-01T10:05:09.000Z'), '2026-03-01 10:05 UTC');
  assert.equal(ago('2026-03-01T10:00:00.000Z', Date.parse('2026-03-01T10:05:00.000Z')), '5 minutes ago');
});

// verifies: REQ-WEB-NC60.S2 (no events: the chart is flat at zero and the scale is sane)
test('an empty series gives a flat chart with a scale', () => {
  const m = model([{ time: '2026-03-01', views: 0, visitors: 0, customEvents: 0 }]);
  assert.equal(m.max, 4);
  assert.equal(m.bars[0]!.height, 0);
});

test('the scale is a round number above the data and labels are few', () => {
  assert.equal(niceMax(7), 10);
  assert.equal(niceMax(130), 200);
  assert.equal(niceMax(0), 4);
  assert.equal(labelIndexes(30).length <= 6, true);
  assert.deepEqual(labelIndexes(3), [0, 1, 2]);
});

// verifies: REQ-WEB-4BVA.S2 (a percentage for counts, points for a rate, new from zero, no change at zero)
test('a change is a percentage, points for a rate, new from zero and none at zero', () => {
  assert.deepEqual(change(120, 100, 'count'), { text: '+20.0%', direction: 'up' });
  assert.deepEqual(change(75, 100, 'count'), { text: '−25.0%', direction: 'down' });
  assert.deepEqual(change(5, 0, 'count'), { text: 'new', direction: 'new' });
  assert.deepEqual(change(0, 0, 'count'), { text: 'no change', direction: 'same' });
  assert.deepEqual(change(0, 10, 'count'), { text: '−100.0%', direction: 'down' });
  assert.deepEqual(change(0.55, 0.5, 'rate'), { text: '+5.0 points', direction: 'up' });
  assert.deepEqual(change(0.4, 0.5, 'rate'), { text: '−10.0 points', direction: 'down' });
  assert.deepEqual(change(0.5, 0.5, 'rate'), { text: 'no change', direction: 'same' });
});
