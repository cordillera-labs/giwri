# Plan: engine-side execution of boundary Capture and Publish Activations (B3/B4)

**Date:** 2026-09-03
**Status:** Complete
**Scope:** Execute boundary Summons in the `awaken` decider: an explicit Capture Summon performs a fresh authorized observation inside the refined project grant and resolves its one file/tree slot; a safe Publish Summon consumes one upstream immutable value and publishes it under project authority, terminalizing `resolved` / `execution_failed` / `publish_ambiguous`; both record the boundary Activation as the immediate workflow cause with principal/authority and executor identity, create no Waking, and persist through the existing trusted record paths. Completes B3 and B4 of `agent-plans/2026-08-29-boundary-summons-plan.md` plus the execution half of B2's deferred graph tests, and closes the associated DEFERRED entries.
**Consumes:** the descriptor-anchored walk and Capture-refinement primitive (`agent-plans/2026-09-03-descriptor-anchored-walk-and-capture-refinement.md` — hard prerequisite); `docs/boundary-summon-semantics.md` §§2–6, 8; `docs/state-transition-and-dataflow-semantics.md` §§12–13.1, invariants 20–22; `docs/principal-and-invocation-provenance.md`; `crates/giwri-cli/src/awaken_command.rs`, `crates/giwri-engine/src/{publish.rs,capture.rs,input_conflict.rs,exec_records.rs,terminal.rs,scheduler.rs,instance_recovery.rs,input_resolution.rs}`, `crates/giwri-domain/src/principal.rs`, `crates/giwri-definition/src/{ritual.rs,graph_structural.rs,authority_envelope.rs}`.
**Unblocks:** complete Ritual descriptions of filesystem ingress/egress; a Vigil before publication; an executable boundary worked example; final reconciliation of the 2026-08-29 plan and its DEFERRED entries.
**Does not implement:** merge/force Publish (own plan, stacked after this); Capture/Publish outside project authority; remote-executor boundary operations; lore names; any authored-surface/schema change; reuse substitution or `ambiguous_retry` for boundary Summons (they have none by law); a `GraphInstance` record family.

> **Amended 2026-09-03 (post plan-review).** The review corrected three blockers in the first draft: the Capture slot **cannot** resolve through `ActivationResolution` (its `basis: WakingId` is non-optional and `route_one_input` panics on an absent resolution); a resolved boundary Capture had no recovery story; and the cause variant named a `GraphInstanceId` the engine never mints. It also surfaced the unsettled expansion-template gate, the missing record decoders for `why`, and unpriced Engine plumbing. All are incorporated below.

## 1. Architecture facts this plan builds on (verified 2026-09-03, corrected per review)

- `Engine::decide_inner` (`awaken_command.rs:597`) has no boundary branch: a boundary Summon reaches `effective_runtime(...).expect(...)` at `:642` and **panics**. `resolve_runtimes` deliberately skips boundary Summons (`graph_structural.rs:355`).
- `derive_edges` already classifies a Capture producer's edge as `ValueSource::Capture` (`graph_structural.rs:684–694`) and `provenance_kind` maps it to `RecordKind::Capture` (`input_resolution.rs:73–79`) — the dataflow seam for Capture-produced values **already exists**; what is missing is the decider-side supply.
- `route_one_input` resolves command producers via `self.resolutions.get(producer).expect(...)` (`awaken_command.rs:531`) — a Capture producer must be routed through a separate map, or that `expect` fires.
- `ActivationResolution` has a non-optional `basis: WakingId` (`exec_records.rs:1440–1443`); boundary Activations must not mint one.
- `Disposition::PublishAmbiguous` exists at graph level with routing pinned; nothing at execution level can produce it.
- `TerminalDisposition { id, activation, disposition }` (`input_conflict.rs:337`) is Waking-free; boundary `execution_failed`/`publish_ambiguous` terminals round-trip recovery via `TerminalWithoutValue` (`instance_recovery.rs:836–845`). A **resolved** boundary Capture has no recovery row today.
- `PublishAttempt::to_canonical_bytes` digests `authority` through the authority envelope, which encodes the invocation cause (`publish.rs:533`; `authority_envelope.rs:179–205`) — so a boundary-caused attempt carries a durable, digested Activation association. All relevant canonical vocabularies are keyword strings; additive variants move no existing bytes.
- No decoder exists for `PublishAttempt` or `CaptureRecord`; `why`'s `recorded_family` needs `decode`+`id` (`instance_recovery.rs:497, 676–695`); the authority-envelope *reader* currently lives in `giwri-history/src/record_body.rs:792`.
- The run's identities are `ExecutionContinuationId` and `ExecutorInstanceId`; no `GraphInstanceId` is ever minted despite `RecordKind::GraphInstance` existing.
- The expansion-template question is explicitly **unsettled** (`docs/authored-surface-schema.md:398`): implementation must either prohibit boundary Summons as templates or evolve the population schema. `resolve_expansions` (`graph_structural.rs:529–540`) currently checks nothing about boundary kinds.

