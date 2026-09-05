# Observation timing semantics

**Status:** Accepted architecture semantics as of 2026-08-26. Exact field names, serialization format, and clock-quality vocabulary remain unfrozen.

GIWRI records durable observations across decentralized, highly parallel, potentially offline executors with no privileged machine, no privileged branch tip, and no global clock. Timing evidence must remain useful after histories are copied, branched, merged, and reconciled across arbitrary executor topologies.

This document composes with [`causal-history-and-convergence-semantics.md`](causal-history-and-convergence-semantics.md) (happens-before, concurrency, history convergence), [`execution-identity-and-environment.md`](execution-identity-and-environment.md) (run identity, UUIDv7 law), and [`principal-and-invocation-provenance.md`](principal-and-invocation-provenance.md) (provenance dimensions).

## Core laws

> **Timestamps are advisory chronology. They never determine causal ordering.**

Two observations are ordered by explicit causal edges — parentage, dataflow dependency, continuation — not by comparing wall-clock values. An observation with an earlier timestamp is not thereby the cause of a later one; an observation with a later timestamp is not thereby subsequent to an earlier one. Clock skew, offline recording, and reconciliation from disconnected machines make timestamp comparison unreliable as an ordering primitive.

> **UUIDv7 embedded time is a storage optimization, not a queryable timestamp.**

The millisecond-precision time encoded into UUIDv7 identifiers exists for storage locality, index friendliness, and coarse range-scan efficiency. It is not the authoritative record of when an observation occurred. Durable observations carry explicit timestamp fields; consumers must not extract embedded UUID time as a substitute.

> **Wall clock records chronology. Monotonic time measures elapsed duration.**

Wall-clock time may step because of synchronization or administrative correction, even within one executor session. Elapsed durations used for execution timing, timeout enforcement, or performance analysis therefore derive from a monotonic clock on the executor that performed the operation. GIWRI persists the resulting interval rather than treating raw monotonic-clock readings as portable timestamps.

## What gets timestamped

Every independently created durable observation carries an explicit wall-clock timestamp recorded by the executor that created it. This includes:

- RitualRevision authoring/record observations;
- Waking authorization observations and `WakingResult` terminal observations;
- GraphInstance start;
- Capture observations;
- Publish attempts and Waking-effect-authority observations and outcomes;
- Bloodline Advance/reconciliation observations;
- tether-resolution and cross-Grimoire derivation observations;
- project-state Promotion/Advance;
- Interment/Resurrection;
- other independently created authoritative observations, including import/reconciliation records where those operations have their own durable authority records.

This list does not create new observation families by itself. Whether an operation such as absorption is independently recorded is determined by that operation's authority semantics; when it is independently recorded, its observation follows the same timing rules.

Preserved immutable semantic content (CAS values, snapshot bytes, tree digests) does not carry a timestamp. Preservation is content-addressed; when it happened is a property of an authoritative preservation/operation observation if one exists, not the preserved value.

## Timestamp representation

A GIWRI observation timestamp is:

```text
ObservationTimestamp
    utc_ms: integer    milliseconds since Unix epoch, UTC
    clock:  synchronized | unsynchronized | unknown
```

**Precision:** Milliseconds. GIWRI's primary workloads — agents, compilers, renderers, evaluations — run on human-perceptible timescales. Sub-millisecond wall-clock precision is not needed and would be false precision on most executor clocks. Higher-resolution monotonic measurement may be useful internally without changing the persisted V1 duration unit.

**Clock quality:** The `clock` field records what the executor knows about its own wall clock at the time of the observation:

- `synchronized` — the executor believes its clock is disciplined by NTP, PTP, or equivalent. The timestamp is likely close to real UTC but is still not authoritative for ordering.
- `unsynchronized` — the executor knows or suspects its clock is not externally disciplined. Common for offline machines, air-gapped environments, CI runners with broken NTP, and fresh VMs.
- `unknown` — the executor does not know its clock state. This is the default when no clock-quality information is available.

Clock quality is self-reported and advisory. A `synchronized` claim does not make the timestamp authoritative for ordering — it means the value is more likely to be close to real UTC, which is useful for human-facing chronology displays and coarse time-range queries. An `unsynchronized` or `unknown` timestamp is still recorded rather than omitted; approximate chronology from a skewed clock is better than no chronology at all.

