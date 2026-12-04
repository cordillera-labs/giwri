# Payload release and Cremation semantics

**Status:** normative architecture companion for payload-preservation release  
**Scope:** claim-level Release, object-scoped global release intent, GIWRI-facing Cremation, causal convergence, interaction with named project-state lineages, Reclaim, physical rediscovery, and schema boundaries  
**Non-goals:** freezing exact CLI syntax, defining legal/compliance retention policy, requiring remote stores in V1, or making physical deletion synchronous across replicas

This document refines the retention model in [`retention-residency-and-archive-semantics.md`](retention-residency-and-archive-semantics.md).

The existing architecture already distinguishes:

- **Embalm** — the payload remains required, but this store may stop keeping a copy after qualifying remote preservation is proven;
- **Interment** — a maintained named project-state lineage is retired, without deleting immutable history or payload;
- **Reclaim** — a physical copy is removed when preservation policy permits it.

One user intent still needs its own authoritative operation:

> **The project no longer requires these payload bytes to survive anywhere.**

That intent is not Embalm, Interment, or Reclaim.

The generic technical primitive is **Release**. The GIWRI-facing strong object-level operation is **Cremation**.

The central laws are:

> **Release changes preservation obligation. Reclaim changes physical storage. Neither implies the other.**

> **Cremation means that GIWRI no longer promises that the targeted payload will survive, subject to preservation obligations visible at the Cremation frontier and any independent obligations that survive convergence.**

> **Cremation may make payload globally reclaimable. It does not synchronously delete every physical copy.**

> **A stale Cremation cannot erase a preservation obligation it never observed.**

> **Rediscovering exact bytes after Cremation does not erase the Cremation event or retroactively restore the old preservation promise.**

---

## 1. Release remains the generic retention primitive

A `RetentionClaim` establishes one identified preservation obligation.

Conceptually:

```text
RetentionClaim C17
    target = X
    requirement = keep payload recoverable

ReleaseRetention C17
```

`ReleaseRetention C17` releases only claim `C17`.

If another independent claim `C29` remains active, the payload remains required.

This claim-level primitive is useful for precise policy administration and remains the generic technical vocabulary.

---

## 2. Object-scoped release needs causal semantics

Users also need to express a stronger object-level intent:

> I am done preserving payload `X`; release all preservation obligations for `X` that I am currently authorized to retire and that are visible in the project history I am acting from.

Conceptually:

```text
ReleasePayload X
    observed_retention_frontier = F42
```

The exact persisted record name remains open. The semantics are not.

`ReleasePayload X` is shorthand for releasing the releasable preservation obligations for `X` visible at the actor's causal retention frontier.

It must not be implemented as:

```text
X.retained = false
```

because a mutable boolean cannot converge safely across disconnected replicas.

---

## 3. GIWRI-facing porcelain: Cremation

GIWRI reserves **Cremation** / `Cremate` as the user-facing metaphor for object-scoped payload release.

Conceptually:

```text
giwri cremate <logical-object>
```

means:

> **Relinquish the project's preservation promise for the targeted payload, insofar as all preservation obligations visible and releasable at this causal frontier can be released.**

Cremation is intentionally more final than Interment or Embalm:

```text
Inter <lineage>
    retire a maintained evolutionary line
    historical states remain
    the lineage may later be Resurrected

Embalm <payload>
    payload remains required
    local residency may be relinquished after safe archival
    payload may later be Exhumed

Cremate <payload>
    preservation obligations are released at a causal frontier
    no continuing promise of future Exhume remains if no other obligation survives

Reclaim <physical copy>
    actually remove bytes when current policy permits
```

Cremation does **not** itself remove bytes.

---

## 4. Cremation is a causal historical event, not a global overwrite

Suppose replicas A and B both know:

```text
RetentionClaim C1 -> X
RetentionClaim C2 -> X
```

Replica A then Cremates `X` while disconnected:

```text
Cremation K17
    target = X
    observed claims = {C1, C2}
```

Meanwhile replica B independently creates:

```text
RetentionClaim C3 -> X
```

After synchronization, the converged interpretation is:

```text
C1 = released by K17
C2 = released by K17
C3 = active
```

Therefore:

```text
payload_required(X) = true
```

and GIWRI must not reclaim the final qualifying payload copies.

The hard law is:

> **Cremation can release only preservation obligations within its authority and causal knowledge. It cannot erase concurrent or later obligations merely because they target the same content.**

This is the retention analogue of other GIWRI causal-history rules: wall-clock order and merge direction do not grant retroactive knowledge.

---

## 5. Global reclaimability is derived, not stored as one boolean

Whether payload `X` is globally reclaimable is derived from all active authoritative preservation roots.

Conceptually:

```text
required_payload(X) =
    active explicit RetentionClaims
  union active named-lineage-derived preservation roots
  union other authoritative preservation roots defined by policy
```

Then:

```text
globally_reclaimable(X)
    iff required_payload(X) is empty
```

A Cremation may cause this set to become empty. It does not force it to become empty when another independent root survives.

The implementation must be able to explain why a Cremation did not make an object reclaimable:

```text
Cremation recorded for X.
Released:
    C17
    C18

Payload remains required by:
    named lineage analysis/main @ R91
    RetentionClaim C44
```

A user may then separately decide whether those remaining roots should be retired/released.

---

## 6. Named project-state lineage retention interacts with Cremation

Named project-state lineages are defined in [`project-state-lineage-and-selection.md`](project-state-lineage-and-selection.md).

An active named lineage may create an implicit preservation root for state required to continue, reproduce, or interpret its accepted anchor according to project policy.

For example:

```text
analysis/main @ R17
    implicit lineage preservation -> payload X

RetentionClaim C9
    target = raw dataset Y
```

A request to Cremate `X` cannot silently violate the active lineage root.

Depending on interface/policy, GIWRI should either:

- record releases that are independently releasable while reporting the surviving lineage root; or
- refuse a strong all-or-nothing Cremation request until the lineage root is explicitly Interred/advanced/reconfigured.

The exact porcelain choice remains open.

The architecture law is:

> **Cremation releases preservation intent; it does not smuggle Interment of a named lineage into a storage command.**

Likewise Interment may remove a lineage-derived preservation reason, but does not automatically release unrelated explicit retention claims.

---

## 7. Cremation and Reclaim are deliberately separate

### 7.1 Record Reclaim and cache Reclaim are different operations wearing one word

Everything this document says about Reclaim is about a **payload copy**: a stored representation of content some preservation root may still require. That is what §7.2 of [`retention-residency-and-archive-semantics.md`](retention-residency-and-archive-semantics.md) defines, what conformance case 6 below gates on active preservation roots, and what law 14 protects the history of.

GIWRI also holds physical state of a second kind: **engine-private provider cache residency** — a garbage-collection root into a package store GIWRI does not own, and a root filesystem materialized from verified layers. That is not a payload copy. No preservation root governs it, no `RetentionClaim` can name it, and no durable record depends on its presence: a result records the authored reference and the provider-native identity, both of which survive the content's release untouched.

**[Added 2026-12-04]** A **provider input** — the preserved bytes of a rendered Nix package-set expression, named by a `RuntimeResolutionResult` as its `provider_input` — is neither of the two. It is not payload: no Waking produced it and no slot or Capture names it. It is not cache: it is the CAS object that makes the result reproducible, held by the result's reference rather than by a residency policy, and Cache Reclaim never touches it. Only its file copy under `.giwri/runtime/nix-inputs/` is cache residency.

The two are therefore gated on different things, by owner decision (2026-09-03):

| | **Record Reclaim** | **Cache Reclaim** |
|---|---|---|
| What goes | a stored payload copy | provider cache residency |
| Gated on | all active preservation roots permitting it | structural safety plus an operator-stated idle threshold |
| Reconstruction | none promised; a later rediscovery is a rediscovery | reference-level: the authored reference re-realizes |
| Records touched | none | none |
| Invoked by | retention administration | `giwri reclaim runtime-cache apply` |

Both obey this document's central separation law without qualification:

