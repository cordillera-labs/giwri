# Plan: boundary Summons — first-class Capture and Publish authoring at the mutable/immutable boundary

**Date:** 2026-08-29
**Status:** Not Started
**Scope:** Give the Ritual authored surface first-class Summon-level syntax for the two engine-side transitions that cross between the mutable host filesystem and immutable GIWRI state — **Capture** (mutable → immutable) and **Publish** (immutable → mutable) — as a third authoring dimension distinct from filesystem bindings (which describe the private Waking view) and Runtime capabilities (which describe ambient payload authority). These *boundary Summons* are graph nodes executed by the engine with the invoker's real host credentials; they never launch a payload, never enter a sandbox, and never bind a host path into a Waking. The same breaking Ritual-surface revision, reserved as `giwri_schema = "0.3.0"`, removes the retired `effect` binding kind, so one bump replaces the pre-alpha path-shaped effect with its honest successor.
**Consumes:** `docs/effect-authority-semantics.md` (effect is not a binding; Publish/Capture own persistent filesystem crossings; 0.3.0 reserved), `docs/waking-host-filesystem-boundary.md` (Capture → Materialize → Waking → Publish as the only ordinary crossings), `docs/portable-tree-and-effect-semantics.md` (intent flags, per-OS codecs, mutation adjusts only flag-governed bits), `docs/state-transition-and-dataflow-semantics.md` §13/§15/§18 (publication modes, preservation-first mutation, Publish ambiguity), the landed `giwri-exec::publish_safe` / `PublishAttempt` and `capture` / `CaptureRecord` machinery, the reserved `project.capture` producer that `awaken` currently refuses, `docs/principal-and-invocation-provenance.md`, and the accepted pre-1.0 compatibility policy.
**Unblocks:** a Ritual that can declare where its results go and where its inputs come from without a CLI step in between; a Vigil (human gate) placed *before* an external effect, which is the canonical reason gates exist; the removal of `BindingKind::Effect` with a replacement in hand rather than a hole; and a Ritual surface whose external-effect story is complete without a generic `effect` escape hatch.
**Does not implement:** `--merge` / `--force` Publish modes (the authored `mode` vocabulary reserves them; only `safe` executes); any non-filesystem effect interface (devices, sockets, service channels remain `docs/effect-authority-semantics.md` §4 future work); Publish to destinations outside the project root (see §3.2 — refused in V1, not silently allowed); remote-executor Publish; Ritual syntax for `--merge` conflict resolution; lore names for the two kinds; any change to the Capture/Publish *codecs* or to tree identity.

## 1. Why

`docs/effect-authority-semantics.md` retired the path-shaped `effect` binding: it conflated "what is in the private view" with "what may the payload change outside GIWRI," and V1 never actually materialized anything for it. That correction is right, but it left the authored surface with **no way to say "this node changes the outside world's filesystem"** — the retired key's one honest use. The doc's own worked example had to turn an audit-log append into a network send to stay expressible. Meanwhile `state-transition-and-dataflow-semantics.md` §21 has, since its freeze, listed "exact Ritual syntax for Capture or Publish nodes" as intentionally open, and `awaken` refuses the reserved `project.capture` producer because nothing performs the Capture it names.

Capture and Publish are the primary interface between Rituals, sandboxes, and the outside system. Every workflow that matters begins by taking mutable state in and ends by putting a result somewhere a human or another tool can see it. Leaving those two transitions as CLI-only operations makes the Ritual an incomplete description of the work, and it makes the most important place for a human gate — *before* the external effect — unreachable from the graph. This plan gives them syntax.

The three authoring dimensions after this plan:

```text
binding      -> what the private Waking view contains        (read/edit/create/scratch)
capabilities -> what ambient authority the payload holds      (network, ...)          [on the Runtime]
capture /    -> where immutable state enters from and leaves  (engine-side, no payload,
publish         to on the mutable host filesystem                invoker's real credentials)
```

## 2. Semantic decisions

### 2.1 A boundary Summon is a graph node the engine executes

A Summon is today implicitly a *command* Summon: it has `command`, selects a Runtime, and each Activation produces a Waking. This plan introduces two further Summon kinds, distinguished by which of three mutually exclusive keys the Summon carries: `command`, `capture`, or `publish`. A Summon with none, or more than one, is a located validation error.

A boundary Summon participates in the graph exactly as a command Summon does — declared dependencies, entries, gates, terminal dispositions, policy routing — but its Activation is resolved by the engine performing the transition rather than by launching a payload. It has **no** `runtime`, `binding`, `timeout`, or `ambiguous_retry` (each is a located validation error on a boundary Summon), because none of those concepts apply to an operation with no process. It has no Waking; its evidence is the existing `CaptureRecord` or `PublishAttempt`, now caused by an Activation rather than by a CLI invocation.

