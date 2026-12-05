---
id: RISK-8ZGK
type: risk
status: open
likelihood: low
impact: medium
owner: alexrgb
date: 2026-12-05
review:
links:
  arises-from: REQ-METRICS-CHAM
---
# RISK-8ZGK: Visits are split when several instances of one sink share the Redis group

## The risk

Redis hands the entries of a stream to the members of a group in turn, with no affinity by partition key. When several instances of one sink run on Redis, the events of one session reach different processes, each with its own visit state (ADR-RWB4), so one visit gets several visit ids. This also falls short of REQ-INGEST-J5R5.S5, which asks that one session's messages stay in order, and of the consequence stated in ADR-HB8W that more instances can share a group.

## What would trigger it

An operator scaling a Redis sink beyond one instance, or two instances overlapping during a deploy.

## What it would cost

Too many visits, too many bounces, wrong entry and exit pages and short durations, differing between the sinks. Event counts stay right.

## What is done about it

Built (ADR-EEQX): every Redis shard has one reader per sink, held by a lease, and the visit state is rebuilt when an instance takes over events of other sessions, on all three queues (REQ-INGEST-93JB, REQ-INGEST-THQ5). Tests on real queues keep one visit across a takeover. What remains: a Redis restart or failover can drop a lease early and give a shard two readers for up to one renewal period, and instances of an older build ignore leases.
