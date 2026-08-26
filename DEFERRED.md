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

## Bloodline/scion/tethered terminology package (2026-08-25)
- **Deferred from:** Terminology audit during PR #16 review — identified VCS-inherited terms that will collide when Ritual branching and graph-instance pinning land (M2).
- **What:** Three renames to own GIWRI's lineage vocabulary:
  1. `WorkflowLineageId` → `BloodlineId` — the identity thread across all revisions of a Ritual. "Lineage" is overloaded: it currently names both definition versioning and (in docs) graph-instance continuation. "Bloodline" scopes it to the Ritual's revision chain and frees "lineage" for instance-level use.
  2. `RegisteredRitual.head` → `.scion` — the current revision pointer. "Head" invites git mental models (detached head, HEAD~1) that don't apply; "scion" (the living heir of a line) is precise, branch-safe (each branch has its own scion), and has no VCS collision.
  3. `BindingStatus::Bound/Unbound` → `Tethered/Untethered` — whether a revision's parentage is verified. "Bound" collides with input/create bindings in giwri-definition; "tethered" carries the same meaning (anchored to the bloodline) without overlap.
- **Why deferred:** The current terms work for M1's linear-only Ritual versioning. The renames become load-bearing when Ritual branching lands (multiple scions per bloodline, instance-lineage vs. definition-bloodline). Renaming now would churn PR #16 for no immediate benefit; renaming later risks on-disk schema migration if the terms reach persisted records before the rename.
- **Prerequisite:** Must land before any of these terms enter frozen on-disk schemas (revision record layout, store metadata).
- **Status:** Pending