> **Release changes preservation obligation. Reclaim changes physical storage. Neither implies the other.**

Cache Reclaim performs no Release. It relinquishes no preservation promise, changes no obligation, and writes nothing. And it obeys law 10 trivially rather than carefully: it removes no record, so the historical graph it leaves behind is byte-for-byte the one it found.

What cache Reclaim adds, which record Reclaim does not have, is its own safety rule — because the content it releases may be under a *running process* rather than merely under a promise:

> **Cache Reclaim is never silent, never automatic, and never able to unpin content a live Waking depends on.**



After a successful converged Cremation leaves no active preservation roots, physical copies become **eligible for Reclaim**.

Different stores may reclaim them at different times:

```text
project authority:
    X globally reclaimable

Laptop:
    X payload reclaimed

NAS:
    X payload still resident, reclaimable

Archive store:
    X payload still resident, reclaimable
```

This is a valid state.

> **“Unneeded everywhere” means globally eligible for deletion, not synchronously deleted everywhere.**

Physical deletion remains a store/admin operation with its own attempts, outcomes, and failure handling.

A storage provider outside GIWRI control may also retain bytes according to its own snapshots, backups, legal holds, or deletion latency. Cremation records GIWRI's preservation intent; it is not a physical erasure guarantee about external reality.

---

## 8. Cremation is final as a preservation decision, not as a claim about matter

The Cremation event is permanent historical evidence that GIWRI deliberately relinquished preservation of `X` at a particular causal frontier.

It does not assert that every bit physically ceased to exist at that moment.

Possible later realities include:

```text
- a NAS copy was never reclaimed;
- a disconnected replica returns with X still resident;
- an external backup restores X;
- the exact bytes are independently imported again;
- content reconstruction happens to reproduce the same ContentDigest.
```

In all cases, the old Cremation event remains true.

If exact payload `X` becomes available again, a new `RetentionClaim` may establish a **new preservation obligation** for the same immutable content identity.

Conceptually:

```text
Cremation K17 -> X

... later ...

X physically rediscovered
RetentionClaim C44 -> X
```

The current state may therefore be:

```text
historical Cremation K17: true
current payload available: true
current RetentionClaim C44: active
```

These facts do not contradict one another.

---

## 9. Rediscovery does not imply Resurrection

Project-state Interment/Resurrection and payload Cremation are different state machines.

Physical rediscovery of exact bytes after Cremation:

- does not Resurrect an Interred named project-state lineage;
- does not undo the Cremation event;
- does not automatically create a new retention claim;
- does not automatically make the object part of a current named lineage;
- does preserve/recover the same immutable content identity when exact digest/canonical identity matches.

GIWRI can authoritatively record:

```text
same ContentDigest
prior Cremation event
physical rediscovery/import event
new retention decision, if any
```

GIWRI does **not** need to answer a metaphysical or domain-specific question such as whether a reconstructed higher-level entity should be treated as the same semantic entity, a successor, or a new entity that happens to contain identical bytes.

That identity doctrine belongs to the higher-level domain using GIWRI.

---

## 10. Historical metadata survives Cremation and Reclaim

Cremation relinquishes preservation of payload bytes. It does not authorize erasure of irreducible authoritative history.

At minimum GIWRI must retain enough metadata to preserve facts such as:

```text
payload/content identity X existed
its provenance/ancestry relationships
which recorded observations/results referenced it
Cremation K17 occurred
K17's causal retention frontier
which claims K17 released or attempted to release
actor/origin/authority evidence required by policy
later rediscovery or renewed RetentionClaims
```

Physical Reclaim may remove the body. The historical graph must still remember that the body existed and that preservation was deliberately relinquished.

> **Cremation may destroy the promise of a body. It must not destroy the record of the funeral.**

---

## 11. Authority boundary

Cremation is retention administration, not an ordinary Ritual/Waking operation.

A Waking must not receive ambient authority to:

- create Cremation/ReleasePayload events;
- release RetentionClaims;
- Inter named lineages;
- Reclaim/Evict physical CAS objects;
- use provider-delete credentials.