## 2. Settled design choices

1. **Cause vocabulary widens additively over identities that exist:** `InvocationCause::Boundary { continuation: ExecutionContinuationId, activation: ActivationId }`. The `Workflow` variant's encoding is untouched (serde-tagged; keyword-additive). `docs/principal-and-invocation-provenance.md` is reconciled to name the continuation as the workflow-run identity for boundary causes. *(Flagged for morning review: this spells the run identity as the continuation rather than introducing GraphInstance minting, which would be its own slice.)*
2. **Association rides the cause** — verified sound: `PublishAttempt.authority.invocation` and `CaptureRecord.authority.invocation` become `Boundary { … }`; the existing safe-mode pinned-bytes test is untouched (it encodes a `direct` cause); a **new** pinned-bytes test covers a boundary-caused attempt.
3. **Capture slot supply:** the decider holds a second producer map (or an enum-valued map) from Summon name to the Capture observation (`RecordId` + content digest + kind); `route_one_input` supplies Capture producers as `PredecessorValue::new(ValueSource::Capture, capture_record_id, slot, …)` through the existing `derive_edges`/`provenance_kind` seam. `MisattributedSource` behavior is pinned by test. **No `ActivationResolution` is minted for boundary Activations.**
4. **Recovery of a resolved boundary Capture derives from its own record:** recovery scans the `Capture` family (through the new decoder) and treats a `CaptureRecord` whose cause is `Boundary` naming activation A as A's resolution fact — durably recorded observation ⇔ resolved, matching the law that the observation *is* the operation. `FrontierState` gains a cause-neutral boundary-resolved row; `Resolved { basis: WakingId }` is untouched. Re-execution happens only when no such record exists (the Activation truly did not complete).
5. **Terminal recording:** boundary Activations mint the existing `TerminalDisposition` body through a recording path generalized from the existing preserve→begin→admit→finalize sequence (shared helper with `record_input_conflict`, not a copy).
6. **Events:** a third `EventFact` kind (`boundary_terminal`) beside `waking_terminal` / `activation_skipped`, carrying the disposition and, for Publish, created-path count and ambiguity flag.
7. **Executor identity:** boundary Activations record the run's `ExecutorInstanceId` via `AuthorityContext::with_executor`, and the decider asserts it executes on the host containing the project root (§5's executor-bound law, stronger than mere identity stamping).
8. **`publish_ambiguous` boundary:** `execution_failed` only when failure is established without uncertain external mutation (pre-flight collision, source/kind refusal, storage failure before any create); once creation has begun, any state GIWRI cannot establish as complete-or-refused terminalizes `publish_ambiguous` with progress recorded. The `PublishAttemptOutcome` → `Disposition` mapping is a **standalone exhaustive function** with a test per row; variants later slices add (merge/force outcomes) map to a typed defect arm, unit-tested directly, because boundary Publish is safe-only by authored law.
9. **Expansion templates:** this slice **prohibits** a boundary Summon as an expansion template (a located graph validation error in `resolve_expansions`), leaving the frozen GatherPopulation schema-1 encoding unchanged — the first arm of the `docs/authored-surface-schema.md:398` alternative, chosen because nothing motivates population-shaped boundary work. The doc's "must either / or" sentence is reconciled to record the choice.

