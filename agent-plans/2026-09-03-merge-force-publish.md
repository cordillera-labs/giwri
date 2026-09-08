# Plan: merge and force Publish modes (standalone CLI, preservation-first)

**Date:** 2026-09-03
**Status:** Complete
**Scope:** Implement the two remaining semantic publication modes of `docs/state-transition-and-dataflow-semantics.md` §13 as standalone CLI operations: `giwri publish <ref> --to <dest> --mode force [--base <ref>]` (apply over conflicting managed state, preservation-first, deletions only with an explicit base) and `--mode merge --base <ref>` (three-way, whole-file resolution, conflict = refusal without mutation). Both preserve displaced destination state inside the Publish transition before any mutation, implement §2.4 of `docs/portable-tree-and-effect-semantics.md` (flag-governed access-bit read-merge-reapply over existing nodes), verify the resulting managed projection (§15 property 5), and terminalize honestly. Runs entirely over the descriptor-anchored walk primitive with staging **beside the destination** and rollback that can never destroy state.
**Consumes:** `agent-plans/2026-09-03-descriptor-anchored-walk-and-capture-refinement.md` (hard prerequisite — `preserve_subtree`, the `EveryDepth` reserved-name policy, the walk); `agent-plans/2026-09-03-boundary-summon-execution.md` (the standalone disposition-mapping function this slice's outcome widening must extend); `docs/state-transition-and-dataflow-semantics.md` §§13–16; `docs/portable-tree-and-effect-semantics.md` §§2.4, 3, 5; `docs/boundary-summon-semantics.md` §7; DEFERRED mutation-codec entry item 2; `crates/giwri-engine/src/publish.rs`, the staging/rollback and injected-rename precedents in `crates/giwri-engine/src/runtime_cache_reclamation.rs` (`stage` at `:688`, beside-the-path staging at `:775–781`, test double `:1754–1769`).
**Unblocks:** publishing project-state transitions over existing checkouts; later authored `mode` exposure; a future clean/prune design.
**Does not implement:** the authored `mode`/`base` keys or any `giwri_schema` change; intra-file text merging; base inference; the `private` intent flag; clean/prune; Capture/Publish outside project authority; ownership or non-flag-governed mode restoration.

> **Amended 2026-09-03 (post plan-review).** The review found the first draft's mechanism unsound in three destructive-class ways: staging under the engine root breaks on `EXDEV` for any cross-filesystem destination; replace-by-rename left nothing to roll back and a blind rename-back could clobber a concurrent writer's file; and a destination containing the project root would have made the preservation Capture ingest the CAS into itself — with force able to delete engine state. It also showed the destination-anchored preservation cannot honestly record a `CaptureRecord` on today's evidence shape. All amendments are incorporated; the preservation-recording story is **flagged for morning review** (see §1.8).

## 1. Settled decisions this plan records (D1–D7 user-confirmed 2026-09-03; D8–D12 review-driven)

1. **Scope:** both modes land this slice (D1).
2. **Merge base is explicit and required:** `--mode merge` requires `--base <content-ref>`; no inference (D2).
3. **Merge algorithm:** tree-level three-way with whole-file resolution, no intra-file merging (D3): per path — all sides equal or target==destination → nothing to do; changed on exactly one side relative to base → take the changed side; changed on both sides to different content, or kind conflict → **conflict**. Deterministic from the three operands alone.
4. **Conflict outcome:** a new `PublishAttemptOutcome` variant (e.g. `MergeConflicted { conflicts, preserved_pre_state }`), destination untouched, all operands preserved; the CLI reports it as an unsound outcome. (Graph-disposition vocabulary applies only when a future authored mode reaches the decider; this slice is standalone.) (D4, restated per review.)
5. **Preservation is grant-independent** (D5): the displaced/current destination subtree is preserved via slice-1's `preserve_subtree` — the project `[capture]` grant does not constrain it; preservation is the data-loss law, which is absolute.
6. **Force's deletion authority requires the base** (D6): without `--base`, force replaces conflicting managed paths only and deletes nothing; with `--base`, the managed transition set is base∪target paths and a managed path absent from the target may be deleted (§14). Destination-only disjoint files always survive.
7. **Authored surface untouched** (D7).
8. **Preservation recording story (review finding 8/17):** destination-anchored preservation records **no `CaptureRecord`** — `SourceRootEvidence` structurally carries project-config evidence that would be misleading for an arbitrary destination. Instead the preserved pre-state tree is recorded in the CAS and the `PublishAttempt` gains a digested `preserved_pre_state` member (one-way, attempt→tree). §15 is satisfied ("recoverable through recorded immutable GIWRI content"); the letter of `docs/boundary-summon-semantics.md` §7's "real durable Capture observation" is reconciled with one sentence scoping the full Capture-observation form to the future authored boundary mode. **Flagged for morning review** — if the user prefers a real observation record, a small additive record family follows as its own change. The orphan window (death after preservation, before the attempt record) leaves only harmless immutable CAS content; a test states this.
9. **Staging is beside the destination** (review finding 6): per-node staging names in the destination's own directory under a reserved per-process pattern (the `runtime_cache_reclamation.rs` naming precedent), same filesystem, no `EXDEV`; abandoned staging residue from a dead process is swept opportunistically at the next publish to that destination and reported, never silently. The CAS — not the staging area — is the durable preservation.
10. **Replacement and deletion both rename away first; rollback never overwrites** (review finding 7): a replaced node is renamed to its staging name (displacement) before the staged replacement renames in; deletions rename away and unlink only after the whole apply establishes. Every rollback restore uses `renameat2(RENAME_NOREPLACE)`; a rollback path found occupied (a concurrent writer) is **never** overwritten — the attempt terminalizes `publish_ambiguous` naming the path, with the displaced node still intact at its staging name and recorded in the attempt. `renameat2` is linux-gnu in `nix` 0.31.3; `giwri-engine` builds only linux-gnu today (the portable-compile job covers `giwri-sandbox` alone) — if that ever widens, this gates behind cfg with refusal, not degradation.
11. **Destination containment refusals** (review finding 8): a destination that equals, contains, or lies beneath the project's engine root (`.giwri`) is refused before preservation; operator-anchored walks run the slice-1 `EveryDepth` reserved-name policy so a destination containing a project never ingests or mutates `.giwri`/`.git` state.
12. **Injected-rename seam** (review finding 19): the apply/rollback engine takes its rename/unlink operations through an injectable seam (the `stage(..., rename: &dyn Fn(..))` precedent) so `EXDEV`, `ENOTEMPTY`, and rollback-failure arms are deterministically testable under the 100% coverage law.

## 2. Shape of the change

- **`PublicationMode`** gains `Merge` and `Force` (keywords `merge`/`force`; existing `safe` bytes unmoved — keyword-string encoding verified additive).
- **`PublishAttemptOutcome`** widens additively: `Applied { created, replaced, deleted, preserved_pre_state }`, `MergeConflicted { conflicts, preserved_pre_state }`; `Partial` unchanged; ambiguity reuses the progress-fact machinery with the staging facts included.
- **Transition sequence** (per §15's six properties, all six present):
  1. resolve source (and base, when given) to immutable operands; refuse non-file/non-tree kinds before mutation;
  2. destination containment refusals (§1.11), then **preserve** the current destination subtree via `preserve_subtree` and record the digest;
  3. merge only: compute the pure three-way result; conflict → record `MergeConflicted`, no mutation; success → record merged tree `R18` durably **before** mutation;
  4. plan the mutation set (create / replace / delete-with-base) from pre-flight observations over held descriptors;
  5. apply: build staged nodes beside their destinations, read each existing node's access state and merge per §2.4 (flag-governed bits corrected, narrower host bits preserved, ownership untouched; a node the process cannot write or chmod is a recorded refusal, never a `chown`), rename displaced nodes away, rename staged nodes in, unlink displaced nodes only after the whole set establishes; rollback per §1.10 on any failure;
  6. **verify** the resulting managed projection (re-observe the managed set through held descriptors against the intended state — §15 property 5) and record the attempt with full progress facts; unestablishable states terminalize `publish_ambiguous`.
- **Pure merge computation:** a function over three tree/file operands (no filesystem), in `giwri-engine` beside the tree codec; typed conflict report.
- **CLI:** `--mode {safe|merge|force}` (default `safe`, unchanged), `--base <content-ref>`; usage errors: `--base` with `safe`, `merge` without `--base`; JSON/summary members for preserved pre-state digest, conflicts, deletions, swept-staging notices, ambiguity guidance.
- **Decider mapping extension** (review finding 11): the boundary disposition-mapping function from the B3 slice gains arms for the new outcome variants mapping to its typed defect (boundary Publish is safe-only), unit-tested directly.

## 3. Implementation checklist

### Phase 1 — tests first (red)

- [x] Mode/CLI surface: defaults unchanged; illegal flag combinations refused; `safe` pinned-bytes attempt unchanged; new pinned-bytes rows for `merge`/`force` attempts.
- [x] Preservation-first: force over an existing tree records the preserved pre-state digest **before** any destination byte changes (stage a failure between preservation and apply; destination intact, digest recorded); preservation failure aborts with no mutation; preservation includes a path the project `[capture]` grant excludes (D5 pin); the orphan-window statement test (§1.8).
- [x] Containment refusals: destination equal to / containing / beneath the project engine root refused before preservation; a destination containing a whole project never touches its `.giwri`/`.git` (EveryDepth pin).
- [x] Force semantics: overwrite-only without base (nothing deleted, disjoint files survive); with base, a managed path absent from target is deleted while a destination-only disjoint file survives (§14 pin); §2.4 table one test per row: `0750` + executable stays `0750`; `0750` + non-executable → `0640`; `0640` + executable → `0750`-shaped owner-execute correction only; existing directory "left as found"; symlink carries no access state; unwritable/unchmoddable node → recorded refusal, no `chown`; unrepresentable destination node (fifo/socket/device via `CaptureError::Unrepresentable`) → refusal before mutation; ownership untouched.
- [x] Merge semantics, one test per resolution row (§1.3), including kind conflicts; `MergeConflicted` leaves the destination untouched with all three operands recorded; `R18` durable before mutation (stage a post-record failure; find `R18`).
- [x] Rollback and ambiguity (through the injected seam): mid-apply failure rolls back exactly where establishable; a rollback path occupied by a concurrent writer is not overwritten — `publish_ambiguous` names it and the displaced node survives at its staging name; `EXDEV`/`ENOTEMPTY` arms exercised; no automatic second publish.
- [x] Race tests: a component swapped for an outside symlink after pre-flight cannot redirect a replace **or a rename-away delete** (held descriptors; assert the original node is the one displaced).
- [x] Convergence/restore: force-with-base applied twice converges; force-publishing the preserved pre-state back restores the destination's **content and executable bits** (scoped claim — trees do not record full modes or ownership).
- [x] Staging hygiene: abandoned staging residue from a dead process is swept and reported at the next publish; live-process residue is left alone.
- [x] Post-apply verification: the managed projection is re-observed and a staged post-rename mutation (via the seam) is caught as `publish_ambiguous`.
- [x] Decider-mapping extension arms unit-tested (typed defect for merge/force outcomes reaching the boundary mapping).

### Phase 2 — pure merge computation

- [x] Implement the three-way resolution as a pure function with a typed conflict report; property: result bytes depend only on the three operands.

### Phase 3 — transition engine (giwri-engine)

- [x] Staging/apply/rollback engine over held descriptors with the injected rename/unlink seam; §2.4 access-bit read-merge-reapply; beside-destination staging names + sweep; `renameat2(RENAME_NOREPLACE)` rollback restores; post-apply verification.
- [x] `preserve_subtree` composition with the containment refusals; `PublicationMode`/`PublishAttemptOutcome` widening; `publish_merge`/`publish_force` entry points composing the safe walk's pre-flight (no duplicate walk).
- [x] Extend the boundary disposition-mapping function's arms (typed defect).

### Phase 4 — CLI

- [x] `--mode`/`--base` parsing, dispatch, JSON/summary rendering (preserved pre-state digest, conflicts, deletions, sweep notices, ambiguity guidance), soundness classification.

### Phase 5 — documentation and deferral bookkeeping

- [x] Reconcile `docs/state-transition-and-dataflow-semantics.md` §13.2/13.3 (implemented; whole-file resolution recorded as the V1 algorithm, intra-file merge open) and §15 (verification step present); `docs/portable-tree-and-effect-semantics.md` §2.4 (implemented); the §1.8 preservation-recording sentence in `docs/boundary-summon-semantics.md` §7.
- [x] `DEFERRED.md`: complete item 2 of the mutation-codec entry (leaving `private` and the non-Linux codec deferred); add the authored-`mode` follow-up entry; note the preservation-record follow-up if the morning review asks for it.

### Phase 6 — validation

- [x] `bash scripts/dylint.sh` and `bash scripts/check.sh` (fmt, pedantic clippy `-D warnings`, architecture check, duplication ratchet, full workspace tests, `scripts/coverage.sh`) — fix all failures; `cargo clean` in the worktree before reporting completion.

## 4. Non-goals and guardrails

- Safe mode's behavior and recorded bytes are frozen: every existing publish test passes unmodified.
- No implicit deletion authority (§14 is load-bearing); force deleting anything without `--base` is a defect.
- Preservation before destruction is absolute; rollback never overwrites an occupied path; reviewers should hunt for exactly these orderings.
- Merge-result bytes are deterministic from the three operands alone; no host tooling, locale, or timestamp reaches them.
- No authored-surface change; `giwri-definition` is untouched.

## 5. Deviations recorded during execution

1. **`preserved_pre_state` and `merged_result` sit on `PublishAttempt`, not inside the outcome.** §1.8 says the attempt gains a digested `preserved_pre_state` member; §2 sketched it inside `Applied`/`MergeConflicted`. Both are recorded as optional top-level members, which satisfies §1.8 literally and additionally carries the pre-state on the ambiguous and reverted outcomes — the two that need it most. Safe Publish writes neither, so its recorded bytes are byte-identical and every existing pinned-bytes test passes unmodified.

2. **Displacing publication of a bare `file-content` value is deferred.** The transition engine plans over a path-keyed projection and a bare file carries no paths; `--mode merge|force` refuses a file source by name, before the registry opens and before the destination is inspected. Recorded in `DEFERRED.md` with the workaround (publish the one-entry tree).

3. **`publish_merge`/`publish_force` take a `Displacement` operand value rather than four arguments**, and `Displacement::base` is `Option`. `publish_merge` refuses `None` with the typed `PublishFailure::MissingBase`, so D2's "explicit and required" holds at the library boundary as well as at `--mode`.

4. **One outcome vocabulary change beyond §2's sketch.** A rolled-back apply records `Reverted` — an established failure with the destination exactly as it was found — rather than being folded into the ambiguity machinery. Ambiguity is reserved for what GIWRI genuinely cannot establish, which is what makes `publish_ambiguous` mean something.

5. **Review finding EPR-F1 folded in.** A persistence failure after the destination was mutated now surfaces as `PublishFailure::Unrecorded`, carrying the outcome the destination reached and the reason recording failed. Two existing safe-Publish tests changed their asserted failure keyword accordingly; the behaviour they describe is strictly more truthful.

6. **`Directory::rename_within` is always `RENAME_NOREPLACE`.** There is deliberately no way to ask for anything else: a boundary rename over an occupied path destroys what was there without ever having looked at it.
