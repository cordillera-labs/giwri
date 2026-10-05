# Plan: M3 inspectable observation timestamps in `why`

**Date:** 2026-09-30
**Status:** Complete
**Scope:** Expose the newly persisted timestamps for independent execution facts in their existing `why` projections, while preserving explicit causal structure and treating wall-clock time as advisory chronology only.
**Consumes:** `docs/observation-timing-semantics.md`, the completed `agent-plans/2026-09-30-m3-observation-timestamps.md`, and M3 in `docs/roadmap.md`.
**Does not implement:** New timestamped record families, timestamp-derived ordering/replay/authorization, changes to causal identity, migrations, or timestamps for deferred M4 families.

## Implementation and validation

### 1. Pin the projection and compatibility behavior with tests

- [x] Extend report tests for a resolved-input set, Activation resolution, reuse decision, terminal disposition (including boundary failures), input conflict, and ambiguous-stdio fragment to assert their timestamps and clock quality appear in JSON and human output.
- [x] Assert each human rendering labels the timestamp advisory rather than causal order, and that report ordering remains based on existing causal/attempt structure.
- [x] Cover legacy timestamp absence as omitted optional JSON fields and no synthetic human timestamp in Activation reports.

### 2. Project timestamps from the existing durable records

- [x] Add optional timestamp/clock-quality fields to the existing report structures and populate them from the corresponding typed records without inferring timestamps from adjacent facts.
- [x] Keep legacy `None` values absent in serialized JSON.

### 3. Render chronology explicitly as advisory

- [x] Add timestamps beside their named fact in existing human `why` reports, using a consistent advisory-not-causal-order label.
- [x] Preserve all existing causal, branch, and attempt ordering.

### 4. Validate the complete slice

- [x] Run focused CLI tests, formatting, architecture checks, pedantic Clippy, the complete workspace test suite, and `scripts/coverage.sh`; fix failures without lowering thresholds.
- [x] Update the M3 roadmap and mark this plan complete only after the required gates pass.
