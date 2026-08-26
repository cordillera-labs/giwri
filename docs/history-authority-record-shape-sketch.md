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
- Bloodline selection authority to remain separate from RitualRevision ancestry;
- Scion state to be derived from immutable Bloodline advancement history rather than stored as a mutable head;
- tether resolution to be additive and to change ancestry authority only;
- tethering never to advance a Bloodline or move a Scion implicitly;
- principal, invocation cause, executor, authorship/source provenance, timing, and optional explanatory messages to remain distinct dimensions.

The proposed record family is therefore deliberately narrow:

```text
Grimoire
RitualRevision
TetherResolution
Bloodline
BloodlineAdvance
GrimoireDerivation   // narrow first-class cross-Grimoire case
```

The schema should **not** introduce durable records merely to cache graph queries such as current Scion, tethered status, or untethered-component membership.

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
```

The Grimoire is the enduring identity envelope. Root ancestry is established by the RitualRevision history model, and Bloodlines are independent maintained-selection authorities.

A Grimoire may therefore be representable before its first RitualRevision is recorded. Once populated as an ordinary workflow-history entity, verification should be able to establish exactly one affirmative Grimoire root from the authoritative revision ancestry.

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
            known_parents: [RitualRevisionId, ...]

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

Unresolved [...]
    the revision belongs to the Grimoire, but its attachment into
    the Grimoire's root-connected ancestry is unresolved
```

This directly prevents the forbidden collapse between:

```text
parents = [] because this is an affirmative root
```

and:

```text
parents unresolved because the component attachment is unknown
```

### Review question: `known_parents` inside `Unresolved`

`known_parents` is the least-settled field in this sketch and should receive focused review.

It exists to represent disconnected components whose internal ancestry is trustworthy even though their external attachment boundary is unresolved. For example:

```text
D43
    ancestry = Unresolved []

D44
    ancestry = Parents [D43]

D45
    ancestry = Parents [D44]
```

already represents the common case without placing known internal parents on `Unresolved` itself.

The question is whether a boundary observation can ever truthfully know some authored parents while still having an unresolved additional attachment. If V1 does not need such partial parent-set knowledge, `Unresolved` should probably carry no `known_parents` field at all. A stricter representation would be easier to validate and would avoid an open-world parent-set interpretation.

This choice is intentionally not resolved by this draft.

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

Tethering changes ancestry authority only. Any Bloodline disposition after a successful tether is a separate optional operation. Cancellation, failure, exit, or non-interactive omission of that later operation leaves every Bloodline and Scion unchanged while preserving the tether.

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

`name` is included because the accepted concept is specifically a named maintained continuation. Exact naming, uniqueness, renaming, aliasing, and collision semantics remain open.

### Deliberately absent

The Bloodline record should not contain:

```text
scion
head
current_revision
```

A newly created Bloodline may exist before any selection is recorded.

A convenience operation such as "create Bloodline from R42" may compose:

```text
record Bloodline B
record BloodlineAdvance A1 selecting R42
```

but the two authority records remain distinct.

---

## 8. BloodlineAdvance

### Proposed shape

```text
BloodlineAdvance
    id: BloodlineAdvanceId
    bloodline: BloodlineId
    target: RitualRevisionId
    observed_frontier: [BloodlineAdvanceId, ...]
    authority: AuthorityContext
```

This directly represents the accepted law that Advance is an immutable selection event against an exact observed Bloodline frontier.

### Examples

First selection:

```text
A1
    bloodline = B
    target = R1
    observed_frontier = []
```

Ordinary advancement:

```text
A2
    bloodline = B
    target = R2
    observed_frontier = [A1]
```

Concurrent advancement:

```text
A3
    bloodline = B
    target = R3
    observed_frontier = [A2]

A4
    bloodline = B
    target = R4
    observed_frontier = [A2]
```

After convergence, `A3` and `A4` are rival maximal advancement claims and the Bloodline has rival Scion claimants.

Reconciliation:

```text
A5
    bloodline = B
    target = R5
    observed_frontier = [A3, A4]
```

### No explicit `kind` unless needed

This draft does **not** propose:

```text
kind: ordinary | reconciliation
```

