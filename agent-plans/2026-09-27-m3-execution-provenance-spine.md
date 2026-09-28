# Plan: M3 durable execution-provenance spine

**Date:** 2026-09-27
**Status:** Not Started
**Scope:** Give each successful `awaken` a durable, inspectable execution root that pins the exact loaded definition and effective entry selection, links the existing admission Capture, and joins every visited Activation and its causal origin to a root ExecutionContinuation. This is the first execution-provenance slice, not a claim that M3 provenance is complete.
**Consumes:** `docs/causal-history-and-convergence-semantics.md`, `docs/workflow-definition-lineage.md`, `docs/definition-bundling-and-continuation-semantics.md`, `docs/definition-revision-store.md`, `docs/execution-identity-and-environment.md`, `docs/principal-and-invocation-provenance.md`, `docs/observation-timing-semantics.md`, `docs/persistence-schema-freeze-requirements.md`, `docs/record-registry-semantics.md`, `docs/crash-and-power-loss-durability-contract.md`, `docs/control-execution-semantics.md`, `docs/boundary-summon-semantics.md`, `docs/authored-surface-schema.md`, `docs/waking-resource-ceiling-semantics.md`, and `docs/roadmap.md`.
**Unblocks:** Durable joins from existing Waking, resolution, boundary, and terminal facts back to one run; an authoritative `why graph-instance` inspection; later continuation/resume and pinned-resource-policy work.
**Does not implement:** Resume or child continuations; mapped expansion, recurrence, or other dynamic control; an analytical cohort/fingerprint subsystem; cross-replica transport or the deferred whole-model convergence fixture; reclamation, telemetry, or new Publish modes.

## 1. Inventory and slice boundary

The record vocabulary reserves `GraphInstance`, `ExecutionContinuation`, and `Activation`, but there are no bodies, digest domains, or production writers for them. `awaken` performs the admission Capture and keeps its observation/tree only in memory, then generates an unrecorded continuation. The scheduler creates Activation IDs, while Waking, input-conflict, resolution, reuse, terminal, and boundary facts refer to those IDs. The `why activation` view can explain some recorded outcomes, but there is no durable Activation fact that identifies the run or explains its selected-entry/edge origin.

Definition identity is already computed (`DefinitionText`, normalized Ritual/fault-overlay/run-metadata digests, and an elaborated-graph digest), but `document_loading::load` discards the source text and `awaken` does not preserve or pin these identities in execution history. `giwri ritual` history is a separate authority: this slice preserves exact loaded source and semantic identities without pretending that content equality establishes a RitualRevision lineage claim. A typed source locator/origin is separate evidence and must make the loaded document joinable to the admission Capture when it is project content.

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

The admission Capture remains an ordinary Capture, but its authority context must identify the GraphInstance-admission cause rather than misstate the operation as a standalone direct Capture. Principal, project, invocation cause, and executor remain distinct. The GraphInstance links the Capture as admission evidence; the schema distinguishes that evidentiary link from causal ordering so it cannot invent a causal cycle. Standalone Capture remains direct and standalone. A refused admission creates no GraphInstance, continuation, or Activation, and the current no-CAS-write-on-refusal guarantee remains intact.

The GraphInstance schema must pin exact authored source bytes, a typed locator for the loaded document and its available source-origin evidence, the authored-domain/elaborated identities, the resolved entry selection (including the automatically selected sole entry), the admission Capture observation/tree, and the versioned non-secret execution-configuration snapshot needed to interpret this invocation. Project attribution is recovered through the Capture reference rather than duplicated on GraphInstance. For a project-relative source, record whether the path is represented in the admission Capture tree; when present, retain the exact typed tree path/value reference and whether its bytes match the loaded `DefinitionText`. A missing or differing Capture value is reported as such, not treated as the loaded source. Retain the Git revision/status evidence observed by that Capture as Capture-time project provenance only. Any supported source outside the project tree needs an explicit honest locator variant; do not persist executor-local absolute paths as portable run configuration or infer origin from digest equality.

### Canonical run-root field ownership

Freeze the closed field set before writing tests. The GraphInstance is an observation/provenance record, not a second copy of every fact reachable from it:

