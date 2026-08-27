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
  5. **RitualRevision Grimoire membership is mandatory and singular.** A Grimoire-less RitualRevision is unrepresentable. Preserved definition content may exist before it becomes a RitualRevision.
  6. **Tethered / Untethered** — tethered means authoritative placement in the Grimoire's root-connected RitualRevision ancestry. Untethered means Grimoire membership is known but placement into that ancestry remains unresolved. A disconnected component with known internal ancestry is untethered when its attachment boundary is unresolved. Missing local ancestor records or payloads do not themselves imply untethered ancestry.
  7. **Bloodline / `BloodlineId`** — one named maintained continuation through a Grimoire's tethered RitualRevision graph. A RitualRevision may participate in zero, one, or many Bloodlines over history; Bloodline participation is extrinsic selection history, not intrinsic revision membership. Untethered revisions cannot participate in Bloodlines.
  8. **Scion** — the RitualRevision nominated by one resolved Bloodline selection frontier. Concurrent advancement can create rival Scion claimants; this is valid divergent authority state, but the named Bloodline cannot resolve to a Ritual for ordinary invocation until its succession is explicitly reconciled.
  9. **Exact-content correspondence is not provenance.** Equal exact authored bytes or equal normalized semantic content may identify correspondence candidates, but neither establishes causal, authoring, transport, lineage, or historical provenance. Provenance requires an authoritative provenance fact.
  10. **Chronicle / Quill** — the corresponding named-history/current-selection vocabulary for the separate ProjectState history domain. Chronicle/Quill does not belong to a Grimoire and does not advance when a Grimoire advances.
  11. **Strand** — reserved for execution-side graph traversal/path vocabulary.
  12. External source-control references remain a separate state domain and do not define GIWRI history.

  **Transitional M1 names:**
  - `WorkflowLineageId` currently occupies the role that becomes `GrimoireId`.
  - `DefinitionRevision` becomes `RitualRevision`.
  - `DefinitionRevisionId` becomes `RitualRevisionId`.
  - `RegisteredRitual.head` is transitional storage and must **not** become a field simply renamed `scion`: recording a RitualRevision and advancing a Bloodline's Scion are separate authorities.
  - `BindingStatus::Bound/Unbound` is transitional implementation vocabulary for the now-accepted `Tethered/Untethered` ancestry-placement semantics. The eventual representation must distinguish affirmative Grimoire root status from unresolved ancestry and support additive later tethering without rewriting immutable RitualRevision observations.

  **CLI/API surface:**
  - The current `giwri ritual {track,status,record,snapshot,import,verify}` surface is explicitly transitional and has not yet been validated by sustained use.
  - The accepted vocabulary may imply later Grimoire/Bloodline/Scion-oriented commands or nouns, but exact CLI syntax and API names remain deferred until the underlying authority split exists and the surface has been exercised.
  - A divergent named Bloodline should fail closed for ordinary invocation with a technical explanation equivalent to: **“The bloodline has rival scions. Its succession must be settled before invocation.”** Additional duel/heir/throne language belongs to optional lore/porcelain rather than semantic command names.
  - Do not churn the current CLI solely to expose the accepted nouns before the storage/history model can represent them correctly.

- **Why deferred:** PR #16 still implements a single tracked-Ritual continuation reference and does not yet persist Grimoires, Bloodlines, Scions, Chronicles, Quills, or additive tether-resolution facts as their eventual authority objects. The terminology and authority laws are settled enough to guide architecture, but renaming code or CLI before the authority model lands would either misrepresent current storage or stabilize an untested surface prematurely.
- **Prerequisite:** Must be completed before these transitional implementation names enter a frozen long-lived schema or before the authoring/history CLI is declared stable. Future schema work must preserve `GrimoireId` separately from `BloodlineId`, separate immutable RitualRevision recording from named-history advancement, represent divergent Scion frontiers without last-writer-wins collapse, enforce strict intra-Grimoire RitualRevision ancestry, and represent tethering additively.
- **Status:** Pending

