---
id: ADR-HKV7
type: adr
status: accepted
links:
  refines:
    - ADR-83V0
    - ADR-XET8
    - ADR-S32J
---
# ADR-HKV7: Delete a person's events with a command-line job that hashes the id, sweeps the sessions and writes an audit file

## Context

ADR-83V0 says deletion is an audited job: an administrator names an identify id, the job removes the matching events from the RAW, API and dashboard clusters, tracks each cluster, retries failures and records the outcome in a Postgres audit log. ADR-S32J now stores `uid_hash`, so events can be found. The admin backend and its Postgres do not exist yet, and deletion must work before they do, because the right to erasure does not wait for a user interface.

Two facts shape the job. `uid_hash` is set only on events of batches sent after `identify`, so the earlier events of the same visit carry no hash. And ClickHouse removes rows physically only when parts are rewritten; the lightweight `DELETE FROM` hides rows at once but leaves them on disk until a merge that may never touch an old partition.

## Decision

- **A command-line tool in Rust, `kurzhaar-erase`, in `services/erasure`.** Deleting events is work on the data store, so it belongs to the Rust side (ADR-4GM5), next to the ClickHouse client the consumer uses. It is a separate binary with its own ClickHouse accounts, not part of the admin backend: a web application that anyone can reach should not hold the right to delete all events. When the admin backend exists it adds the request form, the table of requests, the permissions and the Postgres audit log, and starts this tool (or a small HTTP interface of it) to do the work. The command needs the site id and the id as the site sent it. The id is read from standard input, never from an argument, so it stays out of shell history and process lists; `--hash` takes an already hashed value instead.
- **The hash.** The tool derives `uid_hash` with the same code as the collector: the hashing moves out of the collector into a shared crate, and both run the vectors in `contracts/identity`. It is given every master key still in use, current first, in `KURZHAAR_ERASE_IDENTITY_KEYS` (comma separated, environment only), and looks for the id under each of them.
- **What is deleted.** In each cluster, for the site: every event with a matching `uid_hash`, and every event of a session hash that has at least one such event. The second part removes the events before the identify call. A session hash is salted per day, so it belongs to one browser and one day; two visitors behind one address with one browser share it (ADR-D3BB), so such a neighbour's events of that day are removed too. This is accepted: erasing too much is the safe direction.
- **How.** One `ALTER TABLE ... DELETE` mutation per cluster on the `events` table, which rewrites the affected parts and so removes the rows physically. The tool waits until `system.mutations` reports it done, with a timeout, then counts again and requires zero matching rows. It never uses `DELETE FROM`.
- **Clusters are independent.** Each cluster has its own URL, user and password (`KURZHAAR_ERASE_<RAW|API|DASHBOARD>_URL`, `_USER`, `_PASSWORD`); unset URLs fall back to `CLICKHOUSE_URL` and the database names of `schema/targets.json`. A cluster that fails does not stop the others. The command exits non-zero unless all three succeeded, and running the same request again is safe, because deleting nothing is a success. That is the retry.
- **A dry run.** `--dry-run` counts what would go in each cluster and changes nothing.
- **The audit file.** Every request appends one line of JSON to the file named by `KURZHAAR_ERASE_AUDIT_FILE` (required; the tool refuses to run without it): request id, time, the actor's name given with `--actor`, site, the first eight characters of the hash, the number of keys tried, and per cluster the status, rows before, rows after and the error text if any. The id and the full hash are never written. The file is only appended to. When the admin backend exists, it takes over this record in Postgres, as ADR-83V0 says; until then the file is the record, and keeping it safe is the operator's job.
- **Not touched.** Rollups, as ADR-83V0 says. Messages still in the queue or in dead letters are not read; a request that is run while such messages exist can be undone by their insert, so the tool prints a reminder to run it again after the queues have drained.
- **Access.** The ClickHouse account of the tool needs `SELECT` and `ALTER DELETE` on the `events` table of its cluster, and read access to `system.mutations`, and nothing else.

## Alternatives rejected

- **Lightweight `DELETE FROM`.** Rows would be hidden at once, but the data would stay on disk for an unknown time, which does not honour erasure.
- **Deleting only rows with the hash.** It would leave the events before the identify call, which belong to the same person.
- **Waiting for the admin backend.** It would leave RISK-QETX and RISK-Q04R open for as long as that takes.
- **A TypeScript tool.** The admin backend will be TypeScript, but the tool would need a second implementation of the hash, which must never differ from the collector's, and a Node runtime next to the data services.
- **Doing the deletion inside the admin backend.** It does not exist yet, and it would give an internet-facing application the right to delete every event (ADR-M1DT keeps events out of the admin's reach).

## Consequences

- An operator can honour a request today with one command and a record of it.
- A request costs one mutation on a table that may be large; mutations on the RAW cluster rewrite whole parts of a month and can take long. This is the price of physical removal.
- A lost or changed key means the events cannot be found by id, as ADR-S32J says.
- Visitors who share a session hash with the person lose their events of that day.
- The audit record starts as a file and moves to Postgres later; the entries must be importable.
- The admin backend will start the tool rather than call it as a library, which is a little less convenient and is accepted for a rare action.
- The identity hashing becomes a shared crate; the collector's behaviour does not change.
