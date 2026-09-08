# Plan: boundary Summons — first-class Capture and Publish authoring at the mutable/immutable boundary

**Date:** 2026-08-29
**Status:** Complete
**Scope:** Implement the accepted boundary-Summon architecture at `giwri_schema = "0.3.0"`: retire the path-shaped `effect` binding; preserve `project.capture` as the GraphInstance-admission Capture; add explicit Capture Summons that only refine the project Capture grant; add safe/create-only Publish Summons as engine-side dataflow sinks with control outcomes; and add the terminal `publish_ambiguous` disposition for uncertain partial publication. Boundary Summons never launch a payload or enter the Waking sandbox.
**Consumes:** `docs/boundary-summon-semantics.md`, `docs/boundary-summon-expansion-template-decision.md`, `docs/effect-authority-semantics.md`, `docs/waking-host-filesystem-boundary.md`, `docs/state-transition-and-dataflow-semantics.md`, `docs/portable-tree-and-effect-semantics.md`, the existing `giwri-engine::capture` / `publish_safe` / `CaptureRecord` / `PublishAttempt` machinery, `docs/principal-and-invocation-provenance.md`, and the pre-1.0 compatibility policy.
**Unblocks:** complete Ritual descriptions of mutable filesystem ingress/egress; a Vigil before publication; later causal Capture observations inside a graph; deletion of legacy `BindingKind::Effect`; and a first-class `publish_ambiguous` outcome without conflating Publish with Waking effects.
**Does not implement:** merge/force Publish execution or an authored `mode` field; non-filesystem Waking effect interfaces; Capture/Publish outside project authority; remote-executor boundary Summons; direct host filesystem inside a Waking; lore names; Capture/Publish codec changes; tree-identity changes.

## 1. Accepted semantic shape

The architecture is frozen in `docs/boundary-summon-semantics.md`.

```text
GraphInstance admission
    -> one project Capture under giwri.toml [capture]
    -> project.capture pinned before entries run

explicit Capture Summon
    -> later mutable observation
    -> must refine project Capture authority
    -> one immutable file/tree slot

command Summon
    -> Runtime + private filesystem bindings
    -> Waking

Publish Summon
    -> one immutable input
    -> safe/create-only engine transition
    -> no value slots
    -> control outcomes allowed
    -> resolved | execution_failed | publish_ambiguous
```

Future merge/force Publish owns its preservation Capture internally. No graph author must wire a Capture predecessor to make destructive publication safe.

## 2. Important corrections to the superseded draft

- `project.capture` is **not** a lazy hidden Capture Summon and is not performed on first reference. It is GraphInstance admission state, captured once before entries become eligible.
- A Capture Summon is **not entry-only**. It may be an entry or a later causal observation.
- Project `[capture]` remains the maximum authority. Explicit Capture Summons refine it and can never widen or bypass project exclusions.
- Capture include/exclude syntax remains the existing path-scope algebra. No glob syntax is introduced.
- Publish is a **dataflow sink**, not a control-flow leaf: it has no slots/value outputs but may route terminal control outcomes.
- The ambiguity disposition is `publish_ambiguous`, not `effect_ambiguous`.
- `0.3.0` exposes safe/create-only Publish only. No `mode` key is accepted until another mode exists.
- Safe Publish does not need a pre-Publish Capture because it cannot overwrite/delete existing state.
- Future merge/force modes perform their own preservation Capture as an internal durable part of the Publish transition.
- `.git` joins `.giwri` and engine-private state as an invalid Capture/Publish target; execution containment must be race-resistant rather than check-then-use path validation.
- Future merge/force Publish remains engine-side and therefore does not reopen Waking supplementary-group/credential provenance.
- Capture and Publish are not expansion-template action kinds in `0.3.0`; `GatherPopulation` schema 1 therefore remains unchanged.

## 3. Implementation sequence

Every implementation slice is red-first. Do not begin B1 or later without explicit user authorization. The Rust gate is `scripts/architecture-check.sh`, `cargo fmt --all --check`, pedantic Clippy with warnings denied, the workspace test suite, and `scripts/coverage.sh`.

### B0 — architecture/documentation freeze — completed by explicit documentation authorization

- [x] Add `docs/boundary-summon-semantics.md` as the normative owner of GraphInstance admission Capture, explicit Capture Summons, Publish Summons, `publish_ambiguous`, project Capture authority, and preservation Capture inside destructive Publish.
- [x] Reconcile `effect-authority-semantics.md`, `waking-host-filesystem-boundary.md`, `state-transition-and-dataflow-semantics.md`, `authored-surface-schema.md`, and `principal-and-invocation-provenance.md`.
- [x] Reconcile persistence vocabulary with `publish_ambiguous` and record the remaining GatherPopulation encoding consequence as an implementation/schema gate rather than silently changing a frozen content-identity encoding.
- [x] Correct the payload-user-identity plan so merge/force Publish does not reopen Waking credential provenance.
- [x] Index the new normative document in `CLAUDE.md` and update `DEFERRED.md`.

