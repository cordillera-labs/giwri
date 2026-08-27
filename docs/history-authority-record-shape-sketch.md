# History authority record-shape sketch

**Status:** accepted V1 logical history-authority record shape as of 2026-08-27. Exact persisted field spelling, serialization, physical layout, indexes, and CLI/API surface remain implementation details unless frozen by a narrower normative document.

This document records the sparse `BloodlineAdvance` authority model after reviewing a more expressive per-revision `BloodlineInclusion` proposal. The inclusion model was useful for exposing edge cases, but it required GIWRI to persist and maintain classifications about intermediate revisions that were not themselves independent selection decisions. The advance model better preserves the accepted separation between authoring ancestry and maintained-selection authority, especially for sparse advancement, reticulate ancestry, tether recovery, and decentralized divergence.

This document should be read with:

- `history-identity-vocabulary.md`;
- `ritual-revision-tethering-semantics.md`;
- `bloodline-advancement-semantics.md`;
- `principal-and-invocation-provenance.md`;
- `observation-timing-semantics.md`;
- `operation-message-semantics.md`;
- `record-registry-semantics.md`;
- `crash-and-power-loss-durability-contract.md`;
- persistence requirement 17 in `persistence-schema-freeze-requirements.md`.

Where this sketch conflicts with a narrower accepted semantic document, the narrower accepted semantic document wins.

---

## 1. Design objective

The V1 history schema should keep the authority model small and make derived concepts remain derived.

A useful review principle is:

> **Persist authority decisions, not every derived classification those decisions make possible.**

This is the history-schema form of the broader GIWRI law:

> **Preserve observations; recompute interpretations.**

The accepted architecture already requires:

- every independently created durable historical fact to have its own opaque UUIDv7 identity;
- immutable semantic content to use content-derived identity instead;
- every RitualRevision to belong to exactly one Grimoire;
- RitualRevision ancestry to be strictly intra-Grimoire;
- exact content equality to establish correspondence only, never historical provenance;
- Bloodline selection authority to remain separate from RitualRevision authoring ancestry;
- Bloodline advancement to be sparse: selecting a descendant does not require assigning Bloodline membership to every intermediate revision;
- Scion state to be derived from immutable Bloodline advancement history rather than stored as a mutable head;
- tether resolution to be additive and to change ancestry authority only;
- tethering never to advance a Bloodline or move a Scion implicitly;
- principal, invocation cause, executor, authorship/source provenance, timing, and optional explanatory messages to remain distinct dimensions.

The accepted record family is deliberately narrow:

```text
Grimoire
RitualRevision
TetherResolution
Bloodline
BloodlineAdvance
GrimoireDerivation   // fork-only V1 cross-Grimoire case
```

The schema should **not** introduce durable records merely to cache or maintain derived queries such as current Scion, tethered status, per-revision Bloodline membership, a Bloodline's inferred historical corridor, or untethered-component membership.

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

For this sketch, authority context is expected to serialize inline with each observation rather than through a separately deduplicated provenance object. The timestamp is intrinsic to each independently created observation, so generic deduplication would add indirection without useful semantic convergence.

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

`label` is shown only as likely human-facing metadata. Whether labels are immutable here, represented through separate naming observations, or omitted from the first schema remains open.

### Deliberately absent

The Grimoire record should not contain a mutable current-history pointer, project ownership, or a duplicate root pointer:

```text
root_revision
current_revision
latest_revision
bloodlines[]
project
owner_project
```

Root authority lives only on the singular `RitualRevision` whose ancestry variant is `Root`. The Grimoire does not repeat that fact.

### Grimoires float across projects

A Grimoire is not owned by or contained within one project. It is a portable historical entity whose `GrimoireId` remains stable wherever its authoritative observations are copied.

A workflow useful across multiple projects — for example a code-review workflow, deployment pipeline, or shared evaluation harness — can therefore be one Grimoire consumed from several project histories rather than several project-owned workflow identities that drift by copying.

Conceptually:

```text
Project P1
    uses Grimoire G / Bloodline "stable"

Project P2
    uses Grimoire G / Bloodline "experiment"
```

