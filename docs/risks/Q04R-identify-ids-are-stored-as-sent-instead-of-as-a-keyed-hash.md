---
id: RISK-Q04R
type: risk
status: open
likelihood: high
impact: high
owner: alexrgb
date: 2026-12-05
review:
links:
  arises-from: REQ-PRIVACY-4P6B
---
# RISK-Q04R: Identify ids are stored as sent instead of as a keyed hash

## The risk

The collector copies the identify id (`i`) into the queue envelope unchanged, and the consumer writes it into `events.uid_hash`. No keyed hash and no per-site secret exist. This breaks REQ-PRIVACY-4P6B and the decision of ADR-83V0, and contradicts the description of the key `i` in the wire format registry and the comment on `uid_hash` in the schema.

## What would trigger it

Any site that calls identify. The tracker's identify call and every batch with `i` are enough.

## What it would cost

Ids chosen by site owners, which may be e-mail addresses or account numbers, are stored in clear text in the queue, in dead letters, in all three ClickHouse databases and, in the RAW database, forever.

## What is done about it

Nothing yet. Until it is fixed, sites must not use identify. The fix needs a decision on where the per-site secret comes from; dropping `identity` in the collector until then would stop new ids from being stored.
