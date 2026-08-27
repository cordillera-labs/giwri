# History authority record-shape sketch

**Status:** Draft for architecture review as of 2026-08-26. This document does **not** freeze persisted field names, serialization, storage layout, CLI spelling, or the proposed decomposition below. It translates the currently accepted history, tethering, Bloodline, principal, timing, and operation-message semantics into a concrete V1 record-family sketch so the schema can be reviewed as a whole.

This document should be read with:

- `history-identity-vocabulary.md`;
- `ritual-revision-tethering-semantics.md`;
- `bloodline-advancement-semantics.md`;
- `principal-and-invocation-provenance.md`;
- `observation-timing-semantics.md`;
- `operation-message-semantics.md`;
- persistence requirement 17 in `persistence-schema-freeze-requirements.md`.

Where this sketch conflicts with an accepted semantic document, the accepted semantic document wins.

---

## 1. Design objective

The V1 history schema should keep the authority model small and make derived concepts remain derived.

The accepted architecture already requires:

- every independently created durable historical fact to have its own opaque UUIDv7 identity;
- immutable semantic content to use content-derived identity instead;
- every RitualRevision to belong to exactly one Grimoire;
- RitualRevision ancestry to be strictly intra-Grimoire;
- exact content equality to establish correspondence only, never historical provenance;
- Bloodline membership to be declared per-revision via an append-only inclusion chain, separate from revision ancestry;
- Scion state to be derived from the revision graph and effective Bloodline membership rather than stored as a mutable head;
- tether resolution to be additive and to change ancestry authority only;
- tethering never to change Bloodline membership implicitly;
- principal, invocation cause, executor, authorship/source provenance, timing, and optional explanatory messages to remain distinct dimensions.

The proposed record family is therefore deliberately narrow:

```text
Grimoire
RitualRevision
TetherResolution
Bloodline
BloodlineInclusion
GrimoireDerivation   // narrow first-class cross-Grimoire case
```

The schema should **not** introduce durable records merely to cache graph queries such as current Scion, tethered status, effective Bloodline membership, or untethered-component membership.

---

## 2. Common authority context

Many history records below are independently created authority-bearing observations. A reusable conceptual envelope avoids repeating the same provenance dimensions while leaving physical decomposition open.

```text
AuthorityContext
    timestamp: ObservationTimestamp
    principal: PrincipalUse
    invocation: InvocationCause
    executor?: ExecutorInstanceId
    message?: OperationMessage
```

This is a conceptual grouping, not yet a proposal that these fields must serialize as one nested object.

The dimensions remain independent:

- `principal` identifies the human, agent, service, or unknown principal whose authority was exercised;
- `invocation` records the immediate invocation/cause independently of principal identity;
- `executor` identifies the pseudonymous GIWRI execution environment that physically performed the operation, when applicable;
- `timestamp` is the explicit wall-clock chronology observation and does not determine causality;
- `message` is optional immutable explanatory annotation and does not alter operation semantics.

Content authorship/source provenance remains separate from this envelope because the principal that records or imports pre-existing content is not thereby its author.

---

## 3. Grimoire

### Proposed shape

```text
Grimoire
    id: GrimoireId
    authority: AuthorityContext
    label?: string
```

`GrimoireId` is proposed to be the UUIDv7 identity of the Grimoire-creation authority itself rather than introducing both a `GrimoireId` and a separate `GrimoireCreatedId`.

`label` is shown only as a likely human-facing metadata field. Whether labels are persisted here, represented as independent naming observations, or omitted from the first schema remains open.

### Deliberately absent

The Grimoire record should not contain:

```text
root_revision
current_revision
latest_revision
bloodlines[]
project
owner_project
```

The Grimoire is the enduring identity envelope. Root ancestry is established by the RitualRevision history model, and Bloodlines are independent maintained-selection authorities.