That relationship is project-state/configuration context, not Grimoire ownership. A project may reference any number of Grimoires, and a Grimoire may be referenced by any number of projects.

### Project binding is ordinary `giwri.toml` configuration

V1 project binding should use ordinary project configuration rather than a new history-authority record family. A project-facing Ritual alias names the authoritative Grimoire and may name its default Bloodline by ID:

```toml
[ritual.review]
grimoire = "<GrimoireId>"
default_bloodline = "<BloodlineId>"
```

The IDs are the durable references. Human-facing names remain aliases and display affordances. Explicit invocation may select another Bloodline without changing Grimoire ownership semantics.

Because `giwri.toml` is ordinary project content, its historical configuration can already be preserved through ProjectState history without introducing a separate `ProjectGrimoireBinding` authority family.

### Physical storage modes and V1 sequencing

Logical Grimoire authority is portable and independent of physical store topology. The same authority records and identities must mean the same thing in either supported deployment shape.

V1 ships **portable/local** authority first:

```text
project
    carries the Grimoire authority closure it needs
```

A clone/export is self-contained with respect to the Grimoire observations it references and does not require a machine service.

A later **shared-machine** mode may provide one machine-level Grimoire replica/cache shared by participating projects:

```text
project A --\
project B ---- machine-shared Grimoire replica/cache
project C --/
```

That mode may keep participating projects synchronized on one machine, deduplicate physical storage, and provide shared indexing. It is a storage/deployment topology, not a different logical authority model. A project must remain exportable into a portable authority closure, and copied observations continue to converge by ordinary observation identity.

The exact shared-machine service/database layout, admission policy, synchronization protocol, and cache/index implementation are later storage design. They do not block the V1 logical history schema.

### Root establishment and direct-authoring invariant

Ordinary Grimoire creation must establish the Grimoire and its first `RitualRevision{ancestry = Root}` in one local atomic creation transaction. They remain distinct semantic records, but ordinary creation must not finalize a Grimoire with no usable root solely because the command failed between those writes.

Root authority exists only on the RitualRevision; `Grimoire` does not persist a redundant `root_revision` field.

This local authoring rule does not imply that decentralized merge can prevent every malformed imported history. If imported/merged authority presents multiple distinct affirmative roots for one `GrimoireId`, the store must fail closed and surface an explicit root-history conflict rather than selecting one by arrival order, timestamp, or UUID ordering.

---

## 4. RitualRevision

Persistence requirement 17 already settles most of the revision record's content-identity roles. This sketch migrates that shape from transitional `DefinitionRevision` / `WorkflowLineageId` vocabulary into the accepted `RitualRevision` / `GrimoireId` model and makes root-versus-unresolved ancestry representationally explicit.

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

Exact content-digest wrappers and schema-version placement should reuse the already-settled canonical content identity contract rather than inventing a history-specific encoding.

### Settled ancestry variant

```text
Root
    affirmative claim that this revision is the Grimoire root

Parents [...]
    authored parentage is authoritative in this observation

Unresolved
    the revision belongs to the Grimoire, but its placement into
    the Grimoire's root-connected ancestry is entirely unresolved
```

`Unresolved` carries no partial parent fields.

Disconnected components with trustworthy internal ancestry remain straightforward:

```text
D43
    ancestry = Unresolved

D44
    ancestry = Parents [D43]

D45
    ancestry = Parents [D44]
```

Only the unresolved attachment boundary needs `Unresolved`; interior relationships use ordinary `Parents`.

This stricter representation avoids an open-world parent-set interpretation such as "these parents are known, but perhaps more are still missing." If a demonstrated future use case needs partial parent-set evidence, it should introduce a distinct authority/evidence mechanism rather than weakening the V1 meaning of `Unresolved`.

### Provenance split

`authority.principal` answers who exercised authority to record the RitualRevision observation.

`authorship` answers who or what authored the content only where GIWRI has evidence supporting that claim.

`source` may preserve external/import provenance independently of both.

Importing or recording pre-existing bytes must not silently assign authorship to the importing principal.

---

## 5. TetherResolution

