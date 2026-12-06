---
id: ADR-S32J
type: adr
status: proposed
links:
  refines:
    - ADR-83V0
    - ADR-K8N9
    - ADR-D3BB
---
# ADR-S32J: Hash identify ids in the collector with a per-site key derived from a master key

## Context

A site may call `identify` with an id of its own choice, which can be an e-mail address or an account number. ADR-83V0 and REQ-PRIVACY-4P6B allow it to be stored only as an HMAC keyed with a per-site secret, and say nothing about where that secret comes from. Because no secret exists, the collector currently drops the id, so identify links nothing (RISK-Q04R).

The collector must hash the id before it reaches the queue. It runs with or without Postgres (ADR-DW71), the admin backend that would own a table of secrets does not exist yet, and the deletion job of ADR-83V0 must later compute the same hash from an id an administrator types in.

## Decision

- **One master key, a derived key per site.** The operator gives the collector one random 32-byte master key. The key of a site is `HMAC-SHA-256(master, "kurzhaar.identify.v1" || 0x00 || site_id)`. It is derived from the site id, not the public site key, so replacing a site key changes nothing.
- **The stored value.** `uid_hash` is the first 16 bytes of `HMAC-SHA-256(site key of the site, id)` as 32 lowercase hex characters. The id is used as the bytes the site sent, with no trimming or case folding; the site must send the same form each time. An empty id gives an empty value. The id of a batch header applies to every event of that batch.
- **Configuration.** The key is read from `KURZHAAR_COLLECTOR_IDENTITY_KEY` only, never from the TOML file, as 64 hex characters (`openssl rand -hex 32`). Any other length or character stops the collector at start. The key and the derived keys are never logged or printed, and are wiped from memory when dropped. All replicas get the same key.
- **No key.** Identify stays off: the id is dropped as today, the collector says so once at start and counts `kurzhaar_collector_identity_dropped_total`. Everything else is collected.
- **Queue message.** The envelope carries the result in a new field `uid_hash`. The old field `identity` is removed, and a consumer ignores it, so a raw id left in a queue or a dead letter by an earlier build is never written. A consumer writes `uid_hash` only if it is exactly 32 lowercase hex characters, and an empty string otherwise. The envelope version stays 1.
- **One definition for two languages.** Shared test vectors in `contracts/identity` fix the derivation and the hash. The collector (Rust) runs them now; the deletion job (TypeScript) must run them when it is built.
- **Changing the key.** There is no scheduled rotation. The operator replaces the key only if it leaked, and keeps every earlier key for as long as events hashed with it are stored, because deleting a user needs each of them. A lost key means those events can no longer be found by identity.

## Alternatives rejected

- **A random secret per site in Postgres, read through a view.** It allows a secret to be changed or destroyed for one site alone. It needs the admin backend before identify works at all, leaves collectors without Postgres without identify, and puts the secrets into the same database dumps as the rest of the metadata.
- **Per-site secrets in the TOML file.** Secrets stay out of files in this project, and a new site would need a new secret and a restart.
- **Deriving the key from the session salt.** Salts are deleted daily on purpose, and `uid_hash` must stay stable to link and delete.

## Consequences

- Identify works in every installation after setting one environment variable, with no schema change.
- `uid_hash` is a pseudonym, not anonymous data: it links a user across days although session hashes rotate, which is what identify asks for. Whoever holds the key and the database can test whether a guessed id appears.
- One leaked key exposes that test for all sites, and one site's key cannot be destroyed alone. Per-site secrets in Postgres can be added later as another source; its hashes would differ, so it would need its own move.
- The key must be kept outside database backups and also must not be lost; the operator documentation says both.
- Events collected before the identify call, and all data stored while no key was set, have no `uid_hash` and are not found by a deletion by identity. Raw ids stored by builds from before the mitigation are not converted; the operator deletes them (RISK-Q04R).
- Traits sent with identify remain custom properties, stored as sent (ADR-83V0).
