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
- **Deferred from:** Terminology audit during PR #16 review — identified VCS-inherited terms that will collide when Ritual branching and graph-instance pinning land (M2). Tentative vocabulary documented in `docs/decentralized-project-state.md`.
- **What:** Replace VCS-inherited terms with GIWRI-native vocabulary across three independent history domains:

  **Ritual-definition history:**
  1. `WorkflowLineageId` → `BloodlineId` — the identity thread across all revisions of a Ritual. "Bloodline" scopes it to the definition chain and frees "lineage" for generic use.
  2. `RegisteredRitual.head` → `.scion` — the current revision pointer. "Scion" (the living heir of a line) is branch-safe (each bloodline has its own scion) and has no VCS collision.
  3. `BindingStatus::Bound/Unbound` → `Tethered/Untethered` — whether a revision's parentage is verified. "Bound" collides with input/create bindings in giwri-definition; "tethered" avoids the overlap.

  **Project-state history:**
  4. Named maintained project-state histories become **Chronicles**; the ProjectState revision currently nominated by a Chronicle is its **Quill**. A Quill is an explicit movable reference — not inferred from recency, graph position, or timestamp.

  **Execution:**
  5. **Strand** is reserved for execution-side graph traversal/path vocabulary, keeping it distinct from both Chronicle and Bloodline.

  Advancement in any domain implies nothing about any other. The same ProjectState may be exercised by several Bloodlines; the same Scion may be exercised against several Chronicles; neither implies anything about Git HEAD.
- **Why deferred:** The current terms work for M1's linear-only Ritual versioning. The renames become load-bearing when Ritual branching lands (multiple scions per bloodline, chronicle-level vs. bloodline-level history). Renaming now would churn PR #16 for no immediate benefit; renaming later risks on-disk schema migration if the terms reach persisted records before the rename.
- **Prerequisite:** Must land before any of these terms enter frozen on-disk schemas (revision record layout, store metadata, project-state references).
- **Status:** Pending