Tethering is intentionally minimal. Its authority is to add authoritative ancestry for a RitualRevision whose intrinsic ancestry was recorded as `Unresolved`.

### Proposed shape

```text
TetherResolution
    id: TetherResolutionId
    subject: RitualRevisionId
    parents: [RitualRevisionId, ...]
    authority: AuthorityContext
```

The record means conceptually:

> For `subject`, every listed parent relation is now authoritatively asserted as true ancestry.

It is additive. The original RitualRevision is not rewritten, and a later TetherResolution may add another true parent relation without invalidating an earlier tether.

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

### Direct-authoring validation invariants

At minimum, an ordinary tether command must reject a write that knowingly violates:

- `subject` and every asserted parent belong to the same Grimoire;
- `subject` was intrinsically recorded with `ancestry = Unresolved`;
- the new effective ancestry remains acyclic;
- candidate/correspondence evidence is not silently promoted to ancestry without an explicit authority decision;
- every listed parent is being explicitly asserted as genuine ancestry rather than merely presented as one of several possible placements.

Copied identical `TetherResolution` observations reconverge by observation identity like other durable facts.

Whether `grimoire: GrimoireId` is redundantly persisted or derived from `subject` is a physical-schema choice.

### Multiple tether assertions compose as ordinary multi-parent ancestry

Two disconnected replicas may independently know different true parent relations for the same historical RitualRevision:

```text
T1: D43 -> [R42]
T2: D43 -> [R39]
```

Because both records explicitly exercise ancestry authority over the **same RitualRevision observation**, convergence means that D43 has both authoritative parent edges:

```text
R42 ----\
         D43
R39 ----/
```

This is ordinary reticulate/multi-parent RitualRevision ancestry, not a second-order tether conflict. It is particularly natural when divergent histories later converge on one historical revision—for example when work from one branch is adopted while preserving truthful descent from the other branch as well.

This does **not** collapse candidate ambiguity into ancestry. The following remains only evidence:

```text
D43 might descend from R42
D43 might descend from R39
```

and creates no parent edge until an explicit authority operation asserts one or both relationships as true ancestry.

The stopping rule is:

> **Before inventing a reconciliation layer, ask whether the underlying authority relation already has a lawful composition.**

RitualRevision ancestry does: explicitly asserted parent edges compose by set union, subject to same-Grimoire and acyclicity invariants. Bloodline selection does not: rival Scion selections cannot be unioned into one resolved selection, which is why Bloodline reconciliation genuinely needs frontier-aware authority.

### Deliberately absent

A tether record should not contain:

```text
bloodline
scion
component
observed_frontier
tethered = true
```

Tethering changes ancestry authority only. Any Bloodline selection after a successful tether is a separate optional `BloodlineAdvance` operation.

If that later interaction is declined, cancelled, exited, fails, or is omitted in non-interactive mode, the truthful tether remains recorded and Bloodline history remains unchanged.

---

## 6. Effective ancestry and derived tetheredness

For a RitualRevision intrinsically recorded with `Parents`, those parent edges remain its authoritative ancestry. For a revision intrinsically recorded as `Unresolved`, later tether authority supplies additive parent edges:

```text
effective_parents(R)
    = intrinsic Parents(R)
      union
      all explicitly asserted TetherResolution parent edges for R
```

A `TetherResolution` may target only a RitualRevision whose intrinsic ancestry variant is `Unresolved`, so ordinary `Parents` revisions do not need a second ancestry-amendment path in V1.

Multiple TetherResolution records targeting the same revision compose monotonically by set union. A second independently asserted parent does not make the revision untethered again and does not require a reconciliation-of-reconciliation layer.

Tetheredness is a derived graph predicate:

```text
tethered(R)
    = R is the affirmative Grimoire Root
      or
      R has authoritative root-connected ancestry through effective_parents
```

No persistent `tethered` boolean is proposed.

Likewise, no durable `UntetheredComponentId` is proposed. Disconnected components are graph structure; implementation indexes may materialize them for efficient inspection without becoming semantic authority.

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

`BloodlineId` is proposed to be the UUIDv7 identity of the Bloodline-creation authority rather than requiring a separate `BloodlineCreatedId`.

