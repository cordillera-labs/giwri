# Crash and power-loss durability contract

**Status:** accepted architecture freeze as of 2026-08-27.  
**Scope:** local durability guarantees for CAS Preserve, RecordRegistry admission, execution authority ordering, atomic record groups, recovery, and conformance testing.  
**Non-goals:** choosing a permanent CAS backend, choosing a permanent RecordRegistry backend, distributed consensus across independent machines, defining hosted synchronization, or promising survival of storage hardware that violates its advertised durable-write contract.

This document closes the crash/power-loss durability question left open by the persistence and history-authority reviews. It should be read with:

- [`record-registry-semantics.md`](record-registry-semantics.md);
- [`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md);
- [`control-execution-semantics.md`](control-execution-semantics.md);
- [`persistence-schema-freeze-requirements.md`](persistence-schema-freeze-requirements.md);
- [`history-authority-record-shape-sketch.md`](history-authority-record-shape-sketch.md).

The central contract is:

> **Successful Preserve means the immutable content is durable. Successful RecordRegistry finalization means the admitted authority is durable and atomically visible. Preserve completes before Record may name content, and authority that must precede an external action finalizes before that action may occur.**

The contract freezes semantic guarantees and ordering. It does not freeze SQLite, filesystem layout, WAL mode, fsync call sequences, object packing, or another backend-specific implementation strategy.

---

## 1. Durability acknowledgement

A persistence operation has crossed its durability boundary only when it reports successful completion to its caller.

After successful acknowledgement, the required state must survive:

- GIWRI process crash;
- abrupt process termination;
- operating-system crash;
- machine reset or power loss;

subject to the operating system, filesystem, storage device, and any configured storage service correctly honoring the durable-write primitives and guarantees on which the backend relies.

A backend must not report success before its own required durability barrier has completed.

The converse is deliberately asymmetric:

> **Lack of a returned success does not prove that the operation did not finalize.**

A crash may occur after the durability barrier but before the caller receives the acknowledgement. Therefore recovery must inspect durable identities and retry idempotently rather than infer non-completion from an interrupted call.

For an operation identified by a stable record identity:

```text
attempt register A7 -> digest X
crash before caller receives result
restart

A7 absent
    -> operation did not become authoritative; retry may register it

A7 -> X
    -> operation finalized; retry converges idempotently

A7 -> Y
    -> integrity failure; never overwrite or guess
```

This rule applies independently of the physical backend.

---

## 2. CAS Preserve guarantee

GIWRI has one logical CAS for immutable content. The CAS durability contract is:

> **After Preserve successfully acknowledges a `ContentDigest`, the logical value named by that digest must remain retrievable and must verify against that digest after recovery from process crash, OS crash, reset, or power loss.**

A successful Preserve therefore implies:

- the logical immutable value is durably available under its `ContentDigest`;
- later reads either return bytes/state that verify to that digest or report an integrity/storage failure;
- the backend never silently substitutes different bytes under the same digest;
- an identical concurrent Preserve may converge;
- physical representation remains an implementation detail.

Interrupted insertion may leave physical or logical residue that is not referenced by authoritative history. Such residue does not imply that any historical observation was recorded.

A backend may use temporary files, journals, transactions, object manifests, replicas, packed storage, or other physical mechanisms. Those mechanisms are conforming only if the logical Preserve acknowledgement satisfies the contract above.

### Invalid CAS recovery state

The following is a durability failure:

```text
Preserve(X) returned success
power loss
CAS cannot retrieve a value verifying as X
```

GIWRI must surface such a condition as storage/integrity failure and must not reinterpret history to hide it.

### The content index is outside the acknowledgement barrier

The rebuildable content index ([`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md) §2.5) never joins the Preserve durability contract. The descriptor install is a best-effort follow-on after the acknowledgement barrier, so a crash between object install and index install leaves a value that is durable, retrievable, and verifiable under its canonical digest — merely not yet indexed by its bare-hex spelling. That state is valid crash residue, not a durability failure.

The repair-on-lookup law makes the residue self-healing:

> **A bare-hex lookup that misses or hits a stale entry consults the deterministic placement; an object found there repairs the index entry on the spot. A stale or empty index degrades to a slower path, never a wrong answer.**

Reopening recovery distinguishes the two ways the index can disagree with the object layout, because they mean different things:

