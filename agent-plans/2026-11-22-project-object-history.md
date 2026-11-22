# Plan: project-scoped object history and reusable selection authority

**Date:** 2026-11-22
**Status:** Not Started
**Scope:** Design and, only after separate authorization, implement a small project-scoped, branch-independent history primitive for durable application-defined objects (plans, issues, review artifacts, annotations). Reuse GIWRI's logical CAS, RecordRegistry, causal-history/convergence laws, and proven Bloodline selection-frontier machinery where possible. Define a shared mechanism for explicit selection, rival detection, and reconciliation without hard-coding any application's state machine or accidentally weakening existing Bloodline history.
**Consumes:** `docs/causal-history-and-convergence-semantics.md`; `docs/record-registry-semantics.md`; `docs/decentralized-project-state.md`; `docs/project-state-lineage-and-selection.md`; `docs/bloodline-advancement-semantics.md`; `docs/history-authority-record-shape-sketch.md`; `docs/definition-revision-store.md`; `docs/history-identity-vocabulary.md`; `docs/persistence-schema-freeze-requirements.md`; `docs/retention-residency-and-archive-semantics.md`; `docs/principal-and-invocation-provenance.md`; `agent-plans/2026-09-09-project-identity.md`; `crates/giwri-domain/src/record.rs`; `crates/giwri-history/src/{advance.rs,history_query.rs,history_validation.rs}`; `CLAUDE.md`.
**Unblocks:** local-first, Git-branch-independent plan and issue histories; concurrent multi-agent collaboration in separate worktrees and on separate machines; application-owned projections and workflows; later exchange through GIWRI's transport-neutral replica/bundle machinery; real-world reconciliation exercises that also test whether Bloodline rollback deserves a narrowly authorized extension.
**Does not implement:** recurrence, a general issue tracker, Plan Tracker's current states or API, arbitrary GitHub/Linear parity, automatic semantic merges, a hosted coordination service, a new physical object store, global consensus, full network sync, arbitrary agent access to engine-private persistence, new execution-kernel semantics, or any code change merely by accepting this plan. Existing recurrence work proceeds independently.

## 1. Motivation and placement

GIWRI already distinguishes three lifecycles:

- Portable **Grimoire/Ritual** histories belong to no single project; projects consume them.
- Versioned **ProjectState** trees/Chronicles describe immutable captured working-state ancestry and maintained selection. They are not a home for branch-independent coordination state.
- **Project-scoped collaborative objects** belong to a durable `ProjectId` but not to a Git branch, working tree, ProjectState revision, or machine. A plan can coordinate several branches; an issue can predate its implementation and outlive those branches.

The proposal is a *logical authority namespace*, not a second CAS or an alias for a source tree. A copied replica preserves the same `ProjectId` and object identities; an intentional project fork must use explicitly defined fork semantics. `ProjectId` is **attribution**, not an authorization credential. Any authority over agent writes must come from separately enforced capabilities or verified principals.

The present architecture preserves record bodies as immutable CAS values and admits authoritative observations through `RecordRegistry`. `RecordKind` is intentionally closed, so extension must be an explicit, reviewable change to the record-admission boundary—not arbitrary unvalidated record kinds created by application code. Possible designs are (a) one canonical project-object record family with an extensible, versioned payload reference, or (b) a separately validated logical authority registry sharing the same CAS. **Do not pick one without evaluating validation, schema evolution, retention roots, registry enumeration, and replica convergence against the existing invariants.**

## 2. Minimal semantics to establish

1. **Stable identity and scope.** A project-object identity is stable through revisions, branch switches, offline copies and imports; its initial project association is an immutable, validated fact. Event/observation identity is distinct from object identity and content digest. Cross-project links do not silently transfer ownership.
2. **Immutable updates.** An application submits canonical payload bytes or a content reference, versioned schema/codec identity, the object and its observed causal basis, and provenance. The logical store preserves bytes before admitting authority. Different concurrent observations remain different facts; the same ID with different bodies fails closed.
3. **Application-owned meaning.** The core never assigns statuses such as `draft`, `blocked`, `closed` or `approved`. Applications define versioned schemas, validation, projectors, and lifecycle policy; unknown schema versions must remain preservable and verifiable without being misinterpreted. Avoid imposing one linear revision chain on append-only comments or independent observations.
4. **Links without lifecycle coupling.** Typed/opaque links can refer to other project objects, exact Ritual revisions, ProjectState revisions, execution evidence, or external Git commits. GIWRI preserves declared relationships and verifies what it can; it neither infers semantic meaning nor claims unavailable referents exist. Do not conflate a link with an authoritative causal ancestry edge.
5. **Replicable authority, not assumed transport.** The same identity-compatible history join (commutative, associative, idempotent) must apply when observations arrive in any order. The namespace remains independent of Git refs and external services; bundle/import is an initial test vehicle, not a prerequisite for the first local API. Metadata/history completeness and physical payload residency remain separate.
6. **Sandbox boundary.** A sandboxed agent gets a narrow local API with explicit project and operation scope, not raw write access to CAS/registry or another project's namespace. Record provenance does not itself grant authority.