A Bloodline is one **named maintained continuation** through a Grimoire's revision history. It does not own a mutable Scion pointer.

### Naming invariant

Normal direct authoring rejects creating a second Bloodline with the same name in one Grimoire.

That local rule does not turn the name into global identity. Two disconnected replicas may independently create distinct Bloodline identities with the same name. After convergence:

```text
same Grimoire
same Bloodline name
different BloodlineIds
    -> ambiguous name lookup
```

Both Bloodlines remain valid and their `BloodlineId`s remain authoritative. GIWRI must not silently choose one by time, arrival order, or UUID ordering. A name-based operation must report the ambiguity and require ID-based disambiguation or another unambiguous qualification.

Interactive/UI surfaces should warn clearly and may recommend renaming one of the colliding Bloodlines. Exact rename-history machinery, aliases, and rename command syntax are deferred until demonstrated use requires them; they are not blockers for the V1 history schema.

### Deliberately absent

The Bloodline record should not contain:

```text
scion
head
current_revision
members[]
```

A newly created Bloodline may exist before any selection is recorded.

A convenience command such as "create Bloodline stable from R42" may compose:

```text
record Bloodline B
record BloodlineAdvance A1 selecting R42
```

but the two authority observations remain distinct.

---

## 8. BloodlineAdvance

Bloodline history is represented by sparse immutable selection events rather than per-revision membership classification.

### Proposed shape

```text
BloodlineAdvance
    id: BloodlineAdvanceId
    bloodline: BloodlineId
    target: RitualRevisionId
    observed_frontier: [BloodlineAdvanceId, ...]   // canonical sorted unique array
    authority: AuthorityContext
```

`observed_frontier` is semantically a set. Its canonical persisted representation is a sorted, duplicate-free array of `BloodlineAdvanceId`s. Ordering therefore has no selection meaning; sorting exists only to make the encoding deterministic.

No redundant `GrimoireId` is persisted on `BloodlineAdvance`: the Bloodline identifies its Grimoire, and validation checks the target through that relation. No separate `first`, `ordinary`, or `reconciliation` kind is persisted; the observed frontier and ordinary semantic validation already distinguish those situations.

This directly represents the accepted law:

> **Advance is an immutable selection event against an exact observed Bloodline frontier.**

A BloodlineAdvance records one authority decision: select this exact revision as a maintained continuation, given this exact selection frontier.

It does **not** classify every revision on the ancestry path as a Bloodline member.

### First selection

The first selection is represented by the same record shape with an empty frontier:

```text
A1
    bloodline = B
    target = R1
    observed_frontier = []
```

No special root/initial-selection variant is required. Concurrent first selections naturally become rival Scion claims under the ordinary frontier semantics.

### Ordinary sparse advancement

Given revision ancestry:

```text
R1 -> R2 -> R3 -> R4 -> R5
```

an ordinary later selection may be:

```text
A2
    bloodline = B
    target = R5
    observed_frontier = [A1]
```

No authority records are required for R2, R3, or R4 merely to state that B now selects R5.

This restraint matters: the authoring DAG already records how R5 descended from R1. Bloodline authority records only the maintained-selection decision.

### Reticulate ancestry does not require invented membership

Suppose revision ancestry is:

```text
       R2 -> R4
      /       \
R1 --         R6
      \       /
       R3 -> R5
```

A Bloodline may validly select:

```text
A1: B -> R1
A2: B -> R6, observed_frontier=[A1]
```

The selection does not need to answer whether B "went through" the upper path, lower path, or both. The revision DAG preserves derivation; the Bloodline observations preserve the explicit maintained selections.

### Validation invariants

At minimum, ordinary direct authoring of an Advance must establish that:

- the `bloodline` exists;
- `target` belongs to the same Grimoire as the Bloodline;
- `target` is tethered under authoritative ancestry;
- `observed_frontier` is canonically sorted and duplicate-free;
- every `observed_frontier` item is an Advance for the same Bloodline;
- the observed frontier is exactly the frontier the operation claims to act against;
- ordinary advancement is ancestry-monotonic according to the accepted Bloodline semantics;
- a known divergent frontier cannot be silently collapsed by an ordinary single-frontier advance.

