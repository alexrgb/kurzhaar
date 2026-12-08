# Changelog

Platform releases of Kurzhaar (ADR-WJV8). The tracker and the SDKs have their own versions and notes.

A pull request that changes behaviour adds its line under **Unreleased**. The release pull request renames that heading to the version (`## 0.1.0 - 2026-12-31`) and sets the same version in the root `Cargo.toml`. Pushing the tag `platform@0.1.0` on the merged commit then publishes the images and a GitHub Release whose notes are that section (ADR-131K). The release workflow refuses a section without these two parts:

- `### Operator action`: every migration, new or renamed required setting, removed endpoint or changed default, or "None."
- `### Compatibility`: a table of the wire revisions accepted, the envelope version written and read, the schema version and the API versions, followed by the upgrade order.

A release candidate (`platform@0.2.0-rc.1`, with `0.2.0-rc.1` in `Cargo.toml`) uses the section of its final version.

## Unreleased

### Added

- Release workflow: a `platform@X.Y.Z` tag publishes the collector, consumer, `kurzhaar-erase` and schema images to GHCR for amd64 and arm64, with build attestations (ADR-131K).
- `--version` on the collector, the consumer and `kurzhaar-erase`.

### Operator action

None.
