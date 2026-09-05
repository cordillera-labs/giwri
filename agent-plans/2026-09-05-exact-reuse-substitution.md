# Plan: exact reuse — `ReuseKey`, source eligibility, and `ReuseDecision`

**Date:** 2026-09-05
**Status:** Not Started
**Scope:** Make `reuse = exact` do what its name says: a new Activation whose `ReuseKey` matches an eligible prior resolved result is resolved by substitution without a physical Waking, receiving a current-run `ActivationResolution` whose provenance names the source. Ratifies the eight maintainer-approved decisions of 2026-09-05 (below): the key is a canonical digest of the process-visible execution contract and nothing else; `exact` is the author's determinism assertion; distinct bodies under one key are recorded evidence of a false assertion and are selected among deterministically, never treated as an integrity failure; source eligibility is resolved + unfaulted + kernel-confined + strong Runtime identity + resident outputs; `exact` on an effectful Summon is a located validation error; `ReuseDecision` is its own record family; `evidence-from` on a substituted Activation follows provenance to the source Waking; the key→source index is a rebuildable projection over the causal fact graph. Freeze-synthesis blockers C.6 and C.7 and Issue 14 close.
**Consumes:** `docs/architecture-freeze-synthesis.md` (Issue 14 `:501-535`; Issue on visibility `:415-430`; blockers C.6/C.7 `:749-751`; retained invariant `:725`); `docs/technical-spec.md` (`:286-288`, `:579`, `:639-647`, `:709`); `docs/waking-resource-ceiling-semantics.md` §5; `docs/storage-and-execution-view-semantics.md` (§14, `:541`); `docs/causal-history-and-convergence-semantics.md` (projection law; same-identity/different-body); `docs/workflow-tooling-failure-matrix-research.md` (`:287`, I5 `:369-375`); `docs/effect-authority-semantics.md`; `docs/retention-residency-and-archive-semantics.md`; `docs/reconstruction-fidelity-metric.md`; `docs/runtime-environment-and-secret-semantics.md` §3, §9.1; `docs/definition-bundling-and-continuation-semantics.md` (`:60`, `:114`); `docs/gather-projection-and-materialization-semantics.md` (`:173`); `DEFERRED.md:276` (confinement is an invocation mode); the STDIO plan's reuse-key amendment (`agent-plans/2026-09-05-stdio-immutable-value-adapters.md`, v4a/v4b: `EnvelopeSummary` streams are `Captured { limit_bytes } | Uncaptured`); `crates/giwri-definition/src/ritual.rs` (`ReusePolicy` `:30-60`, `reuse` `:852-855`, `has_external_effect_authority` `:1046-1057`); `crates/giwri-exec/src/activation.rs` (`ReuseOutcome` `:60-80`, `plan_reuse` `:94-107`, `ActivationPlan` `:187-193`); `crates/giwri-exec/src/exec_records.rs` (`EnvelopeSummary` `:83-137`, `runtime_result` `:242-268`, `SandboxKind` recording `:2573`, `ActivationResolution` `:1559-1640`); `crates/giwri-exec/src/runtime_realization.rs` (`RealizationIdentity::{Strong, Weak}`, `establishes_equivalence` `:195-215`); `crates/giwri-exec/src/input_resolution.rs` (`ValueSource` `:77`, `evidence-from` resolution); `crates/giwri-fault` (how an active intervention is recorded on a Waking); `crates/giwri-core/src/record.rs` (`RecordKind::ALL`, keyword row, registry-standing inventory; `BoundaryFailure` precedent `:92-95`); `crates/giwri-store` (residency queries); `crates/giwri-history` (projection machinery).
**Unblocks:** roadmap M-item "Implement exact reuse for controlled contracts" (`roadmap.md:182`); freeze blockers C.6/C.7; the `why` explanation freeze Issue 14 requires; deterministic collection-producer reuse fixture (`architecture-freeze-synthesis.md:817`); later composed-slot work.
**Does not implement:** non-exact / policy / evidence-based substitution (Issue 14 uncertainty closes as **no** for the first schema); an authored way to declare an effect idempotent so `exact` may coexist with effect authority; confinement as authored Runtime state (`DEFERRED.md:276` — this plan only *reads* `SandboxKind`); cross-store / remote lookup transport (the projection is built from whatever histories the local store holds); substitution counting as a retention *pin* beyond a residency check at lookup time (recorded as a follow-up in the retention doc); any change to what `EnvelopeSummary` contains beyond what the STDIO plan already lands; reuse for Capture/Publish Summons (boundary Summons have no `reuse` key — pinned by test).

## Ratified decisions (maintainer, 2026-09-05)