A Grimoire may therefore be representable before its first RitualRevision is recorded. Once populated as an ordinary workflow-history entity, verification should be able to establish exactly one affirmative Grimoire root from the authoritative revision ancestry.

### Grimoires float across projects

A Grimoire is not owned by or contained within a project. It is a globally portable historical entity whose `GrimoireId` (UUIDv7) is unique across all projects and stores that may ever encounter it.

A workflow that is useful across multiple projects — a code-review workflow, a deployment pipeline, a shared evaluation harness — should be one Grimoire whose observation history is synchronized between projects rather than fragile symlinks, copied files, or project-specific forks that drift.

A project's relationship to a Grimoire is consumption, not ownership:

```text
Project P
    uses Grimoire G, Bloodline "stable"
```

That binding is a project-state fact, not a Grimoire-level record. It may live within project-state snapshots (the content that Chronicles traverse) or require its own relationship record — that decomposition is open. Recording a new RitualRevision or including it on a Bloodline operates on the Grimoire directly, regardless of which project the operator happens to be working in.

Multiple projects using the same Grimoire converge on its observation history through the same mechanism as two offline executors: identical observations (same UUIDv7) merge idempotently; concurrent inclusion changes are detectable forks requiring reconciliation.

### Storage topology

On a single machine, Grimoire observations live in one machine-local store that all projects on that machine reference as views. This prevents multiple projects sharing a machine from drifting apart — there is one source of truth locally, and project stores are projections into it rather than independent copies.

When a project is cloned or exported (the portable unit), the relevant Grimoire observations are materialized into the clone. The clone is self-contained: it carries everything needed to reconstruct the Grimoire state it references without requiring access to the originating machine's store. On the receiving machine, those observations merge into its own local Grimoire store by ordinary UUID-based convergence — identical observations deduplicate, and concurrent authority changes (e.g., inclusion-chain forks) surface as conflicts requiring reconciliation.

This gives three properties simultaneously:

- **local consistency** — projects on the same machine cannot see divergent Grimoire state;
- **portable self-containment** — a cloned project carries its Grimoire slice and works offline;
- **convergent merge** — when clones rejoin, UUID identity makes observation merge idempotent.

The exact mechanism for the machine-local store (embedded database, filesystem layout, content-addressed pool) and the clone materialization format are implementation details. The identity model and authority semantics do not depend on them.

---

## 4. RitualRevision

Persistence requirement 17 already settles most of the revision record's content-identity roles. This sketch migrates that shape from the transitional `DefinitionRevision` / `WorkflowLineageId` vocabulary into the accepted `RitualRevision` / `GrimoireId` model and makes root-versus-unresolved ancestry representationally explicit.

### Proposed shape

```text
RitualRevision
    id: RitualRevisionId
    grimoire: GrimoireId

    ancestry:
        Root

      | Parents
            parents: [RitualRevisionId, ...]

      | Unresolved

    document_snapshot: ContentDigest<definition-text>

    normalized:
        ritual: ContentDigest<normalized-definition>
        fault_overlay?: ContentDigest<normalized-fault-overlay>
        run_metadata?: ContentDigest<normalized-run-metadata>

    normalization_schema: Version

    authority: AuthorityContext

    authorship?: AuthorshipEvidence
    source?: SourceEvidence
```

Exact content-digest wrapping and schema-version placement should reuse the already-settled canonical content identity contract rather than inventing a history-specific encoding.

### Proposed ancestry interpretation

The key review proposal is the explicit ancestry sum type:

```text
Root
    affirmative claim that this revision is the Grimoire root

Parents [...]
    authored parentage is authoritative in the observation

Unresolved
    the revision belongs to the Grimoire, but its placement into
    the Grimoire's root-connected ancestry is entirely unresolved
```

This directly prevents the forbidden collapse between:

```text
parents = [] because this is an affirmative root
```

and:

```text
parents unresolved because the component attachment is unknown
```

### Settled: `Unresolved` carries no parent fields

