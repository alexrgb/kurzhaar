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

The identify id (`i`) is chosen by the site owner and may be an e-mail address or an account number. ADR-83V0 and REQ-PRIVACY-4P6B allow it to be stored only as an HMAC keyed with a per-site secret. No such secret and no hashing exist yet. Until now the collector copied the id into the queue envelope and the consumer wrote it into `events.uid_hash`.

## What would trigger it

A change that passes the id on again before hashing exists, or data stored by a build from before the mitigation: queue messages, dead letters and `uid_hash` values.

## What it would cost

Ids stored in clear text in the queue and in ClickHouse, in the RAW database forever.

## What is done about it

The collector no longer puts the id into the envelope, and the consumer leaves `uid_hash` empty even for a message that still carries one (REQ-PRIVACY-4P6B.S2). Data stored before is **not** cleaned: an operator who ran an earlier build with identify has to delete those queue entries, dead letters and `uid_hash` values. Identify therefore links nothing for now. The risk stays open until the keyed hash is built; that needs a decision on where the collector gets the per-site secret. Traits sent with identify are custom properties and are still stored; their content is the site owner's responsibility (ADR-83V0).

ADR-S32J (accepted) answers where the secret comes from: one master key in the environment, a derived key per site.