These are local/direct-operation invariants. Decentralized history merge can still reveal legitimate concurrency that no single local authoring command would have created with full knowledge of the other operation.

---

## 9. Rival Scions and reconciliation

Two legitimate Advances from the same observed frontier do not overwrite one another:

```text
A1 -> R1

A2 -> R8   observed_frontier=[A1]
A3 -> R9   observed_frontier=[A1]
```

After convergence:

```text
Bloodline B
    rival Scion claimants = {R8, R9}
```

This is valid divergent authority state.

Reconciliation observes the complete rival frontier:

```text
A4
    bloodline = B
    target = R8
    observed_frontier = [A2, A3]
```

or, after recording a truthful reconciliation revision:

```text
R10.parents = [R8, R9]

A4
    bloodline = B
    target = R10
    observed_frontier = [A2, A3]
```

The old rival selection observations remain truthful history. Reconciliation adds a new authority observation; it does not retroactively remove Bloodline membership or rewrite either claimant.

This is one reason the sparse Advance model is preferable to per-revision inclusion supersession: resolving succession means recording a new selection decision, not changing the effective historical classification of already-recorded revisions.

---

## 10. Derived Scion and Bloodline historical corridor

Scion is a query over immutable Bloodline advancement history, not a persisted object and not a revision-graph leaf chosen by recency.

Conceptually:

```text
scion(B)
    = target of the unique maximal resolved BloodlineAdvance frontier
```

If the maximal advancement frontier contains several rival Advances:

```text
scion_claimants(B)
    = targets of those rival maximal Advances
```

and the named Bloodline is divergent until explicit reconciliation.

### Sparse selections can induce a richer historical view

Although per-revision Bloodline membership is not persisted, UI/analysis may derive a Bloodline's historical corridor from revision ancestry between consecutive selected anchors.

For example:

```text
A1 selects R1
A2 selects R5
```

and:

```text
R1 -> R2 -> R3 -> R4 -> R5
```

allows a renderer to show the ancestry between R1 and R5 as the historical corridor connecting those maintained selections.

For multiple-parent/reticulate ancestry, that corridor may itself be a subgraph rather than one unique path. GIWRI need not invent a durable answer to which intermediate revisions individually "belong" to the Bloodline when the explicit selection observations did not assert one.

> **Bloodline selection is sparse; Bloodline history is the revision ancestry connecting those sparse selections.**

This is derived interpretation, not another authority record family.

---

## 11. Tethering and Bloodline disposition

The Advance model keeps tethering minimal even in the case that originally motivated the inclusion detour.

Before:

```text
Bloodline "stable" -> Scion R3

R1 -> R2 -> R3
             |
             X
             |
            D4 -> D5
```

Record tether:

```text
T1
    subject = D4
    parents = [R3]
```

Now:

```text
R1 -> R2 -> R3 -> D4 -> D5
```

The tether operation is complete. `stable` still selects R3.

The CLI may then inspect the newly established graph and offer ordinary Bloodline actions such as:

```text
leave stable at R3
advance stable to D4
advance stable to D5
```

Choosing D5 records exactly one new selection observation:

```text
A4
    bloodline = stable
    target = D5
    observed_frontier = [A3]
```

No inclusion records are needed for D4 merely to express the decision that D5 becomes the selected continuation.

### Branching recovered component

```text
          D5
         /
R3 -> D4
         \
          D6
```

The question is directly a selection question:

```text
leave stable unchanged
advance stable to D5
advance stable to D6
```

GIWRI must not guess.

### Historical divergence

If the recovered component attaches beneath an older Bloodline revision while the current Scion has already advanced elsewhere:

```text
                 R4 -> R5  <- current stable Scion
                /
R1 -> R2 -> R3
                \
                 D4 -> D5  <- newly tethered branch
```

then the available operations are ordinary Bloodline semantics:

- leave `stable` unchanged at R5;
- make an explicit stale-frontier selection into D5, creating rival Scion authority where appropriate;
- create another Bloodline selecting D5.