### 2.2 Capture Summon

```toml
[ritual.summon.sources]
capture = { source = "src/", exclude = ["target/", "*.o"] }
slots.tree = { kind = "tree" }
```

- `source` is a path **relative to the project root**; `include` / `exclude` carry the same vocabulary `giwri capture` already accepts and `SourceRootEvidence` already records.
- Exactly one slot, of kind `tree` (or `file` when `source` names a file), declared under `slots` like any other Summon so consumers bind it with an ordinary `from = "sources.tree"`. A Capture Summon with zero or several slots is a validation error.
- Every Activation performs a fresh Capture: `reuse` is a validation error on a Capture Summon, because the whole point of the node is to observe *current* mutable state. Two Activations that capture identical bytes converge to one tree identity anyway, by content addressing — reuse is unnecessary, not merely disallowed.
- Terminal dispositions: `resolved` (a `CaptureRecord` exists) or `execution_failed` (source missing, unreadable, codec refusal per `portable-tree-and-effect-semantics.md` §2.2 — which is total on read, so refusal here is I/O, not representation).
- **`project.capture` is defined as sugar** for an implicit Capture Summon whose `source` is the project root with the project's standard exclusions. It stays reserved and un-authorable by name; what changes is that `awaken` now performs it on first reference instead of refusing. One Capture per graph instance: every consumer of `project.capture` in one instance sees the same tree, which is what "instance-initial immutable state" already promises.

### 2.3 Publish Summon

```toml
[ritual.summon.release]
publish = { from = "build.artifacts", destination = "dist/", mode = "safe" }
```

- `from` names exactly one upstream slot of kind `tree` or `file`, with the ordinary dataflow-edge semantics (routed on `resolved` only; `evidence-from` is not accepted — publishing failure evidence is an operator decision made through the CLI, not a graph edge).
- `destination` is a path **relative to the project root**. `mode` is the closed set `safe` | `merge` | `force`; omitted means `safe`; `merge` and `force` parse and validate but are refused at execution as a known non-launch naming the deferred mode, exactly as `PublicationMode` today names only `Safe`. The authored vocabulary is reserved now so their arrival is additive.
- `reuse` is a validation error: an effect is never reused.
- Terminal dispositions map onto the existing `PublishAttemptOutcome`: `Created` → `resolved`; collision refusal → `execution_failed` with the attempt as evidence; `Partial` → a **new** disposition-level fact, `effect_ambiguous`, described in §2.5.
- A Publish Summon has no slots. Nothing downstream may consume "the published files" — a consumer that wants the same value binds the *source* slot. Publish is a leaf by construction, which is the §17 law ("only an explicit external effect modifies the working tree") made structural.
- The tree is rendered through the operating-system codec of `portable-tree-and-effect-semantics.md`: intent flags only, refusal naming the entry where the destination filesystem cannot represent it.

### 2.4 Authority: boundary Summons run as the invoker, inside the project

A boundary Summon executes in the engine process with the invoker's real host credentials — real uid, gids, supplementary groups, no namespace — because that is what Capture and Publish already are. That is truthful and it is also why the destination is constrained:

- **V1 destinations and sources are relative to the project root and must resolve inside it.** An absolute path, or a relative path that escapes the root (`../`, or a symlink that leaves it, detected at execution), is a located validation error or an execution refusal respectively. A Grimoire floats across projects and can be authored by someone other than the invoker; a Ritual that could publish to `~/.ssh` or capture `/etc` under the invoker's credentials would turn "run this workflow" into "grant this workflow everything I can touch." Widening beyond the project root is a principal/consent design under `docs/principal-and-invocation-provenance.md`, not a path-syntax option, and is an explicit non-goal here.
- The engine-private `.giwri` root, the CAS, and the registry are never valid sources or destinations; the existing Capture exclusion and alias-walk laws already say so and are re-asserted for Publish.
- The record's `AuthorityContext` gains the Activation as its cause, so `why` can answer "which Summon of which RitualRevision published this" with the attribution strength that document already defines.

### 2.5 Ambiguity and retry are Publish's own, not a Waking's

`ambiguous_retry` is a Waking concept: replay a process whose outcome was never recorded. A Publish that stopped after creating some paths is not ambiguous about *whether* it ran — the attempt names exactly what it created (`PublishAttemptOutcome::Partial`). It is ambiguous about the *destination's* state relative to intent, and safe mode may never delete to repair it (§18 of the state-transition document).

