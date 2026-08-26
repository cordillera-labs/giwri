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

## GIWRI-native terminology package (2026-08-25)
- **Deferred from:** Terminology audit during PR #16 review — identified VCS-inherited terms that will collide when parallel Ritual histories, project-state histories, graph-instance pinning, and Git integration land. Tentative vocabulary is documented in `docs/decentralized-project-state.md`.
- **What:** Replace transitional VCS-inherited names with GIWRI-native vocabulary while preserving the distinction between stable identities, immutable history facts, and named maintained histories.

  **Ritual-definition history:**
  1. Replace the current `WorkflowLineageId` concept with a stable **`RitualId`** for the conceptual Ritual whose DefinitionRevisions form one immutable revision graph. A Ritual identity is not itself a named maintained continuation.
  2. Introduce **Bloodline** as the tentative term for a named maintained Ritual-definition history within one Ritual. A Ritual may have several concurrently maintained Bloodlines.
  3. Use **Scion** as the tentative term for the DefinitionRevision currently nominated by one Bloodline. Scion is an explicit continuation selection, never something inferred from timestamp, UUID ordering, filesystem order, graph-leaf status, or a globally latest revision.
  4. Do **not** implement the transition as `RegisteredRitual.head -> scion`. The current single `head` is transitional M1 storage that conflates two authorities: recording a valid DefinitionRevision and advancing one named continuation. The future model must allow an authored child revision to be recorded even when advancing a Bloodline's Scion loses a concurrency race or is not requested at all.
  5. `BindingStatus::Bound/Unbound` -> `Tethered/Untethered` remains a tentative orthogonal rename for whether a revision's parentage/correspondence is verified. "Bound" collides with input/create bindings in `giwri-definition`; this rename does not define Bloodline membership or Scion selection.

  **Project-state history:**
  6. Named maintained project-state histories become **Chronicles**; the ProjectState revision currently nominated by a Chronicle is its **Quill**. A Quill is an explicit movable continuation reference, not inferred from recency, graph position, timestamp, or the mutable project root.

  **Execution:**
  7. **Strand** is reserved for execution-side graph traversal/path vocabulary, keeping execution terminology distinct from both Chronicle and Bloodline histories.

  **External VCS:**
  8. GIWRI-owned state does not use `branch`, `HEAD`, `checkout`, or source-control persistence vocabulary as its own conceptual vocabulary. Those terms remain external-system concepts rather than GIWRI state concepts.

  Advancement in any state domain implies nothing about any other. A mutable project root, a Chronicle/Quill, a Ritual Bloodline/Scion, a pinned graph instance, and an external Git ref are independent authorities. The same ProjectState may be exercised by several Bloodlines; the same DefinitionRevision may be exercised against several Chronicles; and neither relation implies anything about Git `HEAD`.
- **Why deferred:** M1 still implements a single tracked-Ritual continuation reference and does not yet persist Bloodlines, Scions, Chronicles, or Quills. The terminology becomes load-bearing when parallel maintained histories and synchronization land. Implementing the names before their authority model exists would either misname the current single-reference representation or prematurely freeze the wrong on-disk schema.
- **Prerequisite:** The conceptual split above must be reconciled before any Bloodline/Scion or Chronicle/Quill record family is frozen. In particular, future schema work must preserve `RitualId` separately from `BloodlineId` and must separate immutable DefinitionRevision recording from named-history advancement.
- **Status:** Pending