No special "disconnected Bloodline" ontology is required.

### Failure/exit law

The convenience interaction must preserve the authority boundary:

```text
record tether
    -> inspect newly enabled Bloodline choices
    -> optionally record a separate BloodlineAdvance
```

If the post-tether interaction is declined, cancelled, exited, fails, or is omitted in non-interactive mode:

```text
TetherResolution remains recorded
Bloodline history remains unchanged
Scion remains unchanged
```

A failed follow-up Advance never rolls back a truthful tether.

---

## 12. Cross-Grimoire derivation

Strict intra-Grimoire RitualRevision ancestry requires cross-Grimoire fork provenance to live in a separate authority family.

V1 should stay narrow and represent the demonstrated case: forking a new Grimoire from an existing RitualRevision.

### Proposed shape

```text
GrimoireDerivation
    id: GrimoireDerivationId
    source_revision: RitualRevisionId
    destination_root: RitualRevisionId
    authority: AuthorityContext
```

A `GrimoireDerivation` is a fork in V1; no relation discriminator is proposed until another genuinely distinct cross-Grimoire relation is demonstrated.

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
      | explicit fork provenance
      v
Grimoire B
    R1' [Root]
```

and never:

```text
R1'.parents = [R12]
```

Importing external content without trustworthy source history is not automatically the same fact as forking from a known source revision. If future requirements demonstrate another cross-Grimoire provenance relation, V1 can be extended deliberately rather than pre-generalizing this record.

---

## 13. Primitive atomicity and porcelain composition

Each primitive authority observation should be individually atomic under the local durability contract:

```text
RitualRevision
BloodlineAdvance
TetherResolution
Bloodline
GrimoireDerivation
```

User-facing porcelain may compose several primitives without pretending they are one semantic record.

Examples:

```text
record RitualRevision
    -> optionally Advance Bloodline

record TetherResolution
    -> optionally Advance Bloodline

create Bloodline
    -> optionally record first Advance
```

If a composite operation fails after an earlier primitive finalizes, the earlier truthful record remains valid history. A revision with no later Advance, a tether with no post-tether Advance, or a newly created Bloodline with no selection is not corruption.

The UI should surface incomplete porcelain compositions where further action is useful, but absence of the later operation is itself a valid semantic state.

Grimoire creation is the deliberate exception to ordinary porcelain partial completion: the Grimoire creation record and its first `RitualRevision{Root}` must finalize atomically under the local durability contract. They remain separate semantic facts, but ordinary creation must never leave a finalized rootless Grimoire because of an interrupted command.

---

## 14. Whole-model example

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

Selection authority:

```text
Bloodline B "stable"

A1
    target = R1
    observed_frontier = []

A2
    target = R3
    observed_frontier = [A1]
```

Derived Scion: R3.

Later:

```text
TetherResolution T1
    subject = D4
    parents = [R3]
```

Derived effective revision DAG:

```text
R1 -> R2 -> R3 -> D4 -> D5
```

Bloodline B still resolves to R3. Tethering changed ancestry, not selection.

Only if the operator explicitly chooses:

```text
BloodlineAdvance A3
    bloodline = B
    target = D5
    observed_frontier = [A2]
