import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const css = readFileSync(new URL('../src/base.css', import.meta.url), 'utf8');
const phone = css.slice(css.indexOf('@media (max-width: 599px)'));

// verifies: REQ-WEB-9KX7.S2 (controls fit a finger)
test('on a narrow screen controls are at least 40 pixels tall with 16 pixel text', () => {
  assert.match(phone, /input, select, button \{[^}]*min-height: 40px[^}]*font-size: 16px/);
});

// verifies: REQ-WEB-9KX7.S3 (wide tables scroll inside the card)
test('on a narrow screen a card scrolls sideways by itself', () => {
  assert.match(phone, /\.card \{[^}]*overflow-x: auto/);
});

// verifies: REQ-WEB-9KX7.S4 (wide screens unchanged)
test('the phone rules apply only below 600 pixels', () => {
  assert.equal(css.indexOf('@media (max-width: 599px)'), css.lastIndexOf('@media (max-width: 599px)'));
  assert.ok(!css.slice(0, css.indexOf('@media (max-width: 599px)')).includes('min-height: 40px'));
});