## 3. Shared selection/reconciliation primitive

Bloodline precedent: `BloodlineAdvance` records a target and the exact **observed selection-event frontier**. The derived query returns `Unselected`, one Scion, or rival claimants. Concurrent selection facts remain valid; a subsequent selection explicitly observes the rival frontier. A late timestamp never wins.

The reusable candidate primitive is:

- a maintained selection identity (scoped to its owning history/object);
- an immutable selection decision naming an exact target and the exact observed **decision** frontier (not simply the content DAG tips);
- validation of referents, canonical frontier sets, and causal invariants;
- deterministic projection of unselected / uniquely selected / rival state;
- an explicit reconcile operation that observes all known rivals, subject to domain policy.

**Separate selection causality, authored revision ancestry, and admissible target policy.** Do not assume revisions always need selection: multiple comments or independent facts may simply coexist. Competing status/revision decisions can be exposed as unresolved until the application supplies a policy or an authorized explicit reconciliation.

Operations to evaluate as *application-facing compositions*, not necessarily distinct record kinds:

- **Select one existing candidate:** acknowledge rival selection decisions and nominate one.
- **Merge:** author an immutable revision with truthful parentage, then nominate it with a distinct selection decision; selection is not evidence of a textual or semantic merge.
- **Rewind / reject newer candidates:** intentionally nominate an earlier content revision as the continuation while preserving later revisions and the new selection decision. Subsequent authorship must record truthful ancestry from its actual base.

**Important existing Bloodline restriction:** `docs/bloodline-advancement-semantics.md` §7 and `HistoryClosure::absorb_advance` require ordinary selection targets to equal or descend from a target in the observed frontier. A generic allow-backward flag would change accepted history semantics. Evaluate two honest designs before any change: (A) explicit opt-in rewind authority with a distinct validation rule, or (B) preserve monotone Bloodline target policy and create a new descendant carrying the desired old content. Compare their semantics for future authorship, user explanation, retained evidence, legacy record compatibility and replay. Do **not** redefine existing `BloodlineAdvance` silently.

If two offline agents resolve the same frontier independently, their reconciliation events are themselves rivals on convergence. One unresolved selection blocks operations that require a unique head, but it must not prevent independent additive evidence from being recorded.

## 4. Required concrete scenarios

| Scenario | Required property |
| --- | --- |
| Two offline agents append comments to one issue | Both survive; no invented scalar conflict |
| Agent A closes while B records work in progress without observing that closure | Both facts survive, causality is explicit; app chooses contested/closed/reopen semantics |
| Two agents select different revisions from one observed frontier | Rival claimants surfaced independent of import order or timestamps |
| Reconcile rivals by choosing an existing candidate | One explicit acknowledged decision produces an unambiguous projection |
| Reconcile with a new merged revision | Truthful merge ancestry is independent from selection authority |
| Rewind from revision R4 to R2 | R3/R4 persist; new selection decision is causally newer; next revision has truthful content ancestry |
| Two disconnected reconciliations choose different targets | New rivals survive; no last-writer-wins |
| Replica imports a duplicate fact; or the same ID with different body | Duplicate idempotent; divergent body rejected without partial authority |
| Same project appears in two Git worktrees/clones, switching Git branches | Stable project-object identity; working tree does not choose object's revision |
| Copied project intentionally forks; sandboxed agent attempts cross-project write | No accidental identity split or unauthorized cross-project mutation |
| Old/unknown application schema and unavailable external referent | Preservation/verification possible; unsupported interpretation is explicit |
| Payload absent locally but authoritative record known | Missing residency cannot be interpreted as logical deletion |

Tests must include permutation-based import order, adversarial/stale-frontier cases, repeated exchange, fail-closed corruption, and deterministic derived views. Distinguish what is exercisable locally now from transport-level conformance to be added when the replica layer exists.

## 5. Open design decisions — resolve by evidence before freezing the schema

- Does a *single* generic project-object authority family on the existing `RecordRegistry` meet the intended schema neutrality, or does a separate registry namespace provide a necessary semantic boundary? Prefer the smaller valid choice; never duplicate immutable byte storage.
- Is the durable event shape one generic revision/operation family, or should creation, additive contribution, and selection be separate narrow families? Minimize authority-encoding ambiguity without hard-coding application semantics.
- How should opaque application schema identity, canonicalization, unknown-version preservation, and optional schema migrations work? Who validates payloads versus the generic authority envelope?
- How are project forks, cross-project references, and missing referenced objects represented without laundering identities or claiming provenance not known?
- Do generic links need explicit causal roles, or is a small closed set of integrity-relevant edge kinds plus application-owned opaque links safer?
- Which selection policies are generic validator parameters versus domain-specific validators, especially for Bloodline backward selection? Evaluate compatibility with all existing accepted history fixtures.
- How should retention roots and enumerate/verify/reclaim work for generic references and future sparse replicas? Unknown schema must not silently lead to reclamation of reachable payload.
- Which operations need actual online coordination or write authorization, as opposed to offline fact convergence? Never promise global, instantaneous agreement between disconnected machines.