| # | Decision |
|---|---|
| R1 | **`ReuseKey`** = one JCS-canonical digest (new `DigestDomain::ReuseKey`) over a named struct: command argv; authored environment; `ResolvedInputSet` (per input: content id, target path, access; stdin value when declared); `EnvelopeSummary` (scopes, network, ceilings, stream capture members); **Runtime identity as `RealizationIdentity::Strong(_)`** — never the `RuntimeResolutionResult` record id, a host path, or the realization record. A `Weak` realization identity yields **no key**: `plan_reuse` records `Miss { reason: weak_runtime_identity }`, because the engine never strengthens a provider's claim (`runtime_realization.rs:207-215`). Metadata, principal, timestamps, retention policy, `diagnostic_capture`, `ambiguous_retry`, fault-locus coordinates: **excluded**. |
| R2 | **`exact` is the determinism assertion.** No second flag. `never` stays the default. |
| R3 | **Distinct bodies under one key are evidence, not integrity failure.** A `ReuseKey` is a claim about a program, not a record identity, so the same-identity/different-body law does not apply. When the projection finds >1 eligible source with differing `ActivationResolution` slot values, select the source whose `ActivationResolution` `RecordId` orders lowest (UUIDv7 ⇒ earliest-minted, lock-free, replica-independent), and record `witnesses: N` on the `ReuseDecision`; `why` renders "exact claim has N distinct witnesses". All facts are kept. |
| R4 | **Source eligibility** (all required): disposition `resolved`; the source Waking ran with **no fault intervention active**; source Waking `SandboxKind` is kernel-confined (the unsandboxed path is process-visible; until confinement is Runtime state, weak-path results are never sources); source Runtime identity `Strong` and `establishes_equivalence` with the current one; every slot value of the source `ActivationResolution` is **resident** in the local store at lookup time. Each failing test is its own recorded miss reason. |
| R5 | **`reuse = exact` with external-effect authority is a located validation error** at definition load (beside `effective_ambiguous_retry`, `ritual.rs:1074`), naming the Summon and the Runtime granting the authority. |
| R6 | **`ReuseDecision`** is its own `RecordKind` (`ALL` +1) referencing the `ActivationId`: `Hit { source: RecordId /* ActivationResolution */, witnesses }` or `Miss { reason }`; `ReuseOutcome` gains `Hit`. A hit produces a current-run `ActivationResolution` whose `basis` is **not** a `WakingId` — `basis` becomes an enum `Basis::Waking(WakingId) | Basis::Substitution(RecordId /* source ActivationResolution */)`, additive and strict-decoded. `PriorEvidenceBinding` is **not** a new record: `evidence-from` is already recorded on `ResolvedInputSet`; this plan only widens what it may point through (R7). Non-exact substitution is excluded from the schema. |
| R7 | **`evidence-from` on a substituted Activation follows provenance** to the source Waking's evidence; the consumer's `ResolvedInputSet` records the traversal (`via_substitution: RecordId`) so it is visible; if the source evidence is not resident the binding fails as unroutable exactly as an unretained evidence binding does today. |
| R8 | **The key→source index is a projection**, rebuilt from the fact graph by `giwri-history`, never stored as authority, never merged as state. Which histories it is built over is a policy of the store being asked; the key names no project. |

## Recorded shapes (additive, strict-decoded, fixture-pinned)

