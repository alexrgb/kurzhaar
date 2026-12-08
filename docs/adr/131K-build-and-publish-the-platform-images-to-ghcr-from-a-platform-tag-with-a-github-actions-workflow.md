---
id: ADR-131K
type: adr
status: proposed
links:
  refines:
    - ADR-WJV8
---
# ADR-131K: Build and publish the platform images to GHCR from a platform tag with a GitHub Actions workflow

## In plain words

When a maintainer decides a version is ready, they write its notes in `CHANGELOG.md`, set the version number, merge that, and push one tag such as `platform@0.1.0`. GitHub then builds every Kurzhaar server image for both ordinary servers (Intel/AMD) and ARM machines (Raspberry Pi, Apple Silicon, Graviton), checks that each one starts, puts them on GitHub's free image registry as `ghcr.io/alexrgb/kurzhaar-collector:0.1.0` and so on, and publishes a GitHub Release whose text is the changelog entry plus the exact image fingerprints. An operator then upgrades by changing one number. Separately, every pull request now builds every image, so a broken Dockerfile is caught before it is merged rather than on release day. No secret has to be stored anywhere: GitHub's own short-lived token is enough.

## Context

ADR-WJV8 fixed the versioning rules (one platform version, the tag `platform@X.Y.Z`, `CHANGELOG.md` with an "Operator action" heading, a compatibility table and upgrade order in every release) and said the release workflow is built when the first service image exists. That moment has come: the collector, the consumer and `kurzhaar-erase` are real binaries, and the schema migration tool has an image.

Today:

- `deploy/docker/rust.Dockerfile` builds any binary of the Cargo workspace from `PACKAGE` and `BIN` build arguments. Compose builds it for the consumer only. **CI has never built it**, nor any image of the collector or `kurzhaar-erase`; only the schema image is built, in the Compose job.
- `deploy/docker/schema.Dockerfile` builds the Node migration tool; CI builds it on every change.
- `services/mcp`, `services/public-api` and `services/stream` are three-line placeholders, and `apps/admin` and `apps/dashboard` hold only READMEs. They have nothing to ship.
- There is no `CHANGELOG.md` yet, the workspace version is `0.0.0`, and nothing has been released.
- The repository is public on GitHub, so GitHub-hosted runners, including the ARM runners, and the GitHub Container Registry (GHCR) cost nothing.

## Decision

**Trigger and tag.**

- The workflow `.github/workflows/release.yml` runs on a pushed tag that matches `platform@*`, and on nothing else. Tags follow ADR-WJV8: `platform@X.Y.Z`, plus pre-releases `platform@X.Y.Z-rc.N` for release candidates. Any other shape fails the first job.
- Before anything is built, a check job refuses the release when: the tag is not semantic, the tagged commit is not on `main` (the tag must point at a merged commit), the workspace `version` in `Cargo.toml` differs from the tag's version, `CHANGELOG.md` has no `## X.Y.Z` section, or that section lacks the "Operator action" heading or the compatibility table (REQ-RELEASE-KDXJ, REQ-RELEASE-2JGH). A release with nothing for operators to do still carries the heading with "None". Failing here means no image was pushed, so a bad tag leaves nothing half-published.
- A release is prepared in an ordinary pull request (version bump in `Cargo.toml` and `Cargo.lock`, the changelog section), merged after review, and the tag is pushed on the merge commit. The tag itself is the only manual step. The repository should get a tag ruleset that lets only maintainers create `platform@*` tags; that is a setting, not code.

**Registry and image names.**

- Images go to GHCR under the repository owner: `ghcr.io/alexrgb/kurzhaar-<name>`. The workflow logs in with the job's own `GITHUB_TOKEN` (permission `packages: write`); no personal token or other secret is stored. The owner is read from the repository at run time, so a fork releases to its own namespace.
- The images of this decision:

  | Image | Built from | What it is |
  | --- | --- | --- |
  | `kurzhaar-collector` | `rust.Dockerfile`, `kurzhaar-collector` / `collector` | the ingestion service |
  | `kurzhaar-consumer` | `rust.Dockerfile`, `kurzhaar-consumer` / `consumer` | one binary for every sink |
  | `kurzhaar-erase` | `rust.Dockerfile`, `kurzhaar-erasure` / `kurzhaar-erase` | the operator's deletion command (ADR-HKV7) |
  | `kurzhaar-schema` | `schema.Dockerfile` | the migration tool (ADR-M898) |

- The list lives in one file, `deploy/images.json` (name, Dockerfile, build arguments, smoke command), read by both the release workflow and the CI check, so the two cannot drift. A service joins the list in the pull request that makes it real (public API, MCP, stream, admin, dashboard); placeholders are never published, because an image that does nothing would look like a working release.

**Image tags.**

- Every image of a release gets the full version, `0.1.0`. A stable release also moves the minor tag `0.1` and `latest`; from 1.0 on it also moves the major tag `1`. A release candidate gets only its own tag (`0.2.0-rc.1`) and never moves `latest` or a minor tag.
- The tags carry no `v` and no `platform@` prefix: image tags are versions, the git tag is the release name.
- Moving tags are for trying things out. The documentation tells operators to pin the full version, or the digest, which the release notes list.
- Images are labelled with the OCI annotations for source, revision, version, licence (`MIT`) and title.

**Architectures.**

