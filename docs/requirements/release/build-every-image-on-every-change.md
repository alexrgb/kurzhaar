---
id: REQ-RELEASE-XDHQ
type: requirement
status: draft
links:
  decided-by:
    - ADR-131K
---
### Requirement: Build every image on every change
The system SHALL, on every pull request and every push to `main`, build every image listed in `deploy/images.json` for `linux/amd64` from the repository, run each image's smoke command, and fail the check if any build or smoke command fails, without pushing anything.

#### Scenario: Broken Dockerfile {#S1}
- **WHEN** a pull request changes the workspace or a Dockerfile so that one image no longer builds
- **THEN** the "Images" check fails and names that image

#### Scenario: Image that does not start {#S2}
- **WHEN** an image builds but its smoke command exits with a non-zero code
- **THEN** the "Images" check fails

#### Scenario: Nothing is published {#S3}
- **WHEN** the check runs on a pull request, including one from a fork
- **THEN** it has no permission to write packages and pushes no image

#### Scenario: One list of images {#S4}
- **WHEN** an image is added to `deploy/images.json`
- **THEN** both the CI check and the release workflow build it, with no other file to change