- `ReuseKey` — `DigestDomain::ReuseKey`; canonical body struct `ReuseKeyBody` in `giwri-exec`; recorded on the `Waking` (so a source's key is a fact, not a recomputation) and on the `ReuseDecision`.
- `ReuseDecision` — new family; body `{ activation, key: Option<ReuseKey>, outcome: hit | miss, source?, witnesses?, reason? }`; keywords: `hit`, `miss`; miss reasons closed set: `policy_never`, `weak_runtime_identity`, `no_source`, `source_unresolved`, `source_faulted`, `source_unconfined`, `source_nonresident`.
- `ActivationResolution.basis` — `Basis` enum per R6; existing fixtures decode as `Basis::Waking`.
- `ResolvedInputSet` — optional `via_substitution` per input (R7).
- `ReuseOutcome::{Miss, Hit}`; `plan_reuse` becomes a fallible fn taking the projection lookup result, no longer `const`.

## Docs to update (before code)

1. `architecture-freeze-synthesis.md` — Issue 14 resolved (uncertainty closed as no); C.6/C.7 discharged; `:425` invariant cited as satisfied by R1.
2. `technical-spec.md` — reuse section: key, eligibility, `ReuseDecision`, `Basis`, R3.
3. `waking-resource-ceiling-semantics.md` §5 — "materially different ceilings" is now "different `ReuseKey`".
4. `storage-and-execution-view-semantics.md` §14 — the envelope is the key's execution-contract member; mechanism exclusion restated.
5. `causal-history-and-convergence-semantics.md` — R3 as an explicit non-application of the same-identity law; R8 projection.
6. `effect-authority-semantics.md` — R5; the open follow-up (idempotent-effect declaration).
7. `retention-residency-and-archive-semantics.md` — R4 residency check; follow-up: substitution as a retention reference.
8. `runtime-environment-and-secret-semantics.md` §3 — weak identity ⇒ forced miss.
9. `authored-surface-schema.md` — `reuse` bullet: `exact` is the determinism assertion; effect-authority refusal; boundary Summons have no `reuse`.
10. `persistence-schema-freeze-requirements.md` — new family, `Basis` widening, `via_substitution`, `DigestDomain::ReuseKey`.
11. `developer-tooling.md` / `why` — hit/miss/witnesses rendering.
12. `roadmap.md:182`; `DEFERRED.md` — add the two follow-ups (idempotent-effect declaration; substitution as retention pin).

## Implementation checklist

### 1. Tests first (red)

Definition:
- [ ] `reuse = exact` + Runtime granting external effect → located error naming both; `reuse = never` + effect → accepted; `exact` + no effect → accepted
- [ ] `reuse` on Capture/Publish Summon → `CommandFieldOnBoundarySummon` (pinned)

Key (`giwri-exec`):
- [ ] `ReuseKeyBody` canonical encoding fixture; digest stable across field-order permutations of inputs; two Activations differing only in excluded members (metadata, principal, timestamps, `diagnostic_capture`, `ambiguous_retry`, retention) share a key; differing in any included member (each member, one test each incl. stdin value and stream `limit_bytes`) do not
- [ ] host path or realization record id cannot reach the body (type-level: the body takes `RealizationIdentity`, not `RuntimeRealization`)
- [ ] `Weak` realization ⇒ no key, `Miss { weak_runtime_identity }`
- [ ] key recorded on the `Waking`; strict decode of the new member

Eligibility and selection:
- [ ] each R4 test individually produces its miss reason; all passing ⇒ hit
- [ ] two eligible sources with equal bodies ⇒ hit, `witnesses = 1`; with differing bodies ⇒ hit on lowest `RecordId`, `witnesses = 2`; selection is independent of insertion order and of which replica's history is read first
- [ ] source with one non-resident slot value ⇒ `source_nonresident`

Records:
- [ ] `RecordKind::ReuseDecision` in `ALL`, keyword row, registry-standing inventory; encode/decode/admission; `why` family read
- [ ] `ActivationResolution` with `Basis::Substitution` round-trips; legacy body decodes as `Basis::Waking`; a `Substitution` basis pointing at a non-`ActivationResolution` id is refused
- [ ] substituted Activation: no `Waking`, no `WakingResult`, no fault decision evaluated (technical-spec `:647`), current-run `ActivationResolution` present, downstream dataflow reads its slots
- [ ] retry never substitutes (same Activation); revenance re-plans and may substitute
- [ ] `evidence-from` through a substituted Activation resolves to source evidence with `via_substitution` recorded; non-resident source evidence ⇒ existing unroutable failure
- [ ] mapped: deterministic collection producer substitutes, child Activations plan independently (freeze fixture `:817`)

Projection (`giwri-history`):
- [ ] index rebuilt from facts equals index built incrementally; merging two replica histories yields the union of sources; the index is never written as a record

CLI:
- [ ] `why` renders hit/source/witnesses, each miss reason, and the effect-authority refusal

### 2. Documentation
- [ ] items 1–11 (item 12 in Phase 6)

### 3. Definition layer (green)
- [ ] R5 validation; boundary-Summon pin

### 4. Key, records, projection (green)
- [ ] `DigestDomain::ReuseKey`, `ReuseKeyBody`, key on `Waking`
- [ ] `ReuseDecision` family (module shaped like `boundary_failure.rs`)
- [ ] `Basis` enum; `via_substitution`
- [ ] `giwri-history` projection

### 5. Planning and resolution (green)
- [ ] eligibility checks with typed miss reasons; residency query
- [ ] deterministic selection; witnesses
- [ ] `plan_reuse` → lookup-driven; hit path mints `ActivationResolution` with `Basis::Substitution`, skips Waking and fault assignment; miss path unchanged
- [ ] `evidence-from` traversal
- [ ] `why`

### 6. Reconciliation and validation
- [ ] `roadmap.md`, `DEFERRED.md` follow-ups
- [ ] `scripts/check.sh`, `scripts/dylint.sh`
- [ ] `scripts/coverage.sh` (100% lines/functions, ≥99% regions)
- [ ] `cargo clean` in the agent worktree

## Risks and notes

- Depends on the STDIO slice landing first for the envelope stream members; if this plan starts before, the key body includes the envelope as it then exists and gains the stream members with that slice (additive).
- `plan_reuse` is currently `const fn` and referenced as such; callers change. Grep for every caller before Phase 5.
- R3 selection by lowest `RecordId` relies on UUIDv7 ordering being total within a kind; confirm `RecordId: Ord` orders by the UUID bytes, not the kind prefix string.
- Residency is checked at lookup, not held: a concurrent reclamation between check and materialization must surface as an ordinary materialization failure, not a silent partial resolution — pin it.