## Lightweight execution sandboxing (2026-08-26)
- **Deferred from:** Architectural discussion during M1 PR #16 review.
- **What:** Node execution steps must run inside a lightweight Linux sandbox with controlled filesystem visibility (read-only inputs, writable outputs), no network access, PID/IPC isolation, and die-with-parent semantics. The chosen approach is to compose GIWRI-owned isolation from battle-tested Rust primitives rather than depending on an all-in-one crate or shelling out to an external tool:
  - **`nix`** — safe wrappers for namespace creation (`clone` with `CLONE_NEWNS|CLONE_NEWPID|CLONE_NEWNET|CLONE_NEWIPC`), `pivot_root`, `mount`.
  - **`landlock`** — official upstream Rust binding for the Landlock LSM (Linux 5.13+). Unprivileged filesystem access control: restrict which paths a process can read, write, or execute.
  - **Seccomp BPF** — syscall allowlisting, either via `extrasafe` or direct BPF filter setup.
  - Resource limits via `setrlimit` / cgroup v2 as needed.
- **Why this approach:** No single Rust sandbox crate has bwrap-level maturity and adoption. `hakoniwa` is the closest all-in-one but has a small community and LGPL-3.0 licensing. The compose-your-own path keeps each piece battle-tested, avoids license constraints, and lets GIWRI own the integration layer (~200–400 lines) shaped to its specific execution model. Evaluated alternatives: bubblewrap (C, shell-out), kern (Rust container runtime, more machinery than needed), hakoniwa (LGPL, small community).
- **Why deferred:** M1 scope is persistence and history. No untrusted code execution path exists yet. This becomes load-bearing when Rituals gain shell-step or script-node capabilities.
- **Status:** Pending

## Intra-Grimoire ancestry verification implementation (2026-08-25)
- **Deferred from:** `agent-plans/2026-08-25-storage-validation-verification-refactor.md` Step 1 — cross-Ritual trusted parent/reference inconsistency.
- **Architecture decision:** Settled 2026-08-26. RitualRevision parentage is strictly intra-Grimoire. A child revision may name zero or more parents only from its own Grimoire. Cross-Grimoire ancestry edges are invalid.
- **What remains:** Enforce that invariant in the history-model implementation and shared trusted verification primitives once the transitional `WorkflowLineageId` representation becomes explicit `GrimoireId` ownership. A forged cross-Grimoire parent reference must be rejected through the same shared validation path used by ordinary access and exhaustive verification.
- **Why deferred:** The current M1 storage schema predates explicit Grimoire/Bloodline authority records. Implementing the check in isolation would harden transitional storage while the surrounding authority model is about to change; it should land as part of that bounded migration rather than as another M1 special case.
- **Status:** Pending

## RitualRevision tether-resolution machinery (2026-08-26)
- **Deferred from:** accepted semantics in `docs/ritual-revision-tethering-semantics.md`.
- **Architecture decision:** Every RitualRevision belongs to exactly one Grimoire. Tethered means authoritative placement in that Grimoire's root-connected revision ancestry; untethered means Grimoire membership is known but that placement is unresolved. Untethered disconnected components may preserve exact internal ancestry. Untethered revisions cannot participate in Bloodlines. Missing local ancestry data is a storage/replication condition, not untethered genealogy.
- **What remains:** Choose the additive authority record(s) that later attach an untethered revision/component without rewriting immutable RitualRevision observations. The representation must distinguish an affirmative Grimoire root from an unresolved boundary, support candidate-placement evidence without promoting ambiguity to ancestry, preserve strict intra-Grimoire ancestry, and allow shared trusted validation to derive tethered/untethered state consistently.
- **Open design:** Whether attachment is represented by a dedicated `Tether`/ancestry-resolution event, by a more general explicit ancestry-relation family, or by another additive record shape; how component-level state is indexed; actor/time/provenance fields; CLI reconciliation affordances.
- **Status:** Pending