## Duration

An observation that spans time (a Waking attempt, a Capture operation, a Publish attempt) may carry a duration:

```text
ObservationDuration
    elapsed_ms: integer    elapsed milliseconds measured from a monotonic clock
```

Duration is measured by the single executor that performed the operation. It is elapsed real time, not CPU time, and does not derive from subtracting persisted UTC wall-clock timestamps.

A Waking's authoritative launch boundary is the Waking observation itself. Its terminal physical-attempt fact is the corresponding `WakingResult`. When a Waking completes with a terminal result, the result may record the monotonic elapsed interval for that physical attempt. A recorded Waking with no authoritative `WakingResult` remains the existing ambiguous potentially-executed state; timing does not introduce a separate start/completion/failure transition log.

Persisted elapsed durations are meaningful for:

- human-facing "how long did this take" display;
- timeout and resource-limit enforcement within the executing process/session;
- performance comparison when the analyst accounts for the relevant execution environment and workload cohort.

Elapsed intervals from different executors can be compared numerically without synchronized wall clocks. Whether such a comparison is analytically meaningful depends on environment equivalence, workload comparability, virtualization/scheduling effects, and other cohort variables — not on clock synchronization between the executors.

V1 persists millisecond elapsed duration. An implementation may use higher-resolution monotonic clocks internally and round or convert to milliseconds for the durable record. Persisting raw monotonic clock values, epochs, or nanosecond timestamps is not required for V1 because monotonic clock epochs are executor-local and the portable semantic value is the measured interval.

## Reconciliation and merge

When histories from disconnected executors are merged:

- Each observation retains its original timestamp and clock-quality field unchanged. Timestamps are immutable facts about what the recording executor's clock said at the time; they are never rewritten during merge, replication, or reconciliation.
- Conflicting chronological ordering across executors (executor A's observation appears "later" than executor B's despite being causally prior) is expected and must not be treated as corruption or inconsistency. The causal graph is authoritative; timestamps are metadata.
- Merge/reconciliation operations that create new authoritative observations receive their own timestamps from the executor performing them.
- Recorded elapsed durations remain unchanged. They describe intervals measured by the executor that performed the operation and do not require adjustment when histories move between replicas.

## Chronological queries

Timestamps support approximate chronological queries: "show observations from roughly the last week," "find Wakings that ran on this date range." These queries use timestamps as a filter, not as a sort key that determines causal sequence.

Display and reporting surfaces should present timestamps alongside causal structure (parent edges, dataflow provenance) rather than implying that chronological order is causal order.

When displaying observations from multiple executors, surfaces should indicate the recording executor and clock quality so the viewer can calibrate trust in the displayed chronology.

## Relationship to UUIDv7

UUIDv7 identifiers embed millisecond-precision time at generation. This is useful for:

- storage locality in time-ordered indexes;
- efficient coarse range scans during replication ("newer than this region");
- append-friendly write patterns.

It is not useful as a queryable timestamp because:

- the embedded time reflects ID generation, which may differ from the semantically meaningful event time (e.g., an observation recorded slightly after the event it describes);
- extracting time from UUIDs couples consumers to an implementation detail of the identity scheme;
- explicit timestamp fields are self-describing; UUID bit extraction is not.

The explicit `ObservationTimestamp` is the authoritative time record. UUID-embedded time may happen to agree but is not consulted by any semantic operation.

## Explicit non-goals

- **Global ordering from timestamps.** Timestamps do not determine happens-before. Causal edges do.
- **Portable raw monotonic timestamps.** GIWRI persists elapsed intervals, not executor-local monotonic epochs.
- **Sub-millisecond durable duration precision.** V1 records elapsed milliseconds; higher-resolution internal measurement can be added or retained later if a demonstrated analytical need justifies it.
- **Trusted time infrastructure.** GIWRI does not require or provide a trusted time service. Clock quality is self-reported.
- **CPU time or resource accounting.** These belong to execution-environment telemetry, not the observation timing model.
- **Correcting skewed timestamps.** Recorded timestamps are immutable. If a clock was wrong, the observation records what the clock said; correction is a separate analytical concern, not a storage rewrite.