| Fact | Canonical owner and rule |
| --- | --- |
| Exact loaded source bytes, source locator, source/document identity, normalized authored-domain identities, and elaborated graph identity | Definition content plus GraphInstance pins; keep content identity, semantic identity, source-origin evidence, and any correspondence to the later admission Capture tree distinct. |
| Project identity, Capture tree, grant/reserved/source-root evidence, Git provenance when observed, and initiating principal/invocation/executor authority context | Admission `CaptureRecord`; its required `AuthorityContext.project` is the canonical ProjectId owner. GraphInstance references the exact Capture observation and tree. The Capture cause identifies instance admission, not a standalone invocation or boundary Activation. |
| Effective selected entries, closed effective non-secret invocation configuration, execution-resource defaults, and fault-treatment identity needed to interpret this run | GraphInstance, using the existing `EffectiveConfiguration` domain where applicable. Include behavior-affecting values and their schema/version; keep run-observation facts out of its comparability digest. |
| Start timestamp, coarse executor profile, and GIWRI/runtime version | GraphInstance, with exact versioned representation; do not infer from a later binary or duplicate them across records. |
| Per-Waking effective ceilings, Runtime realization, and physical outcome | Existing Waking/RuntimeResolution/result records; GraphInstance may reach them by typed references but does not duplicate them. |
| Secrets, executor-local absolute paths, machine-local `unmapped` policy, and other host-only refusal policy | Never enter portable GraphInstance/configuration identity. Distinguish this host policy from the versioned execution-resource defaults pinned above. |

The initial admission Capture's own timestamp and executor identity remain Capture facts; the GraphInstance's start timestamp, coarse executor profile, and GIWRI/runtime version describe the run-root observation. This slice does not implement resume or a configurable resource-policy interface: it pins only the current versioned, non-secret execution-resource defaults, leaving any override surface and resume consumer to the downstream resource-policy plan.

Each Activation record must identify its own Activation ID, root continuation, Summon, and the invocation-time reason it exists: a zero-incoming root records the pinned entry-selection decision (selected or not, including explicit versus automatic sole-entry selection); otherwise it records the full set of incoming declared edges used by the scheduler's AND-join. The selected/not-selected value may be derived from the pinned GraphInstance selection and the root Summon, but must never be inferred from current Ritual contents or scheduler order. For every incoming edge, preserve its source Activation and whether that source satisfied the join, or preserve the exact typed facts from which that state is derived. A skipped join must remain explainable from pinned definition and recorded facts. Record this before any per-Activation pre-Waking work, including for skipped, input-conflicted, boundary, reused, and no-Waking outcomes. Derive no causality from UUID, timestamp, insertion order, or a reconstructed current Ritual.

## 2. Implementation checklist

### Step 1 — contract tests first (red)

- [ ] Add closed-shape codec and digest-domain tests for canonical `GraphInstance`, `ExecutionContinuation`, and `Activation` bodies. Cover valid round-trip, missing/unknown/ill-typed members, wrong digest domain, and reference-family validation.
- [ ] Add storage/registry tests proving identical copied records are idempotent and same-ID/different-body records fail as integrity errors; inject interruption/recovery around root admission and prove the registry exposes neither GraphInstance nor root continuation, or both.
- [ ] Add `awaken` integration tests asserting one GraphInstance and one root continuation are recorded only after successful admission Capture; the GraphInstance references the exact Capture record and tree; the Capture records instance-admission cause while standalone Capture remains direct and creates no execution-family records.
- [ ] Add refusal tests asserting refused admission writes no CAS objects—including the source `DefinitionText` value—or execution records. Preserve the existing `unmapped = "refuse"` test boundary while ensuring all non-Capture preserves wait until admission Capture has fully succeeded.
- [ ] Add traversal/engine tests for selected entry origin, automatic sole-entry selection, explicit multi-entry selection with an unselected root that is durably skipped, AND-join predecessor links, a mixed fan-in with one activated and one non-activated source, skipped Activations, and the cases with no Waking (input conflict, boundary, reuse substitution). Assert every visited Activation has exactly one durable Activation body before its downstream per-Activation records and that `why` can explain an unselected root and skipped join from recorded facts.
- [ ] Add a provenance query test that can read the run root, project attribution through its exact Capture reference, exact source snapshot, and typed source locator/origin join from retained store/registry state after the original Ritual file is changed or unavailable; the query must not re-elaborate that working file to answer historical questions.
- [ ] Add positive identity tests for every behavior-affecting field in the run-root ownership table, including automatic sole-entry selection and the effective execution-resource defaults; add negative assertions that secret values, machine-local refusal policy, and executor-local absolute paths do not enter the GraphInstance/configuration body.

### Step 2 — freeze and implement the typed record schema

