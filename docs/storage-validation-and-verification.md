# Storage validation and verification

**Status:** normative architecture companion for durable storage integrity  
**Scope:** shared validation primitives, keyed records, content-addressed values, exhaustive verification, replication/import, repair/forensics boundaries  
**Non-goals:** freezing every future storage record family or defining a repair command

GIWRI should not implement storage integrity twice.

> **Verification is exhaustive traversal through the same trusted storage primitives used by ordinary reads, imports, replication, and other engine operations. It is not a second implementation of storage semantics.**

The same rule applies below the definition-revision store. Fundamental storage operations should have one canonical implementation per invariant, and higher-level subsystems should compose those implementations rather than re-derive hashing, identity, decoding, key matching, or reference rules independently.

## One trusted path per primitive

For each durable primitive, GIWRI should define one ordinary read/validation path that establishes every invariant required before the value may be trusted by the engine.

Examples include:

```text
content-addressed bytes
    locate by content identity
    -> read bytes
    -> verify identity/digest
    -> return trusted bytes

keyed durable record
    locate by storage key
    -> read bytes
    -> decode closed record shape
    -> verify embedded identity matches storage key
    -> run record-local semantic validation
    -> return trusted record

structured canonical value
    decode/construct value
    -> canonicalize through the one canonical encoder
    -> compute identity through the one identity function
    -> compare with recorded identity where applicable
```

There should not be a normal engine path that returns a nominally trusted record while skipping an invariant that `verify` later knows how to check.

Low-level raw byte access may still exist internally for storage implementation, migration, repair, or forensic tooling, but it should be narrow, visibly unsafe/unverified in API meaning, and not the path ordinary engine semantics consume.

## Verify orchestrates; primitives validate

`verify` differs from ordinary operations primarily in **coverage and error collection**.

An ordinary lookup may request one object and return the first typed failure. `verify` enumerates every object family it claims to cover, invokes the same trusted readers/validators, follows authoritative references through the same resolvers, collects independent per-object failures where possible, and continues the walk.

Conceptually:

```text
ordinary read
    trusted_read(key)?

verify
    for key in complete_enumeration(namespace)?
        collect(trusted_read(key))
```

`verify` must not copy the body of `trusted_read`, recalculate the same digest through separate code, or maintain a parallel record validator merely because it wants to report multiple failures.

This yields a stronger invariant than "the verifier agrees with the writer":

> **The engine and the verifier trust durable state for the same reasons because they execute the same validation functions.**

## Import, absorption, and replication use the same validation path

Copied durable state is not a special trust class.

A record absorbed from another replica, imported from a bundle, recovered from archival storage, or encountered during ordinary local use should pass through the same record-local validation primitives before becoming trusted.

Where an incoming operation needs additional checks, such as reference closure before insertion or conflict detection against an existing immutable identity, those checks compose around the shared validator rather than replacing it.

For a definition revision, for example, one shared validation function should establish that:

```text
referenced definition bytes match definition_text
    -> authored document identity can be constructed
    -> normalized definition identity recomputes
    -> optional normalized fault-overlay identity recomputes
    -> optional normalized run-metadata identity recomputes
    -> authored schema version matches
```

`absorb_revision`, ordinary trusted reads that need those claims, and exhaustive `verify` should call that function directly rather than implement equivalent logic separately.

## Key identity is a storage primitive

If a durable record is stored under an identity-bearing key, key-to-record agreement is part of reading that record, not an audit-only concern.

For example:

```text
lore/revisions/R1.json
    containing revision = R2
```

must fail the normal trusted read of `R1`. Likewise a Ritual registration, future Bloodline record, Chronicle record, selection event, or other keyed authority object must prove that its embedded identity agrees with the key under which it was found before the object is returned as trusted.

This check should therefore live in the keyed-record reader/decoder path and be reused automatically by `verify`.

## Content identity is a storage primitive

The same rule applies to content-addressed values.

Reading bytes through content identity must verify that the bytes are in fact the bytes that identity names. Normal reads, materialization, hydration, verification, replication ingestion, and later reclamation/placement inspection should reuse the same digest/identity implementation.

No subsystem should carry its own copy of BLAKE3 domain-separation logic, canonical encoding rules, Merkle identity construction, or digest comparison when a shared identity primitive can express the operation.

## Reference closure composes shared readers

Record-local validation and reference closure are distinct but composable.

A revision record can prove its own shape, key identity, and derivable content claims without deciding which other records exist. A closure walk can then resolve its parents through the ordinary trusted revision reader.

Likewise future Bloodline/Scion and Chronicle/Quill histories should validate their own records locally, while structural verification resolves referenced revisions/events through the same trusted record-family readers.

This prevents a generic verifier from acquiring special knowledge that ordinary consumers bypass.

## Divergence is not corruption

Structural verification must distinguish malformed or false authority from legitimate concurrent history.

Multiple revision children, multiple parents, concurrent Bloodline advances, concurrent Chronicle advances, or other unresolved history frontiers may be valid authoritative state. `verify` should establish that the records and references forming those histories are sound; status/reconciliation logic determines whether a named history is currently resolved or divergent.

No shared storage primitive should infer a current Scion, Quill, or other maintained-history reference from timestamp, UUID ordering, filesystem ordering, or graph-leaf status.

## Complete enumeration is itself an invariant

An exhaustive verifier may only claim to have checked a namespace if enumeration was complete.

A malformed object returned by a complete directory walk is a reportable problem within the store. A directory-iterator failure that prevents the verifier from knowing which objects exist means the exhaustive walk itself failed and must not be silently skipped.

