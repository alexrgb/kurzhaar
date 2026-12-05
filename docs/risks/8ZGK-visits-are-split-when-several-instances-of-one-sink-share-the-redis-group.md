---
id: RISK-8ZGK
type: risk
status: open
likelihood: medium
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

Reproduced with a test: two instances, one session, twenty pageviews, two visit ids. ADR-EEQX (proposed) gives every shard one reader and rebuilds visit state on a change of ownership; it is not built yet. The compose file starts one instance per sink. Until a fix (one active reader per shard, or visit state shared outside the process), operators should run one instance per Redis sink.