## 6. Implementation sequence (requires separate authorization)

### 1. Red/green behavioral contract — tests before implementation
- [ ] Add fixture-driven tests specifying stable project-object identity and project scope, durable preservation/admission, unknown schema, link validation, replay/idempotence and same-ID/different-body rejection.
- [ ] Add divergent-history tests for additive observations, rival selection, reconciliation, simultaneous resolutions, stale frontier and restore/rewind, with import-order permutations and deterministic projection.
- [ ] Add regression fixtures for existing Bloodline `Selection::{Unselected, Scion, Rival}`, ancestry-monotonic ordinary advancement, explicit rival reconciliation and canonical `observed_frontier` encoding. Record current behavior *before* refactoring.
- [ ] Add authorization/attribution tests proving `ProjectId` alone is not a credential and sandbox access cannot mutate engine-private authority.
- [ ] Write the initially failing test matrix against the chosen minimal API and link each case to a durable architecture law; where future cross-machine transport is unavailable, use independent in-memory/local replicas and deterministic exchange fixtures.

### 2. Resolve the authority shape and freeze only the generic contract
- [ ] Compare the two namespace/registry options against RecordRegistry validation, canonical record schema, identity/codec versioning, retention, provenance and crash barriers; document the decision and rejected alternative in `docs/`.
- [ ] Decide the smallest creation/update/link/selection record decomposition; preserve existing historical-record validation and reject unknown authority types without treating unknown *application payloads* as corrupt.
- [ ] Define truthful ancestry vs selection causality and a domain-neutral selector/query interface; decide how optional rewind is represented without rewriting old facts or silently altering Bloodline V1 guarantees.
- [ ] Obtain an explicit architecture review before changes to frozen record kinds, digests, encodings or Bloodline validation.

### 3. Implement generic storage and selection primitives
- [ ] Extend existing CAS/RecordRegistry integration through the chosen narrow authority boundary (no second physical store); implement typed preservation-before-record and scoped enumeration/verification.
- [ ] Implement additive project-object facts, immutable authoring revisions, typed/opaque links and deterministic read projections without application-specific fields.
- [ ] Extract/reuse frontiers, rival queries and explicit reconciliation while preserving Bloodline source compatibility; add explicit rewind only if the reviewed semantic contract authorizes it.
- [ ] Add retention/reclamation traversal and integrity checks for known/unknown application payload schemas, with no silent data loss.
- [ ] Expose a narrow local API/CLI and agent-safe capability boundary; no direct untrusted registry access.

### 4. Dogfood through two adapters and independent replicas
- [ ] Implement the smallest Plan Tracker adapter as a consumer (do not transplant its current state machine); edit one real plan from two independent workspaces/agents and resolve the divergence.
- [ ] Exercise a minimal issue adapter: parallel comments, conflicting close/work-in-progress, selected resolution and rewind, with app-defined interpretation.
- [ ] Validate independent local authority replicas with repeatable bundle/import fixtures; report actual transport gaps separately rather than claiming finished network sync.
- [ ] Record friction, unsupported operations and useful counterexamples in the plan before expanding scope.

### 5. Final verification and documentation
- [ ] Run architecture checks, formatting, pedantic Clippy with warnings denied, complete relevant Rust workspace tests, and `scripts/coverage.sh` with the repository's full line/function and documented region thresholds; fix failures.
- [ ] Update normative `docs/` specifications and user-facing API descriptions only for **implemented, reviewed** semantics, keeping proposals distinguishable from accepted invariants.
- [ ] Verify old Bloodline histories retain their original meaning and all new reconciliation tests pass; record any approved migration/compatibility boundary.
- [ ] Set this plan to `Complete` only when all non-deferred checklist items and validation are finished.

## 7. Sequencing / review gate

This is a design and integration plan, **not authorization to start implementation**. The ongoing recurrence milestone is independent and remains prioritized for making GIWRI useful in real daily workflows. The smallest early proof here is an offline/local, two-replica project-object history and a real plan-update/reconciliation case. Do not make the plan tracker, hosted replication or an elaborate issue-management UI prerequisites for the core proof.

Before implementing, resolve the record-family/namespace shape and Bloodline rewind compatibility in an architecture review; then implement test-first, with real-world friction informing later scope.