So a partial Publish resolves its Activation to a new terminal disposition, **`effect_ambiguous`**, that joins the frozen disposition vocabulary of `persistence-schema-freeze-requirements.md` — a frozen-vocabulary widening this plan states explicitly rather than smuggling through `execution_failed`. It is terminal for the graph instance: no automatic replay, no automatic clean-up. The operator resolves it outside the graph (inspect, remove, re-awaken; or, once `--merge` exists, merge). Policy routing may activate a downstream *command* Summon on `effect_ambiguous` for notification, exactly as it can on `execution_failed`, but nothing may route a second Publish on it.

A Capture has no ambiguity: it either produced a record or it did not.

### 2.6 Executor locality

Sources and destinations are host-local paths. A boundary Summon is therefore **executor-bound**: it runs on the executor that holds the project root, and the record carries that executor's identity. A future remote executor does not run boundary Summons; it refuses them as a known non-launch naming the locality requirement. This follows the decentralized bias — no global lock, no pretence that one host's filesystem is everyone's — and makes the host-locality of the effect a recorded fact rather than an assumption.

### 2.7 Vocabulary and lore

The technical names are **Capture** and **Publish**, already established across `docs/`. Whether the lore guide gives the two Summon kinds names of their own is a `docs/lore.md` decision and not part of this plan; the plan uses the technical names throughout, and lore may clarify them later without redefining them.

## 3. Authored-surface consequence

`giwri_schema` advances `0.2.3 → 0.3.0`, one append-only `SCHEMA_TABLE` row moving only the Ritual domain, carrying together:

- the removal of `effect` from `binding.kind` (the breaking half, per `effect-authority-semantics.md` §8);
- the addition of the `capture` and `publish` Summon keys and the three-way exclusivity with `command`;
- the validation rules of §2.1–§2.4 (no `runtime`/`binding`/`timeout`/`ambiguous_retry`/`reuse` on a boundary Summon; exactly one tree-or-file slot on Capture, none on Publish; in-project paths; closed `mode` set);
- the `effect_ambiguous` disposition.

Under the accepted pre-1.0 policy, `0.2.3` documents are refused at `0.3.0` with the ordinary version diagnostic; development fixtures and stores regenerate; no migration is written.

Runtime-definition identity is unchanged: nothing on `[ritual.runtime.*]` moves.

## 4. Implementation sequence

Every slice is red-first. The Rust gate for each slice is `scripts/architecture-check.sh`, `cargo fmt --all --check`, pedantic Clippy with warnings denied, the workspace test suite, and `scripts/coverage.sh`; run `cargo clean` after the final gate of any slice executed in a disposable worktree.

### B0 — normative freeze

- [ ] Write `docs/boundary-summon-semantics.md` stating §2 as normative: the third authoring dimension, the two kinds, exclusivity with `command`, authority and in-project constraint, `effect_ambiguous`, executor locality, and the relationship to `project.capture`. Cross-link from `effect-authority-semantics.md` (as the successor surface its §8 declined to invent generically), `waking-host-filesystem-boundary.md` §2, `state-transition-and-dataflow-semantics.md` §21 (strike "exact Ritual syntax for Capture or Publish nodes" from the open list), and `authored-surface-schema.md`.
- [ ] Widen the frozen terminal-disposition vocabulary in `persistence-schema-freeze-requirements.md` with `effect_ambiguous`, stated as a deliberate widening with this plan as its evidence, and reconcile `gather-population-record-encoding.md` §"disposition vocabulary" (population records must be able to carry it).
- [ ] Reconcile `docs/principal-and-invocation-provenance.md`: an Activation of a boundary Summon is an invocation cause for the resulting `CaptureRecord` / `PublishAttempt`.
- [ ] Index the new document in `CLAUDE.md`; run the architecture checks.

### B1 — authored surface 0.3.0

- [ ] Write failing parser tests first: the three-way exclusivity of `command` / `capture` / `publish`; every forbidden key on a boundary Summon is a located error naming the kind; Capture slot cardinality and kinds; Publish has no slots; `mode` closed set with omission meaning `safe`; `from` on Publish accepts `from` only and refuses `evidence-from`; absolute and root-escaping `source` / `destination` are located errors; `effect` in `binding.kind` is refused at `0.3.0` with a diagnostic naming `effect-authority-semantics.md`; a `0.2.3` document is refused by the ordinary version law.
- [ ] Add the `0.3.0` `SCHEMA_TABLE` row (Ritual domain only) and implement the parser/validation; remove `BindingKind::Effect` and its canonical-encoding case; re-pin the Ritual-definition canonical fixtures the removal moves.
- [ ] Regenerate every fixture, example, and `worked_example.rs` under `0.3.0`; the worked example gains a Capture Summon feeding its build and a Publish Summon behind its review gate, which is the story this surface exists to tell.
- [ ] Run the slice gate.