- an index that is merely **behind** — every entry it holds agrees with the deterministic placement, and some placements are unindexed — is exactly the residue the crash window leaves, so recovery rebuilds it from the verified layout;
- an index that **contradicts** the layout, or holds metadata the build cannot decode, is not crash residue at all — no interruption of the install ordering can produce it — so recovery leaves it untouched as evidence for `verify` to report as an index defect, rather than silently rewriting a claim something other than a crash wrote.

The one index condition Preserve itself must surface is a same-hex collision between two distinct canonical digests: that is an integrity failure of the identity model, not of the lookup accelerator, and is never resolved by picking one.

The RecordRegistry establishes authoritative durable record identity over immutable CAS-resident record bodies.

Its irreducible durable relation remains:

```text
RecordId -> ContentDigest<canonical-record-body>
```

The RecordRegistry durability contract is:

> **After a RecordRegistry transaction successfully acknowledges finalization, every admission in that transaction must survive recovery and become visible atomically.**

For one transaction, recovery must expose either:

```text
none of the transaction's admissions
```

or:

```text
all of the transaction's admissions
```

Never a subset.

The registry must also preserve the identity law:

```text
A7 -> X
A7 -> X
    => idempotent convergence

A7 -> X
A7 -> Y
    => integrity failure
```

The registry is not the canonical home of immutable record bytes. A backend may physically cache record fields or maintain indexes, but canonical record bodies remain CAS values and authoritative record identity remains the registered `RecordId -> ContentDigest` admission.

### Read-after-finalization

After successful finalization, a subsequent registry read in the recovered local authority state must observe the finalized admission unless an explicit later semantic operation changes a separate mutable configuration/index concept. Immutable record admissions themselves do not disappear through ordinary mutation.

---

## 4. Preserve before Record

The ordering law is:

> **Every immutable CAS value directly referenced by a newly authoritative record must complete durable Preserve before the RecordRegistry transaction that makes that reference authoritative may finalize.**

This includes the canonical record body itself.

Conceptually:

```text
construct record body A7
        |
Preserve A7 body -> digest AD
        |
Preserve any newly referenced immutable values
        |
        | all required Preserve operations durably acknowledged
        v
BEGIN RecordRegistry transaction
    register A7 -> AD
FINALIZE
```

The RecordRegistry and CAS therefore do **not** require one distributed transaction.

A crash between Preserve and Record may leave:

```text
CAS object present
RecordRegistry admission absent
```

This is valid unreachable residue.

The inverse state is invalid:

```text
RecordRegistry admission present
required referenced CAS value was never durably preserved
```

A RecordRegistry backend must not acknowledge such a transaction.

Relationship closure among other registered records remains governed by the relevant domain semantics. This contract freezes content-durability ordering, not a universal rule that every referenced historical observation must already be locally registered before all forms of import or replication.

---

## 5. Authority before external action

Where GIWRI semantics require an authority observation to exist before an external action may occur, that observation must cross the RecordRegistry durability boundary first.

The load-bearing V1 case is Waking:

```text
construct Waking record
Preserve Waking record body
RecordRegistry finalize Waking
        |
        | durable finalization completed
        v
user code may be spawned
```

A Waking becomes authoritative immediately before user code may be spawned. There is no additional durable launch-authorization event.

Therefore this recovery state is valid:

```text
Waking exists
WakingResult absent
```

It means the attempt **may have executed**. A crash may have occurred after Waking finalization but before spawn, during spawn, or during execution. GIWRI must not infer that the process definitely did not run.

Retry behavior for this ambiguity follows the accepted `ambiguous_retry` semantics rather than attempting to close an inherently non-transactional boundary between GIWRI's durable authority state and arbitrary external execution.

The same ordering principle applies to other effect attempts where their semantic contract explicitly requires durable attempt authority before mutation of external state.

---

## 6. Terminal execution recording

When a Waking terminates, any immutable output, retained evidence, or other CAS value that the resulting authority records will reference must complete Preserve before those records may finalize.

When one terminal Waking determines the final semantic fate of its Activation, the following authority records finalize atomically in one RecordRegistry transaction:

```text
WakingResult
+
ActivationResolution or terminal Activation disposition
```

according to the accepted execution semantics.

Conceptually:

```text
process terminates
        |
harvest eligible immutable values
        |
Preserve outputs/evidence durably
        |
Preserve canonical terminal record bodies
        |
BEGIN RecordRegistry transaction
    register WakingResult
    register ActivationResolution / terminal disposition
FINALIZE
```

A retryable WakingResult may validly leave its Activation unresolved where the execution semantics permit another Waking.

### Waking-free terminal dispositions

A boundary Activation that does not resolve has no Waking. Its terminal disposition and the boundary-failure detail beside it must become authoritative atomically in one record group, and no Waking or WakingResult may be synthesized merely to fit the ordinary execution path.

**[Amended 2026-11-27]** Earlier revisions also listed a pre-Waking input conflict here. Validation now refuses overlapping input targets, so no Activation can fail on its inputs before a Waking, and the input-conflict record group no longer exists.

---

## 7. Grimoire creation atomicity

Ordinary Grimoire creation is a deliberate multi-record atomic boundary.

The immutable record bodies are preserved first:

```text
Preserve Grimoire G body          -> GD
Preserve Root RitualRevision R1   -> RD
```

Then one RecordRegistry transaction admits both:

```text
BEGIN
    register G  -> GD
    register R1 -> RD
FINALIZE
```

After recovery from interruption, ordinary local creation exposes either:

```text
neither G nor R1 authoritative
```

or:

```text
G authoritative
R1 authoritative as G's Root RitualRevision
```

An interrupted ordinary create operation must never leave a finalized rootless Grimoire solely because the process failed between two record admissions.

This does not alter the separate fail-closed rule for malformed/imported authority that later presents multiple affirmative roots for one Grimoire.

---

## 8. Primitive finalization and truthful porcelain partial completion

Atomicity must follow semantic truth boundaries, not the size of a user-facing command.

Except for explicitly defined atomic record groups, independently meaningful authority observations finalize independently.

Examples:

```text
record RitualRevision
FINALIZE

optionally later:
record BloodlineAdvance
FINALIZE
```

```text
record TetherResolution
FINALIZE

optionally later:
record BloodlineAdvance
FINALIZE
```

```text
create Bloodline
FINALIZE

optionally later:
record first BloodlineAdvance
FINALIZE
```

A crash between those finalizations leaves the earlier truthful observation authoritative and the later optional observation absent.

These are valid states, not transactions that must be rolled back:

- a RitualRevision with no subsequent BloodlineAdvance;
- a TetherResolution with no subsequent BloodlineAdvance;
- a Bloodline with no first selection;
- a successful tether whose Bloodline remains unchanged.

The default rule is therefore:

> **Do not enlarge an atomic transaction merely because several primitive operations are presented as one porcelain interaction.**

A multi-record transaction requires an explicit semantic atomicity reason.

---

## 9. Recovery-state classification

After crash or power-loss recovery, GIWRI must distinguish valid partial history from durability or integrity failure.

### Valid recovered states

```text
CAS record body exists
RecordRegistry admission absent
    -> unreachable immutable residue
```

```text
RitualRevision exists
optional BloodlineAdvance absent
    -> truthful porcelain partial completion
```

```text
TetherResolution exists
optional BloodlineAdvance absent
    -> truthful porcelain partial completion
```

```text
Bloodline exists
no first BloodlineAdvance
    -> valid unselected Bloodline
```

```text
Waking exists
WakingResult absent
    -> ambiguous physical execution
```

```text
CAS value durable under its canonical digest
content-index entry absent
    -> rebuildable lookup-metadata residue; repaired on lookup or rebuilt on reopen
```

```text
operation returned no acknowledgement
registered identity is present after restart
    -> finalization may have completed before interruption; treat as finalized
```

### Invalid recovered states

```text
RecordRegistry admits A7 -> X
CAS cannot provide required X
```

```text
same RecordId admitted to two different record-body digests
```

```text
only part of a semantically atomic RecordRegistry transaction is visible
```

```text
Preserve returned success
acknowledged CAS value disappeared or verifies incorrectly
```

```text
RecordRegistry finalization returned success
acknowledged admission disappeared after recovery
```

```text
user code could execute before its required Waking became durably authoritative
```

Invalid states are storage/integrity failures. GIWRI must fail closed rather than infer a convenient historical interpretation.

---

## 10. Verification and conformance

Durability is a backend conformance property, not a claim established by ordinary unit tests alone.

Every V1 CAS and RecordRegistry implementation must be exercised with failpoints around its semantic durability boundaries.

At minimum, CAS tests should interrupt around:

```text
before physical write
mid physical write
before logical installation
immediately after logical installation
before durability barrier
immediately after durability barrier
before acknowledgement
```

RecordRegistry tests should interrupt around:

```text
before transaction
mid transaction
before finalization durability barrier
immediately after finalization durability barrier
before acknowledgement
```

Cross-layer tests should interrupt around:

```text
after CAS Preserve / before RecordRegistry transaction
after registry finalization / before external action
while preserving terminal outputs/evidence
before terminal record transaction
mid atomic terminal record transaction
after terminal finalization / before acknowledgement
between separately finalized porcelain primitives
```

Recovery must reopen the actual persisted state and run the ordinary integrity verifier over the same trusted primitives used by normal reads.

For every injected interruption, recovered state must be either:

1. one of the explicitly valid partial states defined by the semantic model; or
2. a correctly surfaced storage/integrity failure.

It must never silently become a different successful history.

### Process-crash and power-loss testing are distinct

Abrupt process termination tests are required but are not, by themselves, evidence that dirty operating-system or device caches are durably ordered across power loss.

A backend claiming the power-loss contract must also have a conformance strategy that exercises or otherwise validates its durable-write boundary under machine/VM reset, filesystem crash simulation, backend-specific crash harnesses, or another mechanism capable of testing the durability properties it relies on.

The exact harness may vary by platform and backend. The semantic expectations do not.

---

## 11. Backend-neutrality

This contract applies to the semantic roles, not one physical implementation.

A conforming V1 deployment may use any CAS and RecordRegistry implementations that satisfy the contract. For example, a RecordRegistry might be implemented with an embedded transactional database while the CAS uses loose or packed objects; later implementations may replace either side independently.

Domain code must not depend on:

- SQL table layout;
- SQLite-specific transaction syntax or WAL behavior;
- filesystem rename as the universal atomicity mechanism;
- one particular object layout;
- one machine-global database;
- one shared-machine service topology.

The replaceable seams remain:

```text
             domain semantics
                    |
                    v
             RecordRegistry
       transactional ID -> digest authority
                    |
                    v
               logical CAS
          all immutable content
                    |
                    v
          PhysicalObjectStore
```

A later shared-machine mode must satisfy the same acknowledgement and atomicity semantics at its local service boundary. Shared-machine deployment is a storage/replication topology, not a weaker authority model.

---

## 12. Storage-stack failure boundary

GIWRI can require a backend to correctly issue and order the durable-write primitives offered by its platform. It cannot make truthful guarantees about hardware or services that violate those primitives' advertised semantics.

The V1 promise is therefore conditional:

> **If the configured storage stack honors the durability guarantees on which the selected CAS and RecordRegistry backends rely, GIWRI's successful Preserve and Record acknowledgements survive process crash, OS crash, reset, and power loss according to this contract.**

Underlying media corruption, controller failure, filesystem corruption outside the guarantees of the backend, or a storage service falsely acknowledging durable writes are infrastructure failures.

GIWRI must detect integrity mismatches where its identities permit verification and fail closed. It must not repair such failures by rewriting historical identity, selecting a different record by recency, or pretending a missing authoritative object never existed.

---

## 13. Freeze summary

The durable ordering model is:

```text
immutable value / record body
        |
        v
CAS Preserve
        |
        | durable acknowledgement
        v
RecordRegistry transaction
        |
        | durable atomic finalization
        v
authoritative history
        |
        +-- where semantics require authority before action --> external action
```

The frozen laws are:

1. **Successful Preserve is durable.**
2. **Successful RecordRegistry finalization is durable and transactionally atomic.**
3. **Preserve precedes Record for every immutable value an authoritative record directly names.**
4. **Required authority finalizes before external action may occur.**
5. **A Waking without WakingResult remains potentially executed.**
6. **Only semantically defined record groups are atomic; truthful porcelain partial completion is preserved.**
7. **No acknowledgement is evidence of non-completion; recovery is identity-based and idempotent.**
8. **CAS residue without registry authority is valid; registry authority without required durable CAS content is invalid.**
9. **Backend choice is replaceable and must prove conformance to these semantics.**

With this contract, crash/power-loss durability no longer requires additional history-record ontology or backend-specific schema commitments before V1 implementation.