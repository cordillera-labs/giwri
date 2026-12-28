# Plan: Runtime mapped Expansion and Gather

**Date:** 2026-12-28
**Status:** Complete
**Scope:** Make `giwri invoke`, `resume`, and the inspection commands execute and explain an authored Expansion and its Gather, which completes Milestone 4. Membership is recorded before any member runs, members are ordinary Activations, and a Gather records one canonical population that its consumers read as a directory.
**Consumes:** `docs/mapped-expansion-runtime-semantics.md`, `docs/gather-population-record-encoding.md` (schema 2), `agent-plans/2026-11-07-consumer-declared-admission.md` §4.8 and §4.9.
**Unblocks:** The V1 release boundary in `docs/roadmap.md`; the `examples/feature-loop` fan-out.
**Does not implement:** Nested expansion, a template shared by several sites, order-sensitive populations, projections other than `member-slot`, boundary Summons as templates, a reverse index from populations to observations, or any new concurrency control.

## Authority

The owner settled five decisions on 2026-12-28 and authorized implementation the same day:

1. schema 2 stores the full population, outcome labels, `cancelled`, and the cohort result;
2. a Gather's consumer reads a directory with a JSON index and one numbered folder per member;
3. a bad collection is a typed `contract_failed` result of the site;
4. nested expansion stays out;
5. schema 1 is retired.

## Judgement calls for the owner to review

- A cancelled member's population detail omits the group's name, so equal populations converge.
- `GatherResolution` is a new record family.
- The population codec is a module of `giwri-engine`, not its own crate, because it must reuse the engine's one terminal-detail codec.
- Schema 2 keeps the domain token `gather-population` under a new derivation context.
- A template shared by several sites stays refused, as validation already does.

## Phase 1: Tests first

- [x] 1.1 Population codec: both worked examples byte-for-byte, order independence, and each refusal in the encoding's conformance obligation 4 and 5.
- [x] 1.2 Membership decision: limit, invalid key, duplicate key, which failure wins, the empty collection, duplicate content, reorder.
- [x] 1.3 Validator and reference model: a site's failure is reachable, its handler is admissible, its population's consumers are not admitted beside it, and an unhandled failure is reported.
- [x] 1.4 Scheduler: membership before members, one admission per occurrence, zero members, a Gather only after every member, per-visit expansion.
- [x] 1.5 Real-binary fixture 16: `split` → expansion → Gather → consumer, including failed members and the delivered directory.
- [x] 1.6 Resume: interruption before and after membership, partly settled members, no producer rerun.

Each group is written, and seen to fail, immediately before the phase that satisfies it.

## Phase 2: Records

- [x] 2.1 `giwri:v2:gather-population` and the population codec.
- [x] 2.2 The three site detail codes and their evidence shapes, readable by `detail` tests.
- [x] 2.3 `ExpansionInstance`, `MappedOccurrence`, and `GatherResolution` records with their identity keys.
- [x] 2.4 Typed reclamation references for all three; nothing a population names can be reclaimed while it is reachable.

## Phase 3: Validation

- [x] 3.1 The reference model gives a site its two results; expectations are regenerated from it.
- [x] 3.2 The production validator matches it, with the site's failure claimable and reported when unhandled.
- [x] 3.3 `<site>.disposition` has fixed fields; a Gather's `population` is refused as a loop `state` source; a site over another site's template is refused.

## Phase 4: Execution

- [x] 4.1 The pure membership decision.
- [x] 4.2 The scheduler expands sites and admits members.
- [x] 4.3 The driver records membership, delivers `expansion.item`, and settles sites, failed ones included.
- [x] 4.4 The Gather records its population and resolution, and delivers the directory.
- [x] 4.5 `invoke` accepts Expansions and Gathers.

## Phase 5: Resume and groups

- [x] 5.1 Recovery rebuilds expansions, members, and Gathers from records alone.
- [x] 5.2 Groups over an expansion, fail-fast included, live and resumed.

## Phase 6: Inspection and examples

- [x] 6.1 `why`, `graph`, `report`, `status`, and the run overlay show sites, members, and Gathers.
- [x] 6.2 `examples/feature-loop` fans its reviews out again.
- [x] 6.3 A 1,000-member population runs within a stated time: 30 s for a release build on 4 cores. Measured with trivial shell members and no sandbox: 16–26 s one at a time, 12 s eight at a time; `report`, `graph`, and `why --trace` over it answer in under 1 s.

## Phase 7: Documentation and validation

- [x] 7.1 Every document that says the runtime refuses Expansion and Gather is corrected; roadmap, `DEFERRED.md`, and the architecture assessment are updated.
- [x] 7.2 Architecture checks, formatting, pedantic Clippy with warnings denied, the workspace tests, and `scripts/coverage.sh` pass.

Validation, 2026-12-28: every gate passed except as follows. Coverage used CI's
pinned rustc 1.99.1: 99.10% regions, 100% functions, zero uncovered lines. Four
`giwri-sandbox` `kernel_isolation` tests fail in the container this ran in, and
fail there on the starting commit too. `scripts/desktop-check.sh` was not run;
nothing under `apps/` changed.
