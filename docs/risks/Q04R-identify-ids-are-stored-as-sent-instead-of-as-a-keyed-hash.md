---
id: RISK-Q04R
type: risk
status: open
likelihood: low
impact: high
owner: alexrgb
date: 2026-12-05
review:
links:
  arises-from: REQ-PRIVACY-4P6B
---
# RISK-Q04R: Identify ids are stored as sent instead of as a keyed hash

## The risk

The identify id (`i`) is chosen by the site owner and may be an e-mail address or an account number. ADR-83V0 and REQ-PRIVACY-4P6B allow it to be stored only as an HMAC keyed with a per-site secret. No such secret and no hashing exist yet. Until now the collector copied the id into the queue envelope and the consumer wrote it into `events.uid_hash`.

## What would trigger it

A change that passes the id on again before hashing exists, or data stored by a build from before the mitigation: queue messages, dead letters and `uid_hash` values.

## What it would cost

Ids stored in clear text in the queue and in ClickHouse, in the RAW database forever.

## What is done about it

The collector hashes the id with a per-site key derived from a master key the operator sets (ADR-S32J, REQ-PRIVACY-4P6B). Without a key the id is dropped and counted. The envelope carries only `uid_hash`; the consumer ignores the old `identity` field and stores a value only if it is 32 lowercase hex characters, so a message from an earlier build cannot put a raw id into ClickHouse. Data stored by an earlier build is **not** cleaned: an operator who ran it with identify has to delete those queue entries, dead letters and `uid_hash` values (`deploy/README.md`). Traits sent with identify are custom properties and are still stored; their content is the site owner's responsibility (ADR-83V0). The risk stays open until the deletion job can find events by `uid_hash` and the key is covered by the operator documentation of backups.
