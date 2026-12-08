// spec: REQ-RELEASE-TY1R
// spec: REQ-RELEASE-XDHQ
// The rules of a platform release (ADR-WJV8, ADR-131K): the tag, the version in Cargo.toml,
// the CHANGELOG.md section, the image tags and the notes.

export interface Release {
  /** The version of the tag, `0.1.0` or `0.2.0-rc.1`. */
  version: string;
  /** The version without the release candidate suffix: the CHANGELOG.md section. */
  base: string;
  major: number;
  minor: number;
  prerelease: boolean;
}

const TAG = /^platform@(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(-rc\.([1-9]\d*))?$/;

export function parseTag(tag: string): Release {
  const m = TAG.exec(tag);
  if (!m) {
    throw new Error(`tag ${JSON.stringify(tag)} is not platform@X.Y.Z or platform@X.Y.Z-rc.N`);
  }
  const base = `${m[1]}.${m[2]}.${m[3]}`;
  return {
    version: m[4] ? `${base}${m[4]}` : base,
    base,
    major: Number(m[1]),
    minor: Number(m[2]),
    prerelease: m[4] !== undefined,
  };
}

/** The `version` of `[workspace.package]` in the root Cargo.toml. */
export function cargoVersion(cargoToml: string): string {
  let inSection = false;
  for (const raw of cargoToml.split('\n')) {
    const line = raw.trim();
    if (line.startsWith('[')) {
      inSection = line === '[workspace.package]';
      continue;
    }
    const m = inSection ? /^version\s*=\s*"([^"]*)"/.exec(line) : null;
    if (m) return m[1]!;
  }
  throw new Error('Cargo.toml has no version in [workspace.package]');
}

/** The body of the `## <version>` section, without its heading, or undefined. */
export function changelogSection(changelog: string, version: string): string | undefined {
  const lines = changelog.split('\n');
  const escaped = version.replaceAll('.', '\\.');
  const heading = new RegExp(`^## \\[?${escaped}\\]?(\\s|$)`);
  const start = lines.findIndex((l) => heading.test(l));
  if (start < 0) return undefined;
  let end = lines.findIndex((l, i) => i > start && /^## /.test(l));
  if (end < 0) end = lines.length;
  return lines.slice(start + 1, end).join('\n').trim();
}

/** What a section lacks: the "Operator action" heading, the compatibility table. */
export function sectionProblems(section: string): string[] {
  const lines = section.split('\n');
  const problems: string[] = [];
  const at = (name: RegExp) => lines.findIndex((l) => name.test(l.trim()));
  if (at(/^### Operator action$/i) < 0) {
    problems.push('no "### Operator action" heading (write "None." under it if there is nothing to do)');
  }
  const compat = at(/^### Compatibility$/i);
  if (compat < 0) {
    problems.push('no "### Compatibility" heading with the table of contract versions and the upgrade order');
  } else {
    let next = lines.findIndex((l, i) => i > compat && /^#{1,3} /.test(l));
    if (next < 0) next = lines.length;
    const table = lines.slice(compat + 1, next).filter((l) => l.trim().startsWith('|'));
    if (table.length < 3) problems.push('the "### Compatibility" section has no table');
  }
  return problems;
}

export interface Inputs {
  tag: string;
  cargoToml: string;
  changelog: string;
}

/** Every reason the tag cannot be released; empty when it can. */
export function check({ tag, cargoToml, changelog }: Inputs): string[] {
  let release: Release;
  try {
    release = parseTag(tag);
  } catch (e) {
    return [(e as Error).message];
  }
  const problems: string[] = [];
  const cargo = cargoVersion(cargoToml);
  if (cargo !== release.version) {
    problems.push(`Cargo.toml has version ${cargo}, the tag says ${release.version}`);
  }
  const section = changelogSection(changelog, release.base);
  if (section === undefined) {
    problems.push(`CHANGELOG.md has no "## ${release.base}" section`);
  } else {
    problems.push(...sectionProblems(section).map((p) => `CHANGELOG.md ## ${release.base}: ${p}`));
  }
  return problems;
}

/** The image tags of a release: the version, and for a stable release the moving tags. */
export function imageTags(release: Release): string[] {
  if (release.prerelease) return [release.version];
  const tags = [release.version, `${release.major}.${release.minor}`];
  if (release.major >= 1) tags.push(`${release.major}`);
  tags.push('latest');
  return tags;
}

export interface Image {
  name: string;
  title: string;
  dockerfile: string;
  build_args: Record<string, string>;
  smoke: string[];
  prints_version: boolean;
}

/** Reads deploy/images.json and refuses anything the workflows could not use. */
export function parseImages(json: string): Image[] {
  const value: unknown = JSON.parse(json);
  if (!Array.isArray(value) || value.length === 0) throw new Error('images.json must be a non-empty array');
  const seen = new Set<string>();
  return value.map((v: unknown, i) => {
    const o = v as Partial<Image>;
    const where = `images.json[${i}]`;
    if (typeof o.name !== 'string' || !/^kurzhaar-[a-z0-9-]+$/.test(o.name)) {
      throw new Error(`${where}: name must be kurzhaar-<lowercase name>`);
    }
    if (seen.has(o.name)) throw new Error(`${where}: ${o.name} is listed twice`);
    seen.add(o.name);
    if (typeof o.title !== 'string' || o.title === '') throw new Error(`${where}: title is required`);
    if (typeof o.dockerfile !== 'string' || !o.dockerfile.startsWith('deploy/docker/')) {
      throw new Error(`${where}: dockerfile must be under deploy/docker/`);
    }
    const args = o.build_args ?? {};
    if (typeof args !== 'object' || Object.values(args).some((a) => typeof a !== 'string')) {
      throw new Error(`${where}: build_args must map names to strings`);
    }
    if (!Array.isArray(o.smoke) || o.smoke.length === 0 || o.smoke.some((s) => typeof s !== 'string')) {
      throw new Error(`${where}: smoke must be a non-empty list of arguments`);
    }
    if (typeof o.prints_version !== 'boolean') throw new Error(`${where}: prints_version must be true or false`);
    return { name: o.name, title: o.title, dockerfile: o.dockerfile, build_args: args, smoke: o.smoke, prints_version: o.prints_version };
  });
}

export interface Published {
  name: string;
  digest: string;
}

/** The GitHub Release text: the changelog section, then every image with its digest. */
export function releaseNotes(section: string, release: Release, registry: string, repo: string, images: Published[]): string {
  const rows = images.map((i) => {
    if (!/^sha256:[0-9a-f]{64}$/.test(i.digest)) throw new Error(`${i.name}: digest ${JSON.stringify(i.digest)} is not sha256`);
    return `| \`${registry}/${i.name}:${release.version}\` | \`${i.digest}\` |`;
  });
  const first = images[0]?.name ?? 'kurzhaar-collector';
  return [
    section,
    '',
    '### Images',
    '',
    `Every image is built for \`linux/amd64\` and \`linux/arm64\`. Pin the version or the digest; ${
      release.prerelease ? 'a release candidate moves no other tag.' : `\`${release.major}.${release.minor}\` and \`latest\` move with each release.`
    }`,
    '',
    '| Image | Digest |',
    '| --- | --- |',
    ...rows,
    '',
    'Check where an image was built:',
    '',
    '```bash',
    `gh attestation verify oci://${registry}/${first}:${release.version} --repo ${repo}`,
    '```',
    '',
  ].join('\n');
}