`Unresolved` means the revision's placement into the Grimoire's root-connected ancestry is entirely unknown. It carries no `known_parents` field.

Disconnected components with trustworthy internal ancestry are already representable: interior revisions use `Parents [...]` normally, and only the boundary revision — the one whose external attachment is unresolved — uses `Unresolved`:

```text
D43
    ancestry = Unresolved

D44
    ancestry = Parents [D43]

D45
    ancestry = Parents [D44]
```

A stricter `Unresolved` is easier to validate and avoids open-world parent-set interpretation ("are these all the parents, or might there be more?"). If a future operation needs to record partial parent knowledge on a boundary revision, that can be introduced as a new ancestry variant or an additive record without weakening V1 validation.

### Provenance split

`authority.principal` answers who exercised authority to record the RitualRevision observation.

`authorship` answers who or what authored the content only when GIWRI has evidence supporting that claim.

`source` may preserve external/import provenance independently of both.

Importing or recording pre-existing bytes must not silently assign authorship to the importing principal.

---

## 5. TetherResolution

Tethering is intentionally minimal. Its authority is only to establish ancestry that was unresolved when an immutable RitualRevision was originally recorded.

### Proposed shape

```text
TetherResolution
    id: TetherResolutionId
    subject: RitualRevisionId
    parents: [RitualRevisionId, ...]
    authority: AuthorityContext
```

The record means conceptually:

> For `subject`, these parent relationships are now authoritative ancestry.

It is additive. The original RitualRevision is not rewritten.

Example:

```text
D43
    ancestry = Unresolved

T17
    subject = D43
    parents = [R42]
```

The effective graph now includes:

```text
R42 -> D43
```

while the original `D43` observation remains unchanged.

### Validation invariants

At minimum:

- `subject` and every asserted parent must belong to the same Grimoire;
- the new effective ancestry must remain acyclic;
- candidate/correspondence evidence is insufficient to create this record without an explicit authority operation;
- several parents are legal only when the historical reconciliation/authoring fact genuinely establishes multiple-parent ancestry;
- copied identical `TetherResolution` observations reconverge by UUID identity like other durable historical facts.

Whether `grimoire: GrimoireId` is redundantly persisted on the record or derived from `subject` is a physical-schema decision.

### Deliberately absent

A tether record should not contain:

```text
bloodline
scion
component
observed_frontier
tethered = true
```

Tethering changes ancestry authority only. Any Bloodline membership change after a successful tether is a separate optional operation via BloodlineInclusion. Cancellation, failure, exit, or non-interactive omission of that later operation leaves every Bloodline unchanged while preserving the tether.

---

## 6. Effective ancestry and derived tetheredness

A conceptual effective-parent query combines ancestry recorded intrinsically on the RitualRevision with any later additive tether authority:

```text
effective_parents(R)
    = intrinsic authoritative parents of R
      union
      additive TetherResolution parent edges targeting R
```

The exact rule needs to respect whatever final `RitualRevision.ancestry` representation is chosen.

Tetheredness is then a derived graph predicate:

```text
tethered(R)
    = R is the affirmative Grimoire Root
      or
      R has authoritative root-connected ancestry through effective_parents
```

No persistent `tethered` boolean is proposed.

Likewise, no durable `UntetheredComponentId` is proposed. Disconnected components are derived graph structure; implementation-specific indexes may materialize them for efficient inspection without becoming semantic authority.

---

## 7. Bloodline

### Proposed shape

```text
Bloodline
    id: BloodlineId
    grimoire: GrimoireId
    name: string
    authority: AuthorityContext
```

`BloodlineId` is proposed to be the UUIDv7 identity of the Bloodline-creation authority rather than requiring a separate creation-event identity.

`name` is included because the accepted concept is specifically a named maintained continuation. Bloodline names are unique within a Grimoire — creating a Bloodline with a name that already exists in the same Grimoire is rejected. Exact renaming, aliasing, and name-validation rules remain open.