## 3. Implementation checklist

### Phase 1 — tests first (red)

- [x] Decider tests (dataflow fixture, **new** fixtures — existing ones pin exactly one `Capture` record per instance at `awaken_command.rs:2218–2223` and must not be disturbed): a Capture Summon entry performs a fresh observation per Activation (two Activations over a mutated project → two `CaptureRecord`s, content-converging only when bytes are equal); a widening `source`/`include`/`exclude` refuses at the located seam without touching the filesystem; the resolved tree slot feeds a downstream command Summon through `ValueSource::Capture`; the implemented tree path and file-source/file-slot refusals are covered. The file-valued path is deferred in `DEFERRED.md`; `MisattributedSource` pinned.
- [x] Publish decider tests: absent destination → `resolved`, successors route; established collision → `execution_failed`, destination unchanged; staged mid-creation failure → `publish_ambiguous`, progress retained, successors route, no automatic second Publish (invariants 20–22); the disposition-mapping function tested row by row including the defect arm.
- [x] Provenance tests: boundary `PublishAttempt`/`CaptureRecord` carry `InvocationCause::Boundary` with the right continuation/activation, principal, executor; direct CLI operations still record `Direct`; new pinned-bytes test for a boundary-caused attempt; existing safe-mode pin untouched.
- [x] Recovery tests: a **resolved** boundary Capture is not re-executed (derived from its record per §2.4); an unresolved one is; boundary `execution_failed` and `publish_ambiguous` terminals round-trip through `TerminalWithoutValue`.
- [x] Vocabulary tests: `InvocationCause::Boundary` canonical encode/decode round-trip; existing `Workflow`/`Direct` byte-streams pinned unchanged.
- [x] Expansion-template refusal test: a boundary Summon named as an expansion template is a located graph error.
- [x] Executable worked example in **`crates/giwri-cli/tests/`** (layering: `giwri-definition` cannot depend on the CLI): admission Capture feeds work, later explicit Capture re-observes, Vigil gates Publish, end-to-end. `crates/giwri-definition/tests/boundary_summon_example.rs` stays parse-only.

### Phase 2 — vocabulary and validation (giwri-domain, giwri-definition)

- [x] `InvocationCause::Boundary { continuation, activation }`: canonical member encoding, decoder, serde, authority-envelope encode path, exhaustive-match fallout.
- [x] Relocate the authority-envelope **reader** beside its encoder in `giwri-definition` (one canonical reader; `giwri-history/src/record_body.rs:792` becomes a caller) — prerequisite for exec-side decoding without duplication.
- [x] Boundary-summon expansion-template prohibition in `resolve_expansions`, located error + CLI error code.

### Phase 3 — record decoders (giwri-engine)

- [x] `PublishAttempt::decode` with sub-decoders (`DestinationEvidence`, `PublishAttemptOutcome`, `Collision`, `Refusal`) and `CaptureRecord::decode` (`SourceRootEvidence`), built on the relocated authority reader; round-trip tests against `to_canonical_bytes`.

### Phase 4 — boundary dispatch (giwri-cli decider + giwri-engine)