because the observed-frontier structure already distinguishes a first selection, ordinary continuation, divergent selection, and reconciliation. If implementation or validation discovers a reason an explicit operation kind carries independent semantics, that should be justified before adding it.

### Validation invariants

At minimum:

- `target` belongs to the same Grimoire as the Bloodline;
- `target` is tethered under the authoritative ancestry graph when the Advance is accepted;
- `observed_frontier` names exact advancement observations from the same Bloodline;
- ordinary advancement obeys the accepted ancestry-monotonic rule;
- divergent succession is not silently collapsed;
- reconciliation observes the complete rival frontier it resolves.

No ancestry proof or tether-resolution reference is proposed inside `BloodlineAdvance`. Ancestry is its own authoritative graph domain. Advance records the Bloodline selection frontier because that is the concurrent authority state against which selection is exercised.

---

## 9. Derived Scion state

Scion is a query over immutable Bloodline advancement history, not a persisted object.

Conceptually:

```text
scion(B)
    = target of the unique maximal BloodlineAdvance for B
```

If the maximal frontier contains several rival advances:

```text
scion_claimants(B) = {target(A3), target(A4), ...}
```

and the Bloodline is divergent until explicit reconciliation.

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
    relation: fork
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

### Generalization remains open

If a second concrete V1 use case requires the same authority family, this could become something like:

```text
GrimoireDerivation
    id
    source: DerivationSource
    destination_root: RitualRevisionId
    relation: fork | extraction | import | registered-kind
    authority
```

This draft does not recommend generalizing until the actual operations and their invariants are understood.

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

Selection authority remains independent:

```text
Bloodline B "stable"

A1 -> target R1
A2 -> target R3
```

After the tether, the Bloodline still resolves to R3. The tether may cause the CLI to offer D4/D5 as newly eligible Bloodline choices, but no selection authority is recorded automatically.

Only an explicit later operation such as:

```text
BloodlineAdvance A3
    bloodline = B
    target = D5
    observed_frontier = [A2]
```

moves the derived Scion to D5.

A successful `T1` with no `A3` is complete and valid history.

---

## 12. Records deliberately not proposed

The following should remain derived unless later requirements demonstrate otherwise:

```text
ScionRecord
CurrentBloodlineHead
Grimoire.latest_revision
RitualRevision.tethered
RitualRevision.bloodline
UntetheredComponentId
TetherResolution.bloodline
```

Indexes, caches, materialized views, or query accelerators may represent some of these physically, but they must be rebuildable from authoritative records and must not acquire independent semantic authority.

---

## 13. Primary review questions

This draft is intended to make the remaining schema review concrete. The highest-value questions are:

1. **RitualRevision ancestry variant:** Is `Root | Parents | Unresolved` the right durable distinction? Does `Unresolved` need any `known_parents`, or should V1 require the unresolved boundary revision itself to carry no authoritative parent set until tethered?
2. **TetherResolution completeness:** Is `subject + parents + authority` sufficient, or does a valid tether need another machine-readable field beyond ordinary provenance/message evidence?
3. **Identity/co-identity of creation facts:** Should `GrimoireId` and `BloodlineId` be the identities of their creation observations, or should entity identity and creation-observation identity be distinct records?
4. **Bloodline naming:** Does a Bloodline's human-readable name belong intrinsically on its creation record, and what uniqueness/renaming semantics are required?
5. **BloodlineAdvance discriminator:** Is the frontier structure alone sufficient to distinguish ordinary advancement from reconciliation, or is an explicit operation kind needed for policy/validation?
6. **Cross-Grimoire derivation scope:** Should V1 freeze only the required `fork` relation, or is there already enough concrete evidence to justify a generalized derivation relation family?
7. **AuthorityContext decomposition:** Which history record families carry principal/invocation/executor/timestamp/message directly, and which dimensions should instead be normalized into referenced provenance records without losing independent reconstructability?
8. **Crash-atomicity consequences:** Once the record shapes are accepted, which convenience operations require one local authority transaction and which intentionally permit partial completion such as `RitualRevision` without Advance or TetherResolution without post-tether Advance?

The answers to these questions should be reconciled against the existing persistence requirements before any of these shapes become durable-schema commitments.