### Deliberately absent

The Bloodline record should not contain:

```text
scion
head
current_revision
```

A newly created Bloodline may exist before any revision is included on it.

A convenience operation such as "create Bloodline 'stable' starting from R42" may compose:

```text
record Bloodline B
record BloodlineInclusion on R42 with bloodlines={B}
```

but the two authority records remain distinct.

---

## 8. BloodlineInclusion

Bloodline membership is declared per-revision through an append-only chain of immutable inclusion records. Each RitualRevision has its own independent inclusion chain. The leaf of the chain is the revision's effective Bloodline membership.

### Proposed shape

```text
BloodlineInclusion
    id: BloodlineInclusionId
    revision: RitualRevisionId
    bloodlines: {BloodlineId, ...}
    parent: RitualRevisionId | BloodlineInclusionId
    authority: AuthorityContext
```

The first inclusion for a revision has `parent = revision` (the RitualRevisionId itself). Each subsequent inclusion has `parent = previous BloodlineInclusionId`. This forms a strictly linear chain per revision.

Each inclusion declares the **complete** Bloodline set for that revision — it is a wholesale supersession, not an incremental add/remove. This makes adding and removing Bloodlines equally convenient: the new inclusion simply declares the desired final set.

### Examples

First inclusion — R1 joins Bloodline B:

```text
I1
    revision = R1
    bloodlines = {B}
    parent = R1
```

Later add Bloodline C — supersedes I1:

```text
I2
    revision = R1
    bloodlines = {B, C}
    parent = I1
```

Remove C — supersedes I2:

```text
I3
    revision = R1
    bloodlines = {B}
    parent = I2
```

Effective membership of R1: `{B}` (leaf I3).

### Concurrent conflict

Two inclusions naming the same parent on the same revision fork the chain:

```text
I2a
    revision = R1
    bloodlines = {B, C}
    parent = I1

I2b
    revision = R1
    bloodlines = {B, D}
    parent = I1
```

R1's effective membership is unresolved. The fork is trivially detectable: any inclusion parent with two children is a conflict. The revision's Bloodline membership remains ambiguous until a reconciliation inclusion supersedes one of the rivals.

### Reconciliation

A reconciliation inclusion resolves a fork by naming one of the rival inclusions as its parent. The other rival becomes a dead branch in the inclusion chain:

```text
I3
    revision = R1
    bloodlines = {B, C, D}
    parent = I2a
```

The chain is now: `I1 -> I2a -> I3` (with I2b as a dead branch). Effective membership: `{B, C, D}`.

Whether the dead branch should be explicitly marked or is simply derived as "an inclusion whose parent already has another descendant in the winning chain" is a validation/implementation question.

### Bloodline graphs are derived from revision ancestry and effective membership

To compute Bloodline B's graph at runtime:

1. Walk the revision ancestry graph (effective parents including TetherResolutions).
2. For each revision, read the leaf of its BloodlineInclusion chain to get effective membership.
3. Collect the contiguous path of revisions where B is in the effective set.

**Contiguity is required.** A Bloodline's path through the revision ancestry must be unbroken. If revision R3 includes B, its child R4 does not, and R4's child R5 does, that is a gap — a discontinuity error requiring reconciliation (either include R4 on B, or fork B at the discontinuity into separate Bloodlines).

A revision with no inclusion chain has no Bloodline membership. Revisions may exist in a Grimoire without participating in any Bloodline.

### Relationship to RitualRevision recording

Recording a RitualRevision and including it on a Bloodline are separate authority acts:

- A revision can be recorded with no inclusion — it exists in the Grimoire but is not on any Bloodline.
- An inclusion can be added after the fact — the revision is immutable, but its Bloodline membership is not intrinsic.
- A convenience command may compose both in one user-facing operation while keeping the durable records distinct.