```

does the derived Scion become D5.

The ancestry R3 -> D4 -> D5 is sufficient to explain how the selected continuation descends. There is no need to persist separate B-membership facts on D4 or D5.

A successful T1 with no A3 is complete and valid history.

---

## 15. Records deliberately not proposed

The following should remain derived or deferred unless later requirements demonstrate otherwise:

```text
ScionRecord
CurrentBloodlineHead
BloodlineInclusion
RitualRevision.bloodlines
Grimoire.root_revision
Grimoire.latest_revision
RitualRevision.tethered
UntetheredComponentId
TetherResolution.bloodline
TetherReconciliation
ProjectGrimoireBinding
Grimoire.project
GrimoireOwnership
BloodlineHistoricalCorridorRecord
```

Indexes, caches, materialized views, ordinary project configuration, or query accelerators may represent some of these physically, but they must not acquire independent history authority merely for convenience.

---

## 16. Settled review decisions

The inclusion-model exploration and subsequent architecture review exposed several useful decisions that now form the accepted V1 history-authority shape:

1. **RitualRevision ancestry variant:** retain `Root | Parents | Unresolved`, with no `known_parents` on `Unresolved`.
2. **Root authority:** root authority lives only on `RitualRevision.ancestry = Root`; `Grimoire` has no redundant `root_revision` field. Ordinary Grimoire creation atomically finalizes the Grimoire plus its initial Root revision.
3. **TetherResolution:** retain the minimal `subject + parents + authority` shape; tether parent assertions are additive ancestry edges and independently asserted parents compose by set union.
4. **Entity/creation identity co-identity:** `GrimoireId` and `BloodlineId` are the identities of their creation observations rather than introducing redundant `CreatedId` records.
5. **Authority context:** retain inline per-observation authority context.
6. **Primitive crash atomicity:** retain individually atomic primitive authority observations and truthful partial completion of multi-record porcelain, except for the stronger atomic Grimoire-plus-initial-Root creation boundary.
7. **Cross-Grimoire scope:** retain fork-only `GrimoireDerivation` for V1.
8. **Cross-project Grimoire identity:** Grimoires float across projects and are not project-owned entities.
9. **Project binding:** V1 uses ordinary `giwri.toml` configuration containing `GrimoireId` and optional/default `BloodlineId`; no separate binding authority family is introduced.
10. **Bloodline naming:** local direct creation rejects duplicate names, but decentralized convergence may produce same-name Bloodlines. Such names are ambiguous, IDs disambiguate, and UI should warn and may recommend renaming one. Rename machinery is deferred.
11. **BloodlineAdvance encoding:** `observed_frontier` is a canonical sorted, duplicate-free array representing a semantic set; first selection uses `[]`; no redundant `GrimoireId` or advance-kind discriminator is persisted.
12. **Physical storage sequencing:** V1 ships portable/local authority. A later optional shared-machine replica/cache may synchronize participating projects on one machine without changing authority semantics or portability.
13. **Direct-authoring invariants are local invariants:** normal authoring commands should reject operations they can already prove would violate ancestry, naming, or selection rules. This does not imply decentralized merge can prevent all conflicting authority from being represented later.
14. **Single immutable-content model:** canonical history-record bodies are ordinary logical-CAS values; `RecordRegistry` establishes authoritative `RecordId -> ContentDigest` admission rather than acting as a second canonical byte store.
15. **Durability ordering:** required CAS content becomes durably Preserved before newly authoritative records may name it; explicitly atomic record groups use one local RecordRegistry transaction.

The following parts of the inclusion-model pass are **not** retained as semantic commitments:

- per-revision `BloodlineInclusion` chains;
- persisted complete Bloodline membership sets;
- Bloodline contiguity as a maintained per-revision membership invariant;
- Scion inference from revision-graph leaves carrying membership;
- reconciliation by adding/removing historical revision membership;
- a mandatory single machine-global physical Grimoire store.

---

## 17. Architecture-freeze status

The logical history-authority record shape is closed for the architecture questions raised during PR #16 review. Additive tether ancestry, root representation, Bloodline naming convergence, BloodlineAdvance encoding, cross-Grimoire fork provenance, project binding, portable/local sequencing, the single-CAS/RecordRegistry boundary, and crash/power-loss durability behavior no longer require additional semantic record machinery.

What remains is implementation migration and conformance:

1. implement the accepted record family above the logical CAS and backend-neutral `RecordRegistry`;
2. migrate the transitional M1 `giwri-lore` representation without promoting its file layout or mutable head into durable architecture;
3. prove CAS Preserve and RecordRegistry durability with the failpoint/restart/reset strategy in `crash-and-power-loss-durability-contract.md`;
4. demonstrate the stronger atomic Grimoire-plus-initial-Root boundary and the intentionally valid partial states of ordinary porcelain composition;
5. preserve the later shared-machine seam without making it a V1 dependency.

These are readiness obligations for the concrete durable implementation, not unresolved architecture questions. Architecture should be reopened only if implementation evidence exposes a contradiction or an unrepresentable required workflow.