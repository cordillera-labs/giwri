# Deferred Work

Tracks explicitly called-out tasks that were deferred during implementation. Each entry documents what was deferred, why, and where the full context lives.

<!-- Format:
## [Short description]
- **Deferred from:** [source document or PR]
- **Why deferred:** [reason]
- **Status:** Pending | Completed | Cancelled

-->

## Declared opt-in for order-sensitive expansion populations (2026-08-25)
- **Deferred from:** `docs/gather-population-record-encoding.md` item 7 — ordinal exclusion settled as part of the GatherPopulation freeze (PR #16).
- **What:** A per-expansion-site `ordered: true` declaration that causes the population record to carry a source ordinal on each member, so collection order becomes semantic population content without the author needing to embed an index inside the mapped item. The alternative of an always-present ordinal was ruled out because it makes every input-collection reorder produce a different population identity, violating convergence. If added, this is a layout version bump (`schema: 2`, new digest derivation context `giwri:v2:gather-population`).
- **Why deferred:** No concrete use case yet. The current design (author carries order inside the item if it matters) is sufficient and keeps the population encoding simpler. Revisit when a real workflow needs recoverable source order and embedding an index in the item is too awkward.
- **Status:** Pending

## GIWRI-native history terminology implementation migration (2026-08-25)
- **Deferred from:** Accepted history vocabulary in `docs/history-identity-vocabulary.md`, settled during PR #16 review after reconciling the Bloodline/Scion and Grimoire proposals.
- **What:** Migrate transitional M1 implementation names and eventually the user-facing authoring surface to the accepted history model without changing the model itself.

  **Accepted Ritual-history model:**
  1. **Grimoire / `GrimoireId`** — the enduring historical identity envelope for one evolving workflow. A Grimoire owns the immutable RitualRevision history graph and its named Bloodlines; it is not a grouping of several unrelated Rituals.
  2. **Ritual** — the authored workflow definition/content that can be executed, normalized, compared, and revised.
  3. **RitualRevision / `RitualRevisionId`** — one immutable historical authoring observation containing a Ritual. The revision identity names the observation, not the semantic content; independent RitualRevisions may therefore carry the same normalized Ritual digest.
  4. **RitualRevision ancestry is strictly intra-Grimoire.** Every revision parent must belong to the same Grimoire as the child. Cross-Grimoire derivation is represented separately and never encoded in `RitualRevision.parents`.
  5. **Bloodline / `BloodlineId`** — one named maintained continuation through a Grimoire's RitualRevision graph.
  6. **Scion** — the RitualRevision nominated by one resolved Bloodline selection frontier. Concurrent advancement can create rival Scion claimants; this is valid divergent authority state, but the named Bloodline cannot resolve to a Ritual for ordinary invocation until its succession is explicitly reconciled.
  7. **Chronicle / Quill** — the corresponding named-history/current-selection vocabulary for the separate ProjectState history domain. Chronicle/Quill does not belong to a Grimoire and does not advance when a Grimoire advances.
  8. **Strand** — reserved for execution-side graph traversal/path vocabulary.
  9. External source-control references remain a separate state domain and do not define GIWRI history.

  **Transitional M1 names:**
  - `WorkflowLineageId` currently occupies the role that becomes `GrimoireId`.
  - `DefinitionRevision` becomes `RitualRevision`.
  - `DefinitionRevisionId` becomes `RitualRevisionId`.
  - `RegisteredRitual.head` is transitional storage and must **not** become a field simply renamed `scion`: recording a RitualRevision and advancing a Bloodline's Scion are separate authorities.
  - `BindingStatus::Bound/Unbound` -> `Tethered/Untethered` remains an orthogonal tentative rename for revision parentage/correspondence state; it does not define Bloodline membership or Scion selection.

  **CLI/API surface:**
  - The current `giwri ritual {track,status,record,snapshot,import,verify}` surface is explicitly transitional and has not yet been validated by sustained use.
  - The accepted vocabulary may imply later Grimoire/Bloodline/Scion-oriented commands or nouns, but exact CLI syntax and API names remain deferred until the underlying authority split exists and the surface has been exercised.
  - A divergent named Bloodline should fail closed for ordinary invocation with a technical explanation equivalent to: **“The bloodline has rival scions. Its succession must be settled before invocation.”** Additional duel/heir/throne language belongs to optional lore/porcelain rather than semantic command names.
  - Do not churn the current CLI solely to expose the accepted nouns before the storage/history model can represent them correctly.

- **Why deferred:** PR #16 still implements a single tracked-Ritual continuation reference and does not yet persist Grimoires, Bloodlines, Scions, Chronicles, or Quills as their eventual authority objects. The terminology and several authority laws are settled enough to guide architecture, but renaming code or CLI before the authority model lands would either misrepresent current storage or stabilize an untested surface prematurely.
- **Prerequisite:** Must be completed before these transitional implementation names enter a frozen long-lived schema or before the authoring/history CLI is declared stable. Future schema work must preserve `GrimoireId` separately from `BloodlineId`, separate immutable RitualRevision recording from named-history advancement, represent divergent Scion frontiers without last-writer-wins collapse, and enforce strict intra-Grimoire RitualRevision ancestry.
- **Status:** Pending

## Intra-Grimoire ancestry verification implementation (2026-08-25)
- **Deferred from:** `agent-plans/2026-08-25-storage-validation-verification-refactor.md` Step 1 — cross-Ritual trusted parent/reference inconsistency.
- **Architecture decision:** Settled 2026-08-26. RitualRevision parentage is strictly intra-Grimoire. A child revision may name zero or more parents only from its own Grimoire. Cross-Grimoire ancestry edges are invalid.
- **What remains:** Enforce that invariant in the history-model implementation and shared trusted verification primitives once the transitional `WorkflowLineageId` representation becomes explicit `GrimoireId` ownership. A forged cross-Grimoire parent reference must be rejected through the same shared validation path used by ordinary access and exhaustive verification.
- **Why deferred:** The current M1 storage schema predates explicit Grimoire/Bloodline authority records. Implementing the check in isolation would harden transitional storage while the surrounding authority model is about to change; it should land as part of that bounded migration rather than as another M1 special case.
- **Status:** Pending

## Cross-Grimoire fork and derivation operations (2026-08-26)
- **Deferred from:** `docs/history-identity-vocabulary.md` strict intra-Grimoire ancestry decision.
- **What:** Design and implement explicit cross-Grimoire operations and provenance records. The required first-class case is forking a new Grimoire from an existing RitualRevision. The new Grimoire receives a new `GrimoireId`; its root RitualRevision has no parent outside its own Grimoire; a separate authoritative relationship records the source Grimoire/revision from which it was forked or derived.
- **Boundary:** Creating another Bloodline from an existing RitualRevision is an intra-Grimoire maintained-continuation operation. Forking a Grimoire is a new enduring workflow-history identity. These operations must not collapse into one command or one ancestry relation merely because both begin from an existing revision.
- **Open design:** Exact record family, actor/time fields, whether fork/import/extraction/derivation share one generalized provenance relation, entity-correspondence behavior across the boundary, and exact CLI spelling. Future operations may include import, extraction, derivation, or explicit correspondence/reconciliation, but none may encode cross-Grimoire links in `RitualRevision.parents`.
- **Status:** Pending
