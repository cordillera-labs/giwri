# Plan: M3 durable execution-provenance spine

**Date:** 2026-09-27
**Status:** Not Started
**Scope:** Give each successful `awaken` a durable, inspectable execution root that pins the exact loaded definition and effective entry selection, links the existing admission Capture, and joins every visited Activation and its causal origin to a root ExecutionContinuation. This is the first execution-provenance slice, not a claim that M3 provenance is complete.
**Consumes:** `docs/causal-history-and-convergence-semantics.md`, `docs/workflow-definition-lineage.md`, `docs/definition-bundling-and-continuation-semantics.md`, `docs/execution-identity-and-environment.md`, `docs/persistence-schema-freeze-requirements.md`, and the current capture-boundary contract.
**Unblocks:** Durable joins from existing Waking, resolution, boundary, and terminal facts back to one run; an authoritative `why graph-instance` inspection; later continuation/resume and pinned-resource-policy work.
**Does not implement:** Resume or child continuations; mapped expansion, recurrence, or other dynamic control; an analytical cohort/fingerprint subsystem; cross-replica transport or the deferred whole-model convergence fixture; reclamation, telemetry, or new Publish modes.

## 1. Inventory and slice boundary

On `origin/main` at `60d0b842` (PR #120), the record vocabulary reserves `GraphInstance`, `ExecutionContinuation`, and `Activation`, but there are no bodies, digest domains, or production writers for them. `awaken` performs the admission Capture and keeps its observation/tree only in memory, then generates an unrecorded continuation. The scheduler creates Activation IDs, while Waking, input-conflict, resolution, reuse, terminal, and boundary facts refer to those IDs. The `why activation` view can explain some recorded outcomes, but there is no durable Activation fact that identifies the run or explains its selected-entry/edge origin.

Definition identity is already computed (`DefinitionText`, normalized Ritual/fault-overlay/run-metadata digests, and an elaborated-graph digest), but `document_loading::load` discards the source text and `awaken` does not preserve or pin these identities in execution history. `giwri ritual` history is a separate authority: this slice must preserve an unbound definition snapshot without pretending that content equality establishes a RitualRevision lineage claim.

The slice is complete when a successful fresh `awaken` has a traversable chain:

```text
GraphInstance
├── exact source + semantic definition identities
├── effective selected entries
├── admission Capture observation + tree
└── root ExecutionContinuation
    └── Activation(s), with explicit selected-entry or predecessor-edge origin
        └── existing execution facts (Waking, resolution, disposition, etc.)
```

The admission Capture remains an ordinary Capture with its existing direct authority context. It is not relabeled as a GraphInstance-caused Capture: the GraphInstance is admitted only after that Capture succeeds and explicitly references its observation and tree. Standalone Capture remains standalone. A refused admission creates no GraphInstance, continuation, or Activation, and the current no-CAS-write-on-refusal guarantee remains intact.

The GraphInstance schema must pin exact authored source bytes and the current authored-domain/elaborated identities, the resolved entry selection (including the automatically selected sole entry), the project identity, the admission Capture observation/tree, and the versioned non-secret execution-configuration snapshot needed to interpret this invocation. Freeze that snapshot's closed field set against the current execution/definition semantics: include values that change behavior; never include secret values, executor-local paths, or machine-local policy. Do not claim that a mutable working file or a content digest alone proves historical origin. Keep definition-history lineage association optional/unclaimed in this slice; exact bytes and semantic identities are preserved without minting a RitualRevision.

Each Activation record must identify its own Activation ID, root continuation, Summon, and the invocation-time reason it exists: selected entry, or the explicit immediate predecessor Activation/edge set used by the scheduler's AND-join. Record this before any per-Activation pre-Waking work, including for skipped, input-conflicted, boundary, reused, and no-Waking outcomes. Derive no causality from UUID, timestamp, insertion order, or a reconstructed current Ritual.

## 2. Implementation checklist

### Step 1 — contract tests first (red)

- [ ] Add closed-shape codec and digest-domain tests for canonical `GraphInstance`, `ExecutionContinuation`, and `Activation` bodies. Cover valid round-trip, missing/unknown/ill-typed members, wrong digest domain, and reference-family validation.
- [ ] Add storage/registry tests proving identical copied records are idempotent and same-ID/different-body records fail as integrity errors.
- [ ] Add `awaken` integration tests asserting one GraphInstance and one root continuation are recorded only after successful admission Capture; the GraphInstance references the exact Capture record and tree; standalone Capture still creates no execution-family records.
- [ ] Add refusal tests asserting refused admission writes no CAS objects or execution records. Preserve the existing `unmapped = "refuse"` test boundary while adding no run-record writes before admission succeeds.
- [ ] Add traversal/engine tests for selected entry origin, automatic sole-entry selection, explicit multi-entry selection, AND-join predecessor links, skipped Activations, and the cases with no Waking (input conflict, boundary, reuse substitution). Assert every visited Activation has exactly one durable Activation body before its downstream per-Activation records.
- [ ] Add a provenance query test that can read the run root and source snapshot from retained store/registry state after the original Ritual file is changed or unavailable; the query must not re-elaborate that working file to answer historical questions.
- [ ] Add negative assertions that secret values, machine-local policy, and executor-local paths do not enter the GraphInstance/configuration body.

### Step 2 — freeze and implement the typed record schema

- [ ] Define canonical bodies and stable schemas for the three reserved record families, with UUIDv7 observation IDs and explicit typed references. Add the three digest domains (the existing `EffectiveConfiguration` domain may be used for the closed non-secret configuration value; do not create a second identity domain for it).
- [ ] Preserve the loaded source bytes through `document_loading::Loaded`; store them under the existing `DefinitionText` identity, and pin the existing `DocumentIdentity` domain digests plus `elaborated_graph_digest` in the GraphInstance body.
- [ ] Define the effective non-secret invocation/configuration snapshot's exact closed field set and canonical encoding. Reuse the existing `EffectiveConfiguration` domain. Document which values are pinned versus already retained on Capture/Waking/boundary records, and explicitly exclude secrets, host-local paths, and machine-local policy.
- [ ] Define root-continuation encoding with its GraphInstance reference and no parent/frontier, leaving the schema capable of explicit parent/frontier references without implementing resume.
- [ ] Extend decoder, registry, record-kind exhaustiveness, domain validation, and the relevant architecture/schema checks for the new bodies.

### Step 3 — write the run root and causal Activation facts

- [ ] After admission Capture succeeds, create and durably admit one GraphInstance and its root ExecutionContinuation before traversal can make an entry Activation eligible. If either record cannot be admitted, do not begin traversal.
- [ ] Extend scheduler-to-decider context so each visit carries its explicit selected-entry or predecessor-edge origin; do not reconstruct it later from visitation order.
- [ ] Record one Activation body before that visit's existing input resolution, boundary crossing, reuse planning, or Waking authorization. Ensure the Activation ID used by existing facts is the same ID in that body.
- [ ] Preserve the current atomicity/durability groups for Capture, RuntimeResolution, Waking, WakingResult, resolution, reuse, and terminal facts. The new root records establish references; they must not weaken existing preserve-before-record or action-after-authority boundaries.
- [ ] Leave the GraphInstance absent on admission refusal and preserve the existing standalone Capture semantics.

### Step 4 — make the root inspectable from recorded facts

- [ ] Add `giwri why graph-instance <id>` with human and machine-readable output for the pinned definition identities/source availability, effective selection/configuration, project/admission Capture link, root continuation, and recorded Activation origins/outcomes.
- [ ] Build the explanation from authoritative record bodies and their typed references, not from the current Ritual, latest project files, timestamps, UUID ordering, or scheduler insertion order. Report missing or malformed referenced facts as integrity/incomplete-history errors rather than guessing.
- [ ] Extend `why activation`/existing execution explanations with the owning continuation and GraphInstance link when the complete recorded chain exists; preserve honest behavior for older histories without these records.
- [ ] Test unknown IDs, wrong-family references, absent legacy links, duplicate compatible records, and same-ID/different-body integrity failures.

### Step 5 — documentation and full validation

- [ ] Update the execution-provenance/identity docs and roadmap to state exactly what this slice pins, how root/Activation causality is represented, and which M3 obligations remain. Keep lineage claims separate from exact-content identity.
- [ ] Run the repository architecture checks, formatting, pedantic Clippy with warnings denied, full workspace tests, and `scripts/coverage.sh`; fix failures without lowering coverage thresholds. Run the full gate in the disposable worktree with adequate disk headroom, then `cargo clean` after the final gate.

## 3. Acceptance boundaries

- The `GraphInstance` is the durable join from project admission Capture to every Activation; the root continuation is explicit even though this slice creates no child continuations.
- Every visited Activation is durable even when no Waking exists, and its origin is stated as a selection or graph-edge relationship rather than inferred from neighboring timestamps or record order.
- Exact definition preservation may remain unbound to a RitualRevision; no lineage, authorship, or transport provenance is inferred from digest equality.
- Local project grants and the admission Capture are retained through the existing Capture record/tree. Machine-local `unmapped` behavior and secret material do not become portable run configuration.
- Existing direct standalone Capture and refusal guarantees do not change.
- Compatible identity union and duplicate idempotence are exercised for these record bodies; this does not discharge the separately deferred three-replica whole-model convergence fixture.
- This slice does not complete M3: analytics, repeated cross-replica import/merge, telemetry, reclamation, and Publish expansion remain separately sequenced work.
