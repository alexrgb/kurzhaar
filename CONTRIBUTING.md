# Contributing

- Decisions are recorded as ADRs and behavior as requirements in `docs/` (see `docs/README.md`). Change them in the same pull request as the code.
- Run `pnpm test`, `cargo test --workspace` and `oxispec check --strict` before opening a pull request. CI runs oxispec 0.1.0-rc.8 (see `OXISPEC_VERSION` in `.github/workflows/ci.yml`); use the same version or a newer one locally.
- Cross-language behavior (wire format, metrics) is verified with the shared files in `contracts/`, never by duplicating logic.
- Commit with a no-reply email address if you want to keep your address private.

## Closing requirements in one pull request

A pull request that implements behavior closes the requirements it touches in the same change:

- **Specs first.** The ADRs and requirements are already merged (or are part of the pull request when the change is small).
- **`spec:` in the code.** Each module, handler or function that implements a requirement carries `// spec: REQ-<DOMAIN>-<ID>` (the comment leader of its language).
- **`verifies:` per scenario.** Each test names the scenarios it proves, one comment line each: `// verifies: REQ-COLLECT-GZF5.S2 (what the test shows)`. The form without a scenario number marks every scenario of the requirement as verified, so it is not used.
- **Check the report.** `oxispec trace REQ-<DOMAIN>-<ID>` shows implemented-by and verified-by for each scenario; `oxispec test-plan` lists scenarios that no test verifies.
- **Say what is left.** The pull request description lists the scenarios that stay unverified and why (for example, they belong to a service that does not exist yet). Do not add a `verifies:` line for a scenario that no test actually checks.

## Changelog and releases

A pull request that changes behaviour adds a line under **Unreleased** in `CHANGELOG.md`, and anything an operator must do (a migration, a new or renamed setting, a removed endpoint, a changed default) goes under "Operator action". `CHANGELOG.md` explains how a release is cut. A new service image is added to `deploy/images.json` in the pull request that makes the service real; CI then builds it on every change and the release publishes it.
