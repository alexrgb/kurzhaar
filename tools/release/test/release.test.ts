import test from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { cargoVersion, changelogSection, check, imageTags, parseImages, parseTag, releaseNotes } from '../src/release.ts';

const root = fileURLToPath(new URL('../../../', import.meta.url));

const cargo = (v: string) => `[workspace]\nmembers = ["crates/*"]\n\n[workspace.package]\nedition = "2021"\nversion = "${v}"\n`;

const section = (v: string, body = COMPLETE) => `# Changelog\n\n## ${v} - 2026-12-10\n\n${body}\n\n## 0.0.1\n\nOld.\n`;

const COMPLETE = `### Added

- The first release.

### Operator action

None.

### Compatibility

| Contract | Version |
| --- | --- |
| Wire revision accepted | 1.0 to 1.2 |

Upgrade order: schema, consumer, collector.`;

// verifies: REQ-RELEASE-TY1R.S3 (a tag that differs from the workspace version is refused before any build)
test('a version that differs from Cargo.toml is refused', () => {
  const problems = check({ tag: 'platform@0.1.0', cargoToml: cargo('0.0.0'), changelog: section('0.1.0') });
  assert.deepEqual(problems, ['Cargo.toml has version 0.0.0, the tag says 0.1.0']);
});

test('a matching tag, Cargo.toml and changelog pass', () => {
  assert.deepEqual(check({ tag: 'platform@0.1.0', cargoToml: cargo('0.1.0'), changelog: section('0.1.0') }), []);
});

test('a release candidate needs the candidate version in Cargo.toml and uses the section of its final version', () => {
  assert.deepEqual(check({ tag: 'platform@0.2.0-rc.1', cargoToml: cargo('0.2.0-rc.1'), changelog: section('0.2.0') }), []);
  assert.equal(check({ tag: 'platform@0.2.0-rc.1', cargoToml: cargo('0.2.0'), changelog: section('0.2.0') }).length, 1);
});

test('malformed tags are refused', () => {
  for (const tag of ['v0.1.0', '0.1.0', 'platform@0.1', 'platform@01.0.0', 'platform@0.1.0-beta.1', 'platform@0.1.0-rc.0', 'tracker@0.1.0']) {
    const problems = check({ tag, cargoToml: cargo('0.1.0'), changelog: section('0.1.0') });
    assert.equal(problems.length, 1, tag);
    assert.match(problems[0]!, /is not platform@X\.Y\.Z/);
  }
});

// verifies: REQ-RELEASE-TY1R.S4 (a missing section, "Operator action" heading or compatibility table is refused)
test('an incomplete changelog is refused', () => {
  const ok = cargo('0.1.0');
  assert.deepEqual(check({ tag: 'platform@0.1.0', cargoToml: ok, changelog: section('0.0.9') }), [
    'CHANGELOG.md has no "## 0.1.0" section',
  ]);
  const noAction = COMPLETE.replace('### Operator action\n\nNone.\n\n', '');
  assert.match(check({ tag: 'platform@0.1.0', cargoToml: ok, changelog: section('0.1.0', noAction) })[0]!, /Operator action/);
  const noTable = COMPLETE.replace(/\| [^\n]*\n/g, '');
  assert.match(check({ tag: 'platform@0.1.0', cargoToml: ok, changelog: section('0.1.0', noTable) })[0]!, /has no table/);
  const noCompat = COMPLETE.slice(0, COMPLETE.indexOf('### Compatibility'));
  assert.match(check({ tag: 'platform@0.1.0', cargoToml: ok, changelog: section('0.1.0', noCompat) })[0]!, /Compatibility/);
});

test('the section ends at the next version and does not borrow its headings', () => {
  const changelog = `## 0.2.0\n\n### Added\n\n- x\n\n## 0.1.0\n\n${COMPLETE}\n`;
  assert.equal(check({ tag: 'platform@0.2.0', cargoToml: cargo('0.2.0'), changelog }).length, 2);
  assert.equal(changelogSection(changelog, '0.2.0'), '### Added\n\n- x');
  assert.equal(changelogSection('## 0.10.0\n\nx\n', '0.1.0'), undefined);
});

test('the version is read from [workspace.package] only', () => {
  assert.equal(cargoVersion('[package]\nversion = "9.9.9"\n\n[workspace.package]\nversion = "0.3.1"\n'), '0.3.1');
  assert.throws(() => cargoVersion('[package]\nversion = "9.9.9"\n'));
});

test('a stable release moves the minor tag and latest, a candidate moves nothing', () => {
  assert.deepEqual(imageTags(parseTag('platform@0.1.0')), ['0.1.0', '0.1', 'latest']);
  assert.deepEqual(imageTags(parseTag('platform@1.4.2')), ['1.4.2', '1.4', '1', 'latest']);
  assert.deepEqual(imageTags(parseTag('platform@0.2.0-rc.3')), ['0.2.0-rc.3']);
});

test('the notes are the section followed by every image and its digest', () => {
  const digest = `sha256:${'a'.repeat(64)}`;
  const notes = releaseNotes('### Added\n\n- x', parseTag('platform@0.1.0'), 'ghcr.io/alexrgb', 'alexrgb/kurzhaar', [
    { name: 'kurzhaar-collector', digest },
  ]);
  assert.ok(notes.startsWith('### Added\n\n- x\n'));
  assert.ok(notes.includes(`| \`ghcr.io/alexrgb/kurzhaar-collector:0.1.0\` | \`${digest}\` |`));
  assert.ok(notes.includes('gh attestation verify oci://ghcr.io/alexrgb/kurzhaar-collector:0.1.0 --repo alexrgb/kurzhaar'));
  assert.throws(() => releaseNotes('', parseTag('platform@0.1.0'), 'r', 'o/r', [{ name: 'x', digest: 'latest' }]));
});

// verifies: REQ-RELEASE-XDHQ.S4 (one list feeds both workflows, and every entry in it can be built)
test('deploy/images.json is valid and both workflows read it', () => {
  const images = parseImages(readFileSync(`${root}deploy/images.json`, 'utf8'));
  assert.deepEqual(images.map((i) => i.name), ['kurzhaar-collector', 'kurzhaar-consumer', 'kurzhaar-erase', 'kurzhaar-schema', 'kurzhaar-admin', 'kurzhaar-public-api', 'kurzhaar-web', 'kurzhaar-dashboard-api']);
  for (const i of images) assert.ok(existsSync(`${root}${i.dockerfile}`), i.dockerfile);
  for (const wf of ['ci.yml', 'release.yml']) {
    const text = readFileSync(`${root}.github/workflows/${wf}`, 'utf8');
    assert.ok(text.includes('tools/release/src/cli.ts images'), `${wf} reads the list through the release tool`);
    assert.ok(!/kurzhaar-(collector|consumer|erase|schema|admin|public-api)\b/.test(text), `${wf} names no image itself`);
  }
});

// verifies: REQ-RELEASE-TY1R.S8 (whatever compose pulls by KURZHAAR_VERSION is released)
test('every Kurzhaar image compose names is released', () => {
  const released = parseImages(readFileSync(`${root}deploy/images.json`, 'utf8')).map((i) => i.name);
  const compose = readFileSync(`${root}deploy/compose/docker-compose.yml`, 'utf8');
  const named = [...compose.matchAll(/image: ghcr\.io\/alexrgb\/([a-z0-9-]+):\$\{KURZHAAR_VERSION/g)].map((m) => m[1]!);
  assert.ok(named.includes('kurzhaar-admin'));
  for (const name of named) assert.ok(released.includes(name), `${name} is not in deploy/images.json`);
});

test('an unusable image list is refused', () => {
  const good = { name: 'kurzhaar-x', title: 'X', dockerfile: 'deploy/docker/x', build_args: {}, smoke: ['--version'], prints_version: true };
  assert.throws(() => parseImages('[]'));
  assert.throws(() => parseImages(JSON.stringify([good, good])), /twice/);
  assert.throws(() => parseImages(JSON.stringify([{ ...good, name: 'Other' }])), /name/);
  assert.throws(() => parseImages(JSON.stringify([{ ...good, dockerfile: '/etc/x' }])), /dockerfile/);
  assert.throws(() => parseImages(JSON.stringify([{ ...good, smoke: [] }])), /smoke/);
});
