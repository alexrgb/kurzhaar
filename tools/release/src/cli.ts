#!/usr/bin/env node
// spec: REQ-RELEASE-TY1R
// Used by .github/workflows/release.yml and ci.yml; run from the repository root.
import { appendFileSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { changelogSection, check, imageTags, parseImages, parseTag, releaseNotes } from './release.ts';

const usage = `usage:
  release images                                  print deploy/images.json as one line of JSON
  release check <tag>                             refuse a tag that Cargo.toml or CHANGELOG.md do not match
  release notes <tag> <registry> <repo> <dir>     print the notes; <dir> holds one file per image with its digest`;

const read = (path: string) => readFileSync(path, 'utf8');

/** Writes `name=value` lines for later steps when running in GitHub Actions. */
function output(values: Record<string, string>) {
  const lines = Object.entries(values).map(([k, v]) => `${k}=${v}`);
  for (const line of lines) console.log(line);
  const file = process.env.GITHUB_OUTPUT;
  if (file) appendFileSync(file, lines.join('\n') + '\n');
}

const [cmd, ...args] = process.argv.slice(2);

if (cmd === 'images') {
  console.log(JSON.stringify(parseImages(read('deploy/images.json'))));
} else if (cmd === 'check' && args.length === 1) {
  const tag = args[0]!;
  const problems = check({ tag, cargoToml: read('Cargo.toml'), changelog: read('CHANGELOG.md') });
  if (problems.length > 0) {
    for (const p of problems) console.error(`::error::${p}`);
    process.exit(1);
  }
  const release = parseTag(tag);
  output({
    version: release.version,
    prerelease: String(release.prerelease),
    tags: imageTags(release).join(' '),
  });
} else if (cmd === 'notes' && args.length === 4) {
  const [tag, registry, repo, dir] = args as [string, string, string, string];
  const release = parseTag(tag);
  const section = changelogSection(read('CHANGELOG.md'), release.base);
  if (section === undefined) throw new Error(`CHANGELOG.md has no "## ${release.base}" section`);
  const order = parseImages(read('deploy/images.json')).map((i) => i.name);
  const found = readdirSync(dir);
  const missing = order.filter((n) => !found.includes(n));
  if (missing.length > 0) throw new Error(`no digest for ${missing.join(', ')}`);
  const images = order.map((name) => ({ name, digest: read(join(dir, name)).trim() }));
  process.stdout.write(releaseNotes(section, release, registry, repo, images));
} else {
  console.error(usage);
  process.exit(2);
}