"Advancing" a Bloodline is: record a new RitualRevision, then record a BloodlineInclusion on it that includes the Bloodline. The Scion moves because the leaf revision on B's contiguous path now has B in its effective set.

---

## 9. Derived Scion state

Scion is derived from the revision ancestry graph and effective Bloodline membership, not a persisted object.

Conceptually:

```text
scion(B)
    = the leaf revision(s) of B's contiguous path through the revision DAG
```

If B's path branches (two child revisions both include B from the same parent):

```text
scion_claimants(B) = {R3, R4}
```

and the Bloodline is divergent until the graph converges to a single leaf or one branch drops B from its membership.

No `ScionRecord` or mutable `Bloodline.head` is proposed.

---

## 10. Cross-Grimoire derivation

Strict intra-Grimoire RitualRevision ancestry requires cross-Grimoire fork/derivation provenance to live in a separate authority family.

The first required case is forking a new Grimoire from an existing RitualRevision. This draft intentionally starts narrow rather than prematurely generalizing all possible cross-Grimoire relationships.

### Narrow V1 candidate

```text
GrimoireDerivation
    id: GrimoireDerivationId
    source_revision: RitualRevisionId
    destination_root: RitualRevisionId
    authority: AuthorityContext
```

Validation requires:

```text
source_revision.grimoire != destination_root.grimoire
destination_root.ancestry == Root
```

The relationship is:

```text
Grimoire A
    R12
      |
      | explicit derivation provenance
      v
Grimoire B
    R1' [Root]
```

and **never**:

```text
R1'.parents = [R12]
```

V1 records only fork derivation. There is no relation discriminator — a `GrimoireDerivation` record is a fork. If a future concrete use case demonstrates a genuinely distinct cross-Grimoire relationship, a discriminator or separate record family can be introduced then.

---

## 11. Whole-model example

Revision authority:

```text
Grimoire G
    |
    +-- R1 [Root]
    |
    +-- R2 [Parents R1]
    |
    +-- R3 [Parents R2]

    D4 [Unresolved]
     |
    D5 [Parents D4]
```

BloodlineInclusion state:

```text
Bloodline B "stable"

R1: I1(bloodlines={B}, parent=R1)
R2: I2(bloodlines={B}, parent=R2)
R3: I3(bloodlines={B}, parent=R3)
D4: (no inclusion)
D5: (no inclusion)
```

Bloodline B's contiguous path: R1 -> R2 -> R3. Scion: R3.

Later — tether D4:

```text
TetherResolution T1
    subject = D4
    parents = [R3]
```

Effective revision DAG:

```text
R1 -> R2 -> R3 -> D4 -> D5
```

Bloodline B still resolves to R3 — D4 and D5 have no inclusion declaring B. The CLI may offer to include D4 and D5 on B, but no membership changes automatically.

An explicit inclusion operation:

```text
D4: I4(bloodlines={B}, parent=D4)
D5: I5(bloodlines={B}, parent=D5)
```

Now B's contiguous path is R1 -> R2 -> R3 -> D4 -> D5. Scion: D5.

A successful `T1` with no subsequent inclusions is complete and valid history.

---

## 12. Records deliberately not proposed

The following should remain derived unless later requirements demonstrate otherwise:

```text
ScionRecord
CurrentBloodlineHead
BloodlineAdvance              // replaced by BloodlineInclusion chain model
Grimoire.latest_revision
RitualRevision.tethered
RitualRevision.bloodlines     // derived from effective BloodlineInclusion leaf
UntetheredComponentId
TetherResolution.bloodline
Grimoire.project
GrimoireOwnership
```

Indexes, caches, materialized views, or query accelerators may represent some of these physically, but they must be rebuildable from authoritative records and must not acquire independent semantic authority.

---

## 13. Primary review questions

This draft is intended to make the remaining schema review concrete. The highest-value questions are:

1. ~~**RitualRevision ancestry variant:**~~ Settled. `Root | Parents | Unresolved` with no `known_parents` on `Unresolved`. Boundary revisions carry no partial parent knowledge; interior revisions within a disconnected component use `Parents` normally.
2. ~~**TetherResolution completeness:**~~ Settled. `subject + parents + authority` is sufficient. Tethering is an explicit operator reconciliation operation; content correspondence is not provenance and does not belong on the tether record. Any additional justification lives in the authority context's message field.
3. ~~**Identity/co-identity of creation facts:**~~ Settled. Entity identity and creation-observation identity are the same record. `GrimoireId` is the UUIDv7 of the Grimoire creation observation; `BloodlineId` is the UUIDv7 of the Bloodline creation observation. Both creation records serve as validation anchors — a RitualRevision referencing a nonexistent GrimoireId or a BloodlineInclusion naming a nonexistent BloodlineId is rejected. The Grimoire record carries minimal data beyond its id and provenance; the Bloodline record additionally carries the name binding.
4. ~~**Bloodline naming:**~~ Settled. Bloodline names are unique within a Grimoire. Renaming and aliasing remain open.
5. ~~**BloodlineInclusion reconciliation:**~~ Settled. Dead branches are purely derived from the immutable inclusion chain structure — no explicit mark. A dead branch is an inclusion whose parent already has another child in the winning chain. Performance concerns (aggregation, dead-branch detection) are addressed by mutable caches constructed from the immutable records, not by adding fields to the records themselves.
6. ~~**Contiguity enforcement timing:**~~ Settled. Contiguity is enforced at write time. The store rejects operations that would produce non-contiguous Bloodlines or Chronicles. Under normal operation, contiguity gaps are not expected — the enforcement hardens against edge cases such as decentralized collisions, non-atomic state meeting hardware failure, or partial merge artifacts, not against routine workflow behavior.
7. ~~**Cross-Grimoire derivation scope:**~~ Settled. V1 records only fork. No relation discriminator — a `GrimoireDerivation` is a fork. Extraction, import, and other speculative relations are either special cases of fork or belong to other provenance dimensions.
8. ~~**AuthorityContext decomposition:**~~ Settled. Authority context is inline on every record. The timestamp is integral to each observation, so the context is never identical across records and there is nothing to deduplicate. Normalizing into referenced provenance records would add indirection without benefit.
9. ~~**Crash-atomicity consequences:**~~ Settled. Each primitive authority record (RitualRevision, BloodlineInclusion, TetherResolution, etc.) is individually atomic. Porcelain commands compose multiple atomic primitives. If a composition fails partway, the resulting state is valid but incomplete — a revision without inclusion, a tether without post-tether inclusion, etc. are consistent history, not corruption. The UI must surface incomplete compositions as reconciliation opportunities so operators know what still needs attention.
10. ~~**GrimoireId scope under cross-project sharing:**~~ Settled. Grimoires float across projects. GrimoireId (UUIDv7) is globally unique by construction. A project's use of a Grimoire/Bloodline is a project-state fact, not Grimoire-level ownership. The synchronization mechanism remains open.
11. ~~**Project-Grimoire binding:**~~ Settled. A project may reference any number of Grimoires. Commands always name which Grimoire/Ritual they operate on — the Ritual and its Grimoire share a human-facing name so operators use one identifier, not two. The project definition (e.g., `giwri.toml`) provides default Bloodline selections only; Grimoire/Ritual naming is always explicit. Any Bloodline in a Grimoire remains usable via explicit argument. No separate relationship record family is needed.
12. ~~**Grimoire storage topology:**~~ Settled. Machine-local Grimoire store is the single source of truth; project stores are views into it. Cloning/exporting a project materializes the relevant Grimoire slice into a self-contained portable unit. On the receiving machine, observations merge into the local store by UUID-based convergence. Implementation details (store format, materialization encoding) remain open.

The answers to these questions should be reconciled against the existing persistence requirements before any of these shapes become durable-schema commitments.