### B2 — elaboration and graph

- [ ] Write failing graph tests first: a Publish Summon is a leaf (declaring a slot on it is already a B1 error; here, no edge may originate from it); its `from` edge routes on `resolved` only; `project.capture` elaborates to the implicit Capture node exactly once per instance; a boundary Summon's effective policy admits `effect_ambiguous` routing to command Summons and refuses routing a Publish on it; `has_external_effect_authority` no longer consults bindings and `ambiguous_retry` derivation reads only the resolved Runtime (completing `effect-authority-semantics.md` §10).
- [ ] Implement elaboration for the two kinds, the `project.capture` desugaring, and the disposition-routing rules; delete `Origin::External` and the effect scope path in `view_assembly.rs`, `spec.rs`, and `graph_structural.rs`.
- [ ] Run the slice gate.

### B3 — execution

- [ ] Write failing executor tests first: a Capture Activation performs Capture with the recorded `SourceRootEvidence`, resolves with the tree in its slot, and fails truthfully on a missing source; a Publish Activation calls `publish_safe` with the source value and in-project destination, resolves on `Created`, resolves `execution_failed` on collision with the attempt as evidence, and resolves `effect_ambiguous` on `Partial`; `mode = "merge"` / `"force"` are known non-launches naming the deferred mode; a root-escaping symlink at execution is a refusal; `AuthorityContext` carries the Activation cause and executor identity; a second Publish is never routed on `effect_ambiguous`.
- [ ] Implement boundary-Summon activation in the executor as engine-side resolution with no Waking, threading the existing `capture` and `publish` modules rather than re-implementing either; the `awaken` composition stops refusing `project.capture`.
- [ ] Run the slice gate.

### B4 — inspection, CLI, examples, documentation

- [ ] Write failing `why` tests first: a boundary Activation explains its kind, source/destination evidence, mode, outcome, and cause, and distinguishes `effect_ambiguous` with the operator's honest exits.
- [ ] Extend `why` and the awaken summary; keep `giwri capture` and `giwri publish` as the standalone operations they are, now sharing one implementation with the Summon kinds.
- [ ] Ship an example under `examples/` in which a Capture Summon feeds a build whose artifacts pass a Vigil before a Publish Summon writes them to `dist/`, with the rot guard the examples already use.
- [ ] Reconcile the normative documents updated in B0 against the landed shape; flip the "parser remains `0.2.3`" sentences in `effect-authority-semantics.md` §1 and `authored-surface-schema.md`, and move the reserved 0.3.0 note into the published mapping table.
- [ ] Update `DEFERRED.md`: mark the effect-removal / boundary-Summon entry Completed; leave `--merge` / `--force`, out-of-project destinations, and remote-executor Publish as their own pending lines.
- [ ] Run the full validation gate: `scripts/architecture-check.sh` and `.test.sh`, `cargo fmt --all --check`, pedantic Clippy with warnings denied, the complete workspace test suite, and `scripts/coverage.sh`.

## 5. Non-goals and future boundary

- **No `--merge` / `--force` execution.** The `mode` vocabulary is reserved so their arrival is additive; their preservation-first mechanics and the §2.4 mutation codec of the portable-tree document land with them.
- **No destination or source outside the project root.** That is a consent/principal decision, not a syntax one.
- **No remote-executor boundary Summons.** They are executor-bound by locality and refuse elsewhere.
- **No generic effect surface.** Devices, sockets, service channels remain `effect-authority-semantics.md` §4 future typed interfaces.
- **No Publish slots.** Downstream consumers bind the source value; the published files are the outside world's, not the graph's.
- **No lore names.** A `docs/lore.md` decision, later, that may clarify but not redefine.

## 6. Completion boundary

Complete when all of the following are true:

- a Ritual can declare, at Summon level, where immutable state enters from (Capture) and leaves to (Publish), with neither concept expressed as a binding or a capability;
- `effect` is gone from the binding vocabulary and `giwri_schema = "0.3.0"` is the published Ritual surface, with `0.2.3` documents refused by the ordinary version law and no migration written;
- boundary Summons never launch a payload, never enter a sandbox, and never bind a host path into a Waking; they run as the invoker, inside the project root, and refuse anything else truthfully;
- a partial Publish resolves `effect_ambiguous`, is terminal, can notify, and can never trigger a second Publish automatically;
- `project.capture` is performed rather than refused, exactly once per instance;
- `ambiguous_retry` derives from the resolved Runtime alone;
- `why` explains a boundary Activation's kind, evidence, outcome, and cause;
- the shipped example places a Vigil between a build and its Publish; and
- the full validation gate passes.