- Every image is built for `linux/amd64` and `linux/arm64`. Each architecture builds on a native GitHub runner (`ubuntu-24.04` and `ubuntu-24.04-arm`), pushes by digest only, and a final job joins the two digests into one multi-architecture tag with `docker buildx imagetools create`. Emulation (QEMU) is not used: compiling the Rust workspace under emulation takes many times longer and has failed on large crates elsewhere.
- Other architectures (`arm/v7`, `riscv64`) are out of scope until someone asks; adding one is a new row in the runner matrix.

**Checks before publishing.**

- Each architecture's image is started once before its digest is pushed, with the smoke command from `deploy/images.json`: `--version` for the three Rust binaries (each prints the workspace version and exits 0; the collector and consumer get that flag in the implementation, `kurzhaar-erase` gets it next to `--help`), and `render raw` for the schema image, which prints the SQL without a database and so proves the templates are in the image. The Rust smoke step also compares the printed version with the tag.
- The images are tagged with the version only after both architectures of every image built and passed. If one image fails, the run fails and no version tag of that release is pushed; digests already pushed without a tag are harmless and are cleaned by GHCR's retention.

**Provenance.**

- Each image is built with BuildKit's SBOM and provenance attestations (`--sbom=true --provenance=mode=max`), and the workflow adds a GitHub artifact attestation (`actions/attest-build-provenance`, keyless, signed through GitHub's OIDC token, permission `id-token: write`). Anyone can check that an image came from this repository's workflow with `gh attestation verify oci://ghcr.io/alexrgb/kurzhaar-collector:0.1.0 --repo alexrgb/kurzhaar`. No signing key exists to lose or leak.
- Third-party actions in the release workflow are pinned to a full commit hash, because this workflow can write packages and releases; Dependabot keeps the hashes current.

**Release notes.**

- After the images are published, the workflow creates the GitHub Release for the tag. Its text is the `## X.Y.Z` section of `CHANGELOG.md` (Added, Changed, Fixed, Operator action, the compatibility table and upgrade order, all written by hand in the release pull request), followed by a generated table of every image with its version tag and digest, and the `gh attestation verify` line. A release candidate is marked as a pre-release.
- Generated notes from commit titles are not used: they list what changed for developers, while operators need what to do.
- Running the workflow again for the same tag rebuilds and re-pushes the same tags from the same commit, and updates the notes of the existing Release; it never creates a second Release. A tag moved to another commit is not supported: release a new version instead.

**CI builds every image on every change.**

- A new CI job, "Images (build and smoke)", runs on every pull request and every push to `main`. It reads `deploy/images.json`, builds every image for `linux/amd64` with the GitHub Actions layer cache, and runs its smoke command. It pushes nothing and needs no write permission. It replaces the schema image build in the Compose job. arm64 builds only on release, to keep the pull request check fast; the arm64 runner is the same OS, so the difference is small, and a release candidate tag tests it for real before a stable release.
- The job becomes the seventh required check on `main`, so that no change merges with an image that does not build. Changing the required checks is a repository setting, made once the job has passed on `main`.

**Compose.**

- The consumer and schema services in `deploy/compose/docker-compose.yml` name the published images, `ghcr.io/alexrgb/kurzhaar-consumer:${KURZHAAR_VERSION:-dev}` and `ghcr.io/alexrgb/kurzhaar-schema:${KURZHAAR_VERSION:-dev}`, and keep their `build:` sections. With `KURZHAAR_VERSION=0.1.0` compose pulls the release; with the default `dev`, which is never published, it builds from source as today. Adding the collector to compose is its own change and not part of this decision.

## Alternatives rejected

- **Docker Hub.** Needs an account, a stored token and has pull limits for anonymous users; GHCR is free for public images, tied to the repository and needs no secret.
- **QEMU emulation for arm64.** One runner, but the Rust build under emulation is very slow; native ARM runners are free for public repositories.
- **Cross-compiling Rust to arm64 on the amd64 runner.** Fast, but needs a cross linker and target-specific handling in the Dockerfile, and the schema image would still need another path. Native runners keep one Dockerfile and one way of building.
- **release-please or semantic-release.** They derive versions and notes from commit messages. Kurzhaar's notes must say what operators have to do, which commit titles do not carry; a hand-written changelog section, checked by the workflow, is the simpler fit for a small project.
- **cosign with a stored key.** Works, but a key has to be stored and rotated. GitHub's keyless attestations give the same check with nothing to keep secret.
- **A version tag on the image without moving tags.** Safest, but people trying Kurzhaar expect `latest`; the documentation steers operators to the full version instead.

## Consequences

- An operator gets ready images for x86 and ARM servers and one number to change, and can verify where an image came from.
- The Rust Dockerfile and the `kurzhaar-erase` image are built on every change from now on; a Dockerfile that drifts from the workspace breaks a pull request, not a release.
- Every pull request spends a few more minutes on image builds; the layer cache keeps repeat builds short. A new required check is one more thing that can block a merge.
- The first push of each image creates a **private** package on GHCR. A maintainer has to make each package public and link it to the repository once, after the first release candidate. The deploy README says so.
- A release needs a version bump and a changelog section in a reviewed pull request before the tag; the workflow refuses a tag without them. This is the discipline ADR-WJV8 asked for, now enforced.
- Binaries learn `--version`, which is a small code change in the collector and the consumer.
- New services must add themselves to `deploy/images.json` when they become real; a reviewer checks that, and the release notes then list them.
- The workflow depends on GitHub-hosted ARM runners being available for public repositories. If that changes, arm64 falls back to QEMU in the same matrix, slower but unchanged for operators.