- [ ] Define canonical bodies and stable schemas for the three reserved record families, with UUIDv7 observation IDs and explicit typed references. Add the three digest domains (the existing `EffectiveConfiguration` domain may be used for the field set frozen above; do not create a second identity domain for it).
- [ ] Preserve the loaded source bytes in memory through `document_loading::Loaded`; after admission Capture succeeds, store them under the existing `DefinitionText` identity, and pin the existing `DocumentIdentity` domain digests plus `elaborated_graph_digest` in the GraphInstance body. If the source path appears in the captured tree, compare and retain the exact relation to the loaded bytes.
- [ ] Implement the effective non-secret invocation/configuration snapshot's canonical encoding from the ownership table. Reuse the existing `EffectiveConfiguration` domain and document each field's versioned representation and typed canonical owner; keep the admission-Capture authority context and per-Waking execution envelope in their existing record families.
- [ ] Define root-continuation encoding with its GraphInstance reference and no parent/frontier, leaving the schema capable of explicit parent/frontier references without implementing resume.
- [ ] Extend decoder, registry, record-kind exhaustiveness, domain validation, and the relevant architecture/schema checks for the new bodies.

### Step 3 — write the run root and causal Activation facts

- [ ] After admission Capture succeeds, preserve the DefinitionText/effective-configuration values and both root-record bodies, then atomically admit one GraphInstance and its root ExecutionContinuation in a single RecordRegistry transaction before traversal can make an entry Activation eligible. No CAS preserve of run/source state may precede successful Capture. If either root record cannot be admitted, do not begin traversal; recovery must expose neither authoritative record or both.
- [ ] Extend scheduler-to-decider context so each visit carries its entry-selection decision (including an unselected root) or full predecessor-edge origin; do not reconstruct it later from visitation order.
- [ ] Record one Activation body before that visit's existing input resolution, boundary crossing, reuse planning, or Waking authorization. Ensure the Activation ID used by existing facts is the same ID in that body.
- [ ] Preserve the current atomicity/durability groups for Capture, RuntimeResolution, Waking, WakingResult, resolution, reuse, and terminal facts. The new root records establish references; they must not weaken existing preserve-before-record or action-after-authority boundaries.
- [ ] Leave the GraphInstance absent on admission refusal and preserve the existing standalone Capture semantics.

### Step 4 — make the root inspectable from recorded facts

- [ ] Add `giwri why graph-instance <id>` with human and machine-readable output for pinned definition identities, typed source locator/origin and its captured/absent/different-byte relation, effective selection/configuration, project attribution via the admission Capture link, root continuation, root timing/executor/version facts, and recorded Activation origins/outcomes; assert unknown/missing fields are reported as incomplete history rather than inferred.
- [ ] Build the explanation from authoritative record bodies and their typed references, not from the current Ritual, latest project files, timestamps, UUID ordering, or scheduler insertion order. Report missing or malformed referenced facts as integrity/incomplete-history errors rather than guessing.
- [ ] Extend `why activation`/existing execution explanations with the owning continuation and GraphInstance link when the complete recorded chain exists; preserve honest behavior for older histories without these records.
- [ ] Test unknown IDs, wrong-family references, absent legacy links, duplicate compatible records, and same-ID/different-body integrity failures.

### Step 5 — documentation and full validation

- [ ] Update the execution-provenance/identity docs and roadmap to state exactly what this slice pins, how root/Activation causality is represented, and which M3 obligations remain. Keep lineage claims separate from exact-content identity.
- [ ] Run the repository architecture checks, formatting, pedantic Clippy with warnings denied, full workspace tests, and `scripts/coverage.sh`; fix failures without lowering coverage thresholds. Run the full gate in the disposable worktree with adequate disk headroom, then `cargo clean` after the final gate.

## 3. Acceptance boundaries

- The `GraphInstance` is the durable join from project admission Capture and the exact loaded definition source to every Activation; the root continuation is explicit even though this slice creates no child continuations.
- Every visited Activation is durable even when no Waking exists, and its origin is stated as a selection or graph-edge relationship rather than inferred from neighboring timestamps or record order.
- Exact definition preservation may remain unbound to a RitualRevision; no lineage or authorship is inferred from digest equality. Source location/origin is an independently typed observation and must not be guessed from content correspondence.
- Local project grants and the admission Capture are retained through the existing Capture record/tree. Machine-local `unmapped` behavior and secret material do not become portable run configuration.
- Existing direct standalone Capture and refusal guarantees do not change.
- Compatible identity union and duplicate idempotence are exercised for these record bodies; this does not discharge the separately deferred three-replica whole-model convergence fixture.
- This slice does not complete M3: analytics, repeated cross-replica import/merge, telemetry, reclamation, and Publish expansion remain separately sequenced work.

## Review history

### Round 1 — findings and fold