Therefore generic enumeration primitives must propagate entry-level enumeration failures rather than discard them.

## Local CAS reclamation is exhaustive and typed

`giwri reclaim objects plan|apply` is a local-only administrative operation.
It begins with every admitted record, keeps each record body itself, decodes
each body with its owning family validator, and follows only typed references
to stored CAS values. Tree references continue through the canonical
`ContentStore::load_tree` path. An effective configuration's typed references
(`EffectiveConfigurationSnapshot::content_references`) are its argument values
and, for a composed run, its pinned fill texts; its flattened-definition
identity is an identity, not an object. A rebuildable content-index entry is never a
root or evidence of reachability.

The local object namespace and the record registry must both enumerate
completely, every object must verify against its content identity, and every
admitted body and referenced object must decode and load before a plan names
candidates. A malformed body, missing/corrupt object, malformed physical
identity, incomplete enumeration, or record family without a complete typed
visitor refuses the whole plan. This is intentionally conservative: adding a
record family requires adding its typed visitor before the family can coexist
with successful reclamation.

Planning is read-only and does not create an absent engine store. Applying
recomputes the walk while holding the project's exclusive durable registry
handle; it never trusts an earlier printed plan. The handle excludes
cooperating GIWRI operations that use that registry, not out-of-band filesystem
mutation. Before deleting a candidate, apply discards its rebuildable index
entry. An I/O failure during the removal loop can leave an accurately reported
removed prefix; no record admission or record body is ever deleted.

The report's byte total is the sum of candidate object payload lengths. It is
not filesystem allocation, physical I/O, or a promise about disk blocks freed.
This reachability primitive does not implement retention classes, Release,
Interment, or a policy for which historical records should remain roots.

## Canonical encoding has one owner

Canonical durable encodings should also have one implementation owner.

Writers use the canonical encoder. Readers use the canonical decoder and, where canonical byte identity itself is a durable requirement, may compare accepted bytes against the same encoder's canonical output. Tests for canonicality target that shared implementation rather than separate writer/verifier implementations.

The same principle applies to document normalization and identity construction: if two subsystems need the same identity, they call the same identity function.

## Error identity is shared too

When the same primitive invariant fails, ordinary use and `verify` should report the same typed error kind and location semantics.

`verify` may wrap or collect those errors into an audit report, but it should not invent a parallel vocabulary such as "audit digest mismatch" for the same failure an ordinary read calls `content_digest_mismatch`.

This lets machine consumers rely on one stable integrity taxonomy regardless of whether a fault was discovered during normal operation, replication ingestion, or exhaustive verification.

## Index divergence is a metadata defect, never a content claim

The rebuildable content index (`storage-and-execution-view-semantics.md` §2.5) is audited as lookup metadata. `verify` compares the index against the deterministic placements of the enumerable object layout and reports every disagreement — an entry the index is missing, a descriptor that disagrees with immutable storage, a stale entry naming no placement — as its own typed kind, `LoreErrorKind::ContentIndexDefect` with machine code `content_index_defect`, located at the index's own table (`store/registry.giwri:giwri.content-by-id`). An index defect asserts nothing about content: a diverging entry means the lookup accelerator disagrees with the store, and the value's own verification remains the ordinary CAS walk above.

The converse holds too. A content failure discovered while walking for the index check — bytes that do not verify, an enumeration entry that is not a deterministic placement, storage that cannot answer — surfaces under the existing content taxonomy, because that failure belongs to the immutable store, not to its lookup accelerator. The index check reuses the same enumeration and the same verified `ContentStore::load` path as every other walk; it forks no truth.

## Design consequence for the definition-revision store

The `giwri-lore` store, since its migration onto the CAS + RecordRegistry substrate, meets this target as follows. (An earlier revision of this section described the retired M1 file-based layout — `verify_recorded_identity`, `revision_if_present`, `registration_of_entry`, `LoreStore::audit`, and its snapshot-namespace walk; those primitives are gone, and their invariants live in the mechanisms below.)

1. One validator, whichever door: everything that establishes whether a history record may be believed goes through `HistoryClosure::absorb` — ordinary reads via `load_history`, authoring via `record_observation`, exhaustive verification via `verify_history`. There is no second decoder and no second identity rule, so a forged record fails closed identically however it arrives.
2. Record-identity agreement is the registry's convergence law: one durable record identity resolves to one canonical body digest, and re-admitting an identity against a different body is an integrity failure, never a re-pointing.
3. Content digest verification is part of the ordinary CAS read: every caller — ordinary use, semantic validation, and exhaustive verification — obtains preserved bytes through the one verified `ContentStore::load` path.
4. Enumeration completeness is the substrate walk's own invariant: `giwri_store::verify` propagates enumeration failures rather than discarding them, and `verify_history` composes that walk unchanged instead of re-implementing it.
5. `LoreStore::verify` is an exhaustive orchestrator over shared primitives: the substrate walk proves every admission's body is present and verifies, the one history decoder and `HistoryClosure::assemble` prove the records form a sound history — same-Grimoire ancestry, root singularity, acyclicity (`AncestryCycle`, with unresolvable mutual parentage failing closed) — and `check_derived_identity` recomputes each revision's derivable claims (normalized definition, fault overlay, run metadata, and normalization schema) from the preserved definition bytes, the same check callers apply to an individual revision.
6. Typed failures are shared: ordinary commands and `verify` surface the same `LoreErrorKind`/`HistoryError` variants and stable machine codes.

The broader storage law is:

> **One primitive, one invariant implementation, many callers. Verification expands coverage; it does not fork truth.**
