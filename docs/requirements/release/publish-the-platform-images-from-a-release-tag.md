---
id: REQ-RELEASE-TY1R
type: requirement
status: draft
links:
  decided-by:
    - ADR-131K
  refines:
    - REQ-RELEASE-KDXJ
---
### Requirement: Publish the platform images from a release tag
The system SHALL, when a `platform@X.Y.Z` tag is pushed on a commit of `main`, check the version and the changelog first, then build every image listed in `deploy/images.json` for `linux/amd64` and `linux/arm64`, start each once, publish them to GHCR under the version tag with build attestations, and create a GitHub Release whose notes are the changelog section followed by every image's digest.

#### Scenario: Stable release {#S1}
- **WHEN** `platform@0.1.0` is pushed on a commit of `main` whose workspace version is `0.1.0` and whose `CHANGELOG.md` has a complete `## 0.1.0` section
- **THEN** every listed image is published as `ghcr.io/<owner>/kurzhaar-<name>:0.1.0` for both architectures, `0.1` and `latest` point at it, each image has a verifiable provenance attestation, and a GitHub Release `platform@0.1.0` lists every image with its digest

#### Scenario: Release candidate {#S2}
- **WHEN** `platform@0.2.0-rc.1` is pushed
- **THEN** the images get the tag `0.2.0-rc.1` only, `latest` and `0.2` do not move, and the GitHub Release is marked as a pre-release

#### Scenario: Version does not match {#S3}
- **WHEN** the tag's version differs from the workspace version in `Cargo.toml`, or the tagged commit is not on `main`
- **THEN** the workflow fails before any image is built and nothing is published

#### Scenario: Changelog incomplete {#S4}
- **WHEN** `CHANGELOG.md` has no section for the version, or the section lacks the "Operator action" heading or the compatibility table
- **THEN** the workflow fails before any image is built and nothing is published

#### Scenario: One image fails {#S5}
- **WHEN** one image fails to build or its smoke command fails on either architecture
- **THEN** no image of the release gets the version tag and no GitHub Release is created

#### Scenario: Binary reports the release {#S6}
- **WHEN** a published Rust image is run with `--version`
- **THEN** it prints the version of the tag and exits with 0

#### Scenario: Running the workflow again {#S7}
- **WHEN** the workflow runs again for a tag that already has a GitHub Release
- **THEN** it republishes the same tags from the same commit and updates that Release instead of creating a second one

#### Scenario: Compose can pull the release {#S8}
- **WHEN** `deploy/compose/docker-compose.yml` names a Kurzhaar image tagged with `KURZHAAR_VERSION`, such as the admin backend's `kurzhaar-admin`
- **THEN** that image is listed in `deploy/images.json`, so a release publishes it under the same version