- [x] Engine plumbing: give `Engine` the project root and a `MaterializationCache`; parameterize `invocation_authority()` by cause and executor.
- [x] Fork `decide_inner` on `summon.boundary()` before `effective_runtime` (and before input resolution for Capture); remove the panic path.
- [x] Capture arm: validate refinement (slice-1), `capture_within` at the project root, record with boundary cause + executor, supply the slot via the Capture producer map, mint `resolved` / `execution_failed`. The `file` half of §4's slot law is _(deferred)_ — it needs a `CaptureRecord` shape that can state a non-tree value, which this slice's own no-re-encoding law forbids. A `file` slot terminalizes `execution_failed` naming the mismatch, and a `source` of neither the directory nor the regular-file kind is refused through a typed `CaptureError::UnusableSource` rather than a bare `ENOTDIR` (PR #64 review finding DACT-F1). See `DEFERRED.md`.
- [x] Publish arm: resolve `from` on the ordinary dataflow path, dispatch file/tree through `publish_safe`/`publish_safe_file` over the project-root anchor, apply the mapping function, record with boundary cause + executor.
- [x] Terminal recording via the generalized shared helper; `boundary_terminal` event kind; successor routing verified for all three dispositions; recovery's boundary-resolved row.

### Phase 5 — B4 inspection surface

- [x] `why` (recorded): a `WhyBoundary` view over the Phase-3 decoders — disposition, created/partial paths, ambiguity guidance ("no automatic replay; route diagnosis/Capture/review"), cause, principal, executor. Remove the module-doc claim that the command does not read `PublishAttempt`; reconcile the assertion at `why_execution_command.rs:3838–3845`.
- [x] Awaken summaries: render boundary Activations (no Waking id; created-path count; `publish_ambiguous` guidance).
- [x] Standalone `giwri capture`/`giwri publish` keep sharing the same implementations (by construction).

### Phase 6 — reconciliation and closure

- [x] Reconcile `docs/boundary-summon-semantics.md` §9's closing note, `docs/state-transition-and-dataflow-semantics.md` execution-pending statements, `docs/authored-surface-schema.md:398`'s either/or (record the prohibition), and `docs/principal-and-invocation-provenance.md` (Boundary cause).
- [x] `agent-plans/2026-08-29-boundary-summons-plan.md`: tick B2's deferred half, B3, B4 items completed here; set **Status: Complete** if nothing non-deferred remains.
- [x] `DEFERRED.md`: close "Engine-side execution of boundary Activations" and the containment entry's remainder; update the umbrella "Retire the `effect` binding …" entry to Completed.

### Phase 7 — validation

- [x] `bash scripts/dylint.sh` and `bash scripts/check.sh` (fmt, pedantic clippy `-D warnings`, architecture check, duplication ratchet, full workspace tests, `scripts/coverage.sh`) — fix all failures; `cargo clean` in the worktree before reporting completion.

### Phase 8 — PR #65 BSI-F1 restart truthfulness

- [x] Add restart-shaped red tests for failed Capture and failed Publish boundary Activations: after reopening the substrate, `why boundary` must identify a terminal-only boundary failure rather than claim no boundary crossing occurred.
- [x] Render the terminal-only boundary-failure view from the existing terminal fact, explicitly stating its disposition and that durable failure detail is not recorded; do not widen `TerminalDisposition` or add a record family. _(Superseded 2026-09-03 by `agent-plans/2026-09-03-boundary-failure-record.md`, which the author authorized: the detail is now recorded as the additive `BoundaryFailure` family. The prohibition it states still holds for `TerminalDisposition`, whose bytes are unchanged, and this view remains exactly the answer for a history recorded before that family existed.)_
- [x] Run the full repository gate and mark this plan complete.

## 4. Non-goals and guardrails

- No reuse planning, timeout, retry, sandbox, or Runtime machinery may reach a boundary Summon; the decider must not grow a "just in case" path.
- `publish_ambiguous` is never minted for a pre-mutation refusal and never triggers a second Publish.
- No re-encoding of any existing family: `TerminalDisposition`, `PublishAttempt`, `CaptureRecord`, `ActivationResolution` bodies are byte-stable; association rides the cause. _(The "no new record family" half of this guardrail was lifted by the author for `agent-plans/2026-09-03-boundary-failure-record.md`; the byte-stability half is what it was protecting, and that is preserved — an additive family changes no existing bytes.)_
- The GatherPopulation schema-1 encoding is untouched; boundary Summons are prohibited as expansion templates by this slice's validation.