## Cross-Grimoire fork and derivation operations (2026-08-26)
- **Deferred from:** `docs/history-identity-vocabulary.md` strict intra-Grimoire ancestry decision.
- **What:** Design and implement explicit cross-Grimoire operations and provenance records. The required first-class case is forking a new Grimoire from an existing RitualRevision. The new Grimoire receives a new `GrimoireId`; its root RitualRevision has no parent outside its own Grimoire; a separate authoritative relationship records the source Grimoire/revision from which it was forked or derived.
- **Boundary:** Creating another Bloodline from an existing RitualRevision is an intra-Grimoire maintained-continuation operation. Forking a Grimoire is a new enduring workflow-history identity. These operations must not collapse into one command or one ancestry relation merely because both begin from an existing revision.
- **Open design:** Exact record family, actor/time fields, whether fork/import/extraction/derivation share one generalized provenance relation, entity-correspondence behavior across the boundary, and exact CLI spelling. Future operations may include import, extraction, derivation, or explicit correspondence/reconciliation, but none may encode cross-Grimoire links in `RitualRevision.parents`.
- **Status:** Pending

## Principal and invocation provenance implementation (2026-08-26)
- **Deferred from:** accepted semantics in `docs/principal-and-invocation-provenance.md` and persistence-schema-freeze requirement 3.
- **Architecture decision:** Principal identity, invocation/cause, `ExecutorInstanceId`, and authorship/source provenance are separate dimensions. Principal profiles are machine/user-local by default. Selection precedence is explicit invocation principal, then session/invocation-context principal, then configured default principal, then `unknown`. Human-versus-agent identity is never inferred from TTY/process/shell heuristics. Configured or explicitly selected profiles are asserted provenance unless stronger authentication evidence says otherwise.
- **What remains:** Freeze the exact persisted principal/principal-use record shape and scope of stable principal IDs; choose configuration/session/CLI/API transport; determine which authority-event families carry direct principal-use evidence versus derive it through causal references; integrate the fields with the history-authority migration, Capture/Publish records, and timing model.
- **Boundary:** `ExecutorInstanceId` remains the pseudonymous execution-environment identity already defined in `docs/execution-identity-and-environment.md`. Preserve does not assign authorship to immutable content. A principal recording/importing pre-existing content does not thereby become its author.
- **Why deferred:** The semantic model is settled, but PR #16's transitional M1 records do not yet have the final authority-event families into which principal-use evidence belongs. Adding fields piecemeal to transitional records would pre-empt the broader history-schema migration.
- **Status:** Pending

## Operation-message record and surface integration (2026-08-26)
- **Deferred from:** accepted semantics in `docs/operation-message-semantics.md`.
- **Architecture decision:** Authority-bearing observations/effects may carry an optional immutable explanatory message. Messages attach to the observation rather than changing the meaning of preserved semantic values. Direct invocation messages derive their attribution from the invocation principal. Ritual effects may receive a literal message or bind an ordinary immutable text-bearing output into a dedicated message annotation slot. Message bindings use normal dataflow: their source, availability, Gather/selection provenance, and exact resolved value remain reconstructable, while GIWRI does not interpret the message text as effect mode, target, policy, selection, disposition, or trust. Messages do not ambiently cascade through causal descendants.
- **What remains:** Choose exact persisted field/type names, CLI/API affordances, size/UTF-8/multiline limits, Ritual literal/binding syntax, and how the resolved message value is referenced/rendered on the authority observation. Reconcile transitional M1 `--note` / `provenance_note` fields with the generic operation-message model where appropriate.
- **Why deferred:** The generic semantics are settled, including generated-message dataflow, but the final authority-event record families and Ritual surface are not yet frozen. Implementing a generic message field across transitional records now would create churn without changing M1 behavior.
- **Status:** Pending