### B1 — authored surface `0.3.0`

- [x] Write parser/normalization tests first for three-way `command` / `capture` / `publish` exclusivity; boundary-Summon forbidden fields; Capture slot cardinality/kind; Publish no-slots rule; `publish.from`; project-relative paths and reserved-path refusals; explicit Capture refinement of the project `[capture]` grant; absence of a `mode` key; retirement of `binding.kind = "effect"`; and ordinary refusal of `0.2.3` under the `0.3.0` build.
- [x] Add the `0.3.0` `SCHEMA_TABLE` row moving only the Ritual domain; remove `BindingKind::Effect` and its canonical case; introduce normalized Capture/Publish Summon kinds; re-pin Ritual-definition fixtures.
- [x] Regenerate fixtures/examples/worked example under `0.3.0`, using valid path-scope Capture syntax and a Vigil before safe Publish.
- [x] Run the slice gate.

### B2 — GraphInstance admission and elaboration

- [x] Write tests first proving GraphInstance admission Capture occurs exactly once before any entry Activation, is independent of first reference/scheduler order, pins `project.capture`, and prevents graph execution when admission Capture cannot be recorded.
- [x] Write graph tests for explicit Capture Summons as entry or later nodes, fresh Capture per Activation, project-grant refinement, Publish as a no-slot dataflow sink with permitted control successors, and prohibition on automatic Publish-to-Publish recovery from `publish_ambiguous`. The graph-level half landed on PR #52; the execution half landed with `agent-plans/2026-09-03-boundary-summon-execution.md`, which proves a fresh observation per Activation and a refused widening selection against the real decider.
- [x] Remove `Origin::External`, generic effect scope/refinement participation, effect `ScopeGrant` conversion, and effect contribution to `ambiguous_retry`; derive Waking ambiguity only from Runtime effect-capable authority plus future typed interfaces.
- [x] Run the slice gate.

### B3 — boundary execution and provenance

- [x] Write executor tests first: explicit Capture performs a fresh authorized observation and resolves one file/tree slot; safe Publish creates absent destinations, refuses collisions without mutation, records partial progress, and yields `publish_ambiguous` when complete external state cannot be established. A `file` slot is refused as `execution_failed` rather than resolved — see `DEFERRED.md`.
- [x] Prove project-root and reserved-path containment against symlink/path races using a race-resistant descriptor-relative mechanism rather than check-then-use canonicalization. Both crossings resolve through `crates/giwri-engine/src/anchored_walk.rs`, anchored at the project root, and a boundary Summon's project-relative `CapturePattern` cannot spell anything outside it.
- [x] Thread existing Capture/Publish implementations through boundary Activations rather than reimplementing codecs; record Activation cause, principal/authority context, and executor identity; create no Waking.
- [x] Run the slice gate.

### B4 — persistence, inspection, examples, final reconciliation

- [x] Widen the generic terminal-disposition persistence model with `publish_ambiguous` and give PublishAttempt/Activation resolution an exact durable association. The association rides the recorded `InvocationCause::Boundary`, so no record family gained a member and none was re-encoded.
- [x] Before changing `GatherPopulation` canonical encoding, decide whether Capture/Publish Summons may be expansion templates. `0.3.0` freezes both boundary action kinds out of expansion templates, so schema-1 GatherPopulation remains unchanged; see `docs/boundary-summon-expansion-template-decision.md`.
- [x] Extend `why` and awaken summaries for admission Capture and boundary Activations, including established partial-Publish progress and `publish_ambiguous` operator guidance. `giwri why boundary <activation>` explains one crossing from its own record.
- [x] Keep standalone `giwri capture` / `giwri publish` as direct operations sharing the same underlying implementation. They call `giwri_engine::capture` and `giwri_engine::publish_safe*` exactly as a boundary Activation does; only the recorded cause and executor differ.
- [x] Ship an example where instance `project.capture` feeds work, a later explicit Capture demonstrates causal re-observation, and selected immutable artifacts pass a Vigil before Publish.
- [x] Reconcile the docs against landed implementation, move the reserved `0.3.0` row into the published mapping table, mark the DEFERRED entry complete, and run the full repository gate.

## 4. Deferred adjacent work

- merge/force Publish execution and the future authored mode vocabulary;
- the mutation codec/private intent-flag work already tracked in `DEFERRED.md`;
- Capture/Publish outside project authority;
- remote-executor boundary operations;
- typed non-filesystem Waking effects;
- direct external host filesystem objects inside a Waking;
- lore naming.