The plan inventory was drafted against `origin/main` `60d0b842` (PR #120). The exact reviewed plan snapshot was local commit `c845341df00571f4d03a10743955734c6e5134c0`; its content hash was `sha256:d763756f3ff27666cc89b8b0fedc7b6a800159f0345f8a9f2462cfb3ce0cc242` and its review-content hash was `sha256:e0ab53b7af847801ef9ffc3fa2ec54b92c181648c4ee7c9336c8fcd9efac8224`. The immutable candidate-independent round record is [`0001-33488d25702502e4094617937af2dde19f7520a692515a6b3d457e60eac0c6c7.json`](2026-09-27-m3-execution-provenance-spine.review/0001-33488d25702502e4094617937af2dde19f7520a692515a6b3d457e60eac0c6c7.json). Reviewer metadata reports Codex; the exact model is not exposed in this session, and there is no Waking identity.

Before folding the six `should-fix` and two `minor` findings, the following alternatives were considered:

| Finding | Options considered | Fold choice and reason |
| --- | --- | --- |
| Source origin | Add a typed source locator/origin; instead require every source to be a project-granted relative path and refuse other paths; or defer origin because exact bytes survive. | Add the typed locator and an honest outside-tree variant. This records the user's actual source relationship without turning content equality into provenance or imposing an unsupported path restriction. |
| GraphInstance/root atomicity | One RecordRegistry transaction; admit independently and repair/interpret partial roots later; or defer a root continuation. | One transaction after Capture. The accepted every-instance-has-continuation invariant and all-or-none registry recovery rule make partial admission invalid, not a recoverable execution state. |
| Admission Capture cause | Keep `direct`; tag Capture with the later GraphInstance record as if the record itself caused it; or represent the admission operation as a typed cause distinct from the GraphInstance-to-Capture evidence link. | Use the explicit instance-admission cause and distinct typed link roles. This preserves principal/invocation/executor independence and the required cause while preventing a false direct-Capture claim or causal-cycle inference. |
| AND-join origin | Store successful predecessor edges only; rederive all edges from pinned graph and terminal facts; or record all incoming edges with source Activation references and their join status/derivation. | Preserve every declared incoming edge and its source Activation/state evidence. Successful parents alone cannot explain a skip; deriving is acceptable only from pinned, authoritative records. |
| Configuration boundary | Freeze field ownership before tests and test both inclusion and exclusion; serialize the entire authored/project document; or postpone membership until after tests. | Freeze a canonical ownership table before tests, with one positive assertion per behavior-affecting member and explicit exclusions. Pin today's versioned resource-default values here, but leave configurable override policy and resume to the downstream pinned-resource-policy plan. Whole-document serialization leaks non-execution/host data; postponement cannot yield meaningful contract tests. |
| Run-root context | Pin timestamp, executor/profile, and version in a canonical root owner; defer them to a later slice and narrow `why`; or infer them from current process/Waking data. | Name their single durable owners now and have `why` read those facts. The architecture calls for these immutable run dimensions, and inference from later executors or partial Wakings is not evidence. |
| Review layout | Add a final strippable history section and move baseline/round details there; leave archaeology inline; or omit the review record from the plan. | Add this final section. It preserves a standalone execution plan while retaining reproducible review evidence. |
| Governing documents | Name the exact provenance, Capture, continuation, persistence, timing, control, and roadmap documents; retain the vague capture-boundary reference; or rely on the repo-wide index alone. | Name the exact consumed documents. This lets the implementer resolve conflicts at the point of use and prevents a generic label from hiding a governing contract. |

The review kept exact source retention distinct from definition-history lineage: exact bytes and semantic identities can preserve an unbound definition; the lineage contract does not require every preserved definition payload to become a `RitualRevision`. The remaining question is whether a GraphInstance should additionally retain an optional typed link to an explicitly selected RitualRevision. The reviewer recommends an optional link only when explicit project history authority selects it, with no auto-import and no origin inferred from digest equality; maintainer decision is pending.

Convergence assessment: 8 findings (6 `should-fix`, 2 `minor`), 23 checklist items, no measured premises, no premise failures, and no prior round from which to measure second-order share or trend. The source-origin, atomicity, Capture-cause, join-explanation, config-membership, and root-context decisions should each be rechecked as possible sources of second-order defects. Recommendation: another round after this fold; do not freeze or execute the plan yet. The unresolved RitualRevision-link question should be settled before a converged verdict.

### Round 2 — findings and fold

The exact reviewed plan snapshot was commit `a60327ad7e68df334800732a398d6c1d146140e9`; its content hash was `sha256:3f1b0b5272412736b2e960f25de36904bb67dcf31734bd5e31f8e138b2f46d4a` and its review-content hash was `sha256:1727d6acb4e5fcc3c968e49fffd52ec1e1fd9f8d462d7f0114c55d319fa81940`. The immutable round record is [`0002-f80373b5290770e35117487a7dd3fb833d2506acc3e63a4c52253bc9a3cbfa11.json`](2026-09-27-m3-execution-provenance-spine.review/0002-f80373b5290770e35117487a7dd3fb833d2506acc3e63a4c52253bc9a3cbfa11.json). Round 2 resolved all eight Round 1 findings; it found three new findings.

Before editing, the responder checked each premise and compared these options:

| Finding | Options considered | Fold choice and reason |
| --- | --- | --- |
| Unselected root origin | Store an explicit selected/unselected bit per Activation; derive it from the GraphInstance's pinned selection and root Summon; or omit unselected roots from Activation history. | Treat every root visit as an entry-selection decision and derive selected/not-selected from the already-pinned selection. This avoids duplicating the selection fact while preserving the scheduler's skipped Activation; omitting it contradicts the observed traversal. |
| No CAS writes on refused admission | Defer all run/source CAS preserves until Capture succeeds; stage source bytes in a non-CAS spool then preserve after Capture; or preserve early and tolerate orphan DefinitionText on refusal. | Keep source loading in memory and defer every non-Capture preserve until Capture succeeds. A spool is unnecessary for the small definition input, and early durable content contradicts the explicit refusal guarantee. |
| Source path versus Capture tree | Require every direct source path to be covered by the Capture grant; record a path plus captured/not-captured and exact byte-correspondence state; or assume a project-relative path is present and identical in the captured tree. | Preserve the existing direct-path interface and grant boundary: record the source path, whether it appears in `project.capture`, and, when it does, whether its bytes equal the loaded DefinitionText. The path and Capture-time project provenance remain distinct; do not expand authority or claim a match that was never observed. |

The path/capture relation is checked against the neighboring capture-boundary contract: a bound `[ritual.<alias>].path` must be covered by the explicit project grant, while a direct `awaken <path>` is a positional document input and must not silently widen that grant. Git revision/status remains the Capture's project-root observation, not proof that the loaded document bytes came from that commit.

Convergence assessment: Round 2 transitioned 8 prior findings to resolved and added 3 (2 `should-fix`, 1 `blocking`); the checklist remains 23 items. One of three new findings (source-path/Capture relation) concerns text added in the previous fold, for a provisional second-order share of one third. No premise failures or measurement-dependent questions were found. Findings per decision remain below the process's three-finding signal; plan size is stable. Recommendation: fold these three findings, then run another full round. Do not freeze or execute while the refusal-ordering blocker remains. The optional RitualRevision-link question remains pending maintainer direction.

### Round 3 — finding and fold

The exact reviewed plan snapshot was commit `189d75bc4f6aa84cb08dd02ff1ef8e608ea209ca`; its content hash was `sha256:8ec6ac5e2ad5d1a65ea7ba9786bff1be6723bd5127981d2e99aa7649586ab3e7` and its review-content hash was `sha256:c658b9f70f4a6c897368be5995b6ca2921d630bf0034f3b949c0565c5618ceca`. The immutable round record is [`0003-d14b3c5d208e926ceef9660d6801784db8a686da5bdd5b76c872422c0b6ba51b.json`](2026-09-27-m3-execution-provenance-spine.review/0003-d14b3c5d208e926ceef9660d6801784db8a686da5bdd5b76c872422c0b6ba51b.json). Round 3 resolved the three Round 2 findings and raised one new finding about the canonical ProjectId owner.

Before editing, the responder considered: (a) keep ProjectId only in Capture's required `AuthorityContext` and reach it through the GraphInstance's Capture reference; (b) duplicate it on GraphInstance but freeze an equality and corruption-detection invariant; or (c) derive it from the current `giwri.toml` at query time. The fold chooses (a): the accepted provenance law makes project attribution a join, the Capture is already authoritative, and a mutable manifest must not answer a historical query. If a future index requires a denormalized copy, that is an explicit schema optimization with a mismatch check, not an independent identity.

Convergence assessment: Round 3 resolved all 3 Round 2 findings and added 1 `should-fix`; the checklist remains 23 items. The single new finding is second-order (1/1) and exposed a duplicate-owner error in the field table. The denominator is small, but the response-options step did not prevent this fold defect; the next pass should audit the ownership table for other double-homed facts rather than add more fields. No premise failures or unmeasured premises were found. Recommendation: fold this correction and run another full review; do not freeze yet. The optional RitualRevision-link question remains pending maintainer direction.