A workflow may emit a structured request/recommendation that a payload is disposable if the surrounding application chooses to support such a convention. The actual Cremation remains an authorized administrative/history operation.

---

## 12. Schema reservation

Before durable retention schema is frozen, the model must be capable of representing an object-scoped release/Cremation event with at least conceptual roles for:

```text
Cremation / ObjectScopedRelease
    event identity
    target logical payload/content identity
    causal retention frontier observed
    actor/origin/authority
    claims/roots explicitly released or release rule evaluated
    outcome / unresolved surviving roots
    schema/version identity
```

The exact type names and whether the released-claim set is explicit or derivable from frontier + policy remain implementation decisions.

**[Classed 2026-09-05]** Retained STDIO bytes are ordinary payload content for every purpose here. `WakingResult.stdio` head/tail content and `StdioFragment` content are classed with failure evidence (see [`retention-residency-and-archive-semantics.md`](retention-residency-and-archive-semantics.md) §1.2), so a release decision reaches them through whatever rule governs that class and never through a rule of their own. Two consequences follow and are worth stating rather than leaving to be rediscovered. First, the *record* survives its content: a Cremation that releases a fragment's bytes leaves the `StdioFragment` itself as history that a Waking's outcome was unobserved and that a fragment once existed, exactly as §10 keeps historical metadata for every other released payload. Second, releasing those bytes can never change a terminal disposition or a replay decision, because nothing reads them to make one — they are annotation, and annotation is the one payload class whose release is guaranteed not to alter what the graph would do next.

The persisted shape must support deterministic replay of the question:

> Which preservation obligations did this Cremation have authority to release, and which obligations survived convergence?

A mutable `retained=false` field is not sufficient.

---

## 13. Required conformance cases

Before distributed Cremation/Release semantics ship, tests should demonstrate at least:

1. claim-level `ReleaseRetention C1` does not release unrelated claim `C2`;
2. Cremation releases all releasable target claims visible at its causal frontier;
3. a concurrent unseen claim survives Cremation after replica convergence;
4. a later claim created after Cremation may establish a new preservation obligation;
5. Cremation does not physically delete bytes;
6. Reclaim may remove copies only after all active preservation roots permit it;
7. different stores may retain reclaimable copies for different lengths of time without changing authoritative Cremation history;
8. physical rediscovery of exact bytes does not erase Cremation history;
9. rediscovery alone does not create a new RetentionClaim;
10. an active named-lineage preservation root prevents unsafe global reclamation even if explicit claims were released;
11. Interment cannot be implicitly performed by Cremation;
12. Cremation cannot be implicitly performed by Interment;
13. a Waking cannot Cremate or Reclaim payload through ambient authority;
14. authoritative identity/provenance/Cremation history survives final physical payload Reclaim.

---

## 14. Reserved terminology

| Term | Meaning |
|---|---|
| **Release / ReleaseRetention** | generic technical release of one identified preservation obligation |
| **ReleasePayload / object-scoped release** | technical operation releasing releasable preservation obligations for a target at a causal frontier |
| **Cremate / Cremation** | GIWRI-facing object-scoped payload-release operation; relinquishes preservation promise but does not physically delete bytes |
| **Reclaim** | physically remove an eligible stored representation/copy |
| **Inter / Interment** | retire a maintained named project-state lineage; not a payload-release operation |
| **Embalm** | make local residency unnecessary only after required remote/archive preservation is proven |
| **Exhume** | retrieve/verify archived retained payload; not Resurrection |

---

## 15. Design posture

The lifecycle now separates three superficially destructive intents:

```text
Inter lineage
    "stop maintaining this evolutionary line"

Cremate payload
    "the project no longer promises these bytes will survive"

Reclaim physical copy
    "delete this eligible stored representation"
```

And it separates Cremation from Embalming:

```text
Embalm
    "do not keep this body here; preserve it elsewhere"

Cremate
    "we no longer promise to preserve the body at all"
```

The practical rule is:

> **You may resurrect an Interred lineage and Exhume an Embalmed payload. After Cremation, any surviving body is a rediscovery, not fulfillment of the old preservation promise.**
