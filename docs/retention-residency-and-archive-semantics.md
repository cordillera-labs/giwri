# Retention, residency, and archive semantic commitments

**Status:** normative architecture companion for storage/lifecycle boundaries  
**Scope:** logical liveness versus payload preservation, retention obligations, local residency, physical placement, Archive/Hydrate, Embalm/Exhume, Evict/Reclaim, synchronization behavior, and V1 abstraction boundaries  
**Non-goals:** freezing remote transport protocols, exact CLI syntax, a permanent retention-policy language, one storage-provider API, or requiring remote storage in minimal V1

GIWRI's immutable history and object-store model must distinguish several questions that are easy to collapse accidentally:

- Is a logical object/lineage still live or has it been intentionally retired?
- Must its payload bytes remain recoverable somewhere?
- Does this particular machine/store want those bytes physically resident here?
- Which stores actually possess verified copies right now?

These are different state dimensions.

The central laws are:

> **Logical liveness, payload-retention obligation, per-store residency policy, and observed physical placement are orthogonal concepts.**

> **History synchronization may converge liveness and replicated retention intent. It must not interpret physical absence as deletion intent or force every replica to have the same payload residency.**

> **Archive/Embalm may free local space only after GIWRI proves that the post-eviction placement state satisfies the active retention policy.**

> **Hydrate/Exhume changes physical residency, not logical identity or liveness.**

These semantics are intentionally richer than minimal local-only V1 so the first storage abstractions do not bake in assumptions that later make NAS/S3-scale scientific retention difficult.

---

## 1. Four state dimensions

### 1.1 Logical service state

Logical lifecycle state answers whether a logical target remains intentionally live in current project/history interpretation.

At minimum:

```text
LIVE
INTERRED
AMBIGUOUS
```

`Resurrection` is a causal transition/history event that moves an intentionally interred target back into a live interpretation. It is not a physical fetch operation.

Interment/resurrection convergence semantics are defined in [`interment-resurrection-convergence.md`](interment-resurrection-convergence.md).

### 1.2 Payload-retention obligations

Retention answers whether payload bytes must remain recoverable somewhere and under what durability conditions.

A logical target may be Interred while its bytes remain required for future audit/reanalysis. Conversely, some recomputable live-derived payload may eventually have no long-term payload-retention obligation if policy permits recomputation from retained ancestors.

A retention obligation is therefore not the same thing as liveness.

**[Classed 2026-09-05]** The one-way STDIO boundary adds two kinds of payload bytes, and both are classed here as **failure evidence**, alongside the harvested writable state a failed Waking already retains. The first is `WakingResult.stdio` content: the head and tail fragments of an unclaimed stream kept when a Waking failed, and the partial bytes of a slot-claimed stream kept under the same evidence-retention policy. The second is the `StdioFragment` family, the diagnostic record of a Waking whose outcome could not be observed. Neither is a semantic value, neither participates in dataflow, and neither is referenced by an `ActivationResolution` — which is exactly why they belong in the same retention class as other failure evidence rather than in the class that holds a graph's results. A stream a slot claimed and that *resolved* is not in this class at all: it is an ordinary semantic value with the ordinary obligations of one. The local CAS reachability collector follows the stored references from these records, but it does not implement evidence-class retention or release policy; this classification still states what obligations such a future policy must honor.

Conceptually a durable retention claim may express requirements such as:

```text
target logical object/content
claim identity
minimum qualifying durable copies
acceptable storage classes/providers/domains
optional stronger locality/provider requirements
causal/provenance/actor metadata
active/released state by additive history
```

Exact schema/type names remain open.

### 1.3 Per-store residency policy

Residency policy answers what a particular local store/installation wants to keep physically present.

Examples include conceptual preferences such as:

```text
pinned            # keep a local copy
cache             # local copy useful but evictable
absent-preferred  # prefer remote/archive-only once preservation is satisfied
```

Residency policy is generally local administrative configuration, not globally replicated project-history truth. A laptop and a laboratory NAS may legitimately have opposite residency policies for the same logical object.

### 1.4 Observed physical placement

Placement answers which physical stores are currently known/verified to possess the immutable payload.

Conceptually:

```text
placements(ContentDigest X) = {
    local-store,
    lab-nas,
    archive-s3
}
```

Placement is operational state/observation, not content identity and not eternal truth. A prior successful replication observation may later be invalidated by hardware/provider failure.

---

## 2. Logical state and physical state must never masquerade as one another

The following combinations are valid:

```text
LIVE      + locally resident
LIVE      + not local, recoverable remotely
INTERRED  + locally resident
INTERRED  + not local, recoverable remotely
INTERRED  + payload no longer retained anywhere, historical metadata only
AMBIGUOUS + payload preserved while reconciliation is pending
```

Physical bytes returning to a store do not Resurrect a logical target.

Logical Interment does not by itself delete or evict payload.

> **Replication/Hydration cannot create Resurrection. Interment cannot silently cancel independent retention obligations.**

---

## 3. Retention claims converge additively

A distributed retention system must not encode preservation intent as one mutable boolean that can be overwritten by a stale replica.

The conceptual model is an identified claim plus an explicit later release of that claim:

```text
RetentionClaim C17
    target = X
    requirement = keep payload recoverable

ReleaseRetention C17
```

If another replica independently creates `RetentionClaim C29`, releasing `C17` does not release `C29`.

After synchronization:

```text
C17 = released
C29 = active
```

and the payload remains required.

The exact persisted event vocabulary remains open, but this convergence property is normative:

> **One actor may release only the retention obligation it has authority to release; stale absence or an unrelated release must never erase another active preservation claim.**

---

## 4. Physical store roles and AuthorityReplica roles are separate

A GIWRI remote may provide different capabilities.

An **AuthorityReplica** carries enough immutable project/history state to participate in decentralized history convergence.

A **PhysicalObjectStore** stores immutable payload bytes.

A provider may be both, or only one.

Examples:

```text
developer laptop
    AuthorityReplica
    PhysicalObjectStore

laboratory NAS
    possibly AuthorityReplica
    PhysicalObjectStore

S3 bucket
    PhysicalObjectStore
    not necessarily an AuthorityReplica
```

This distinction matters because storing artifact bytes remotely must not imply that workflow/interment history is synchronized into that store.

The user may later receive high-level porcelain that composes these services, but the architecture must not conflate them.

---

## 5. Archive and Hydrate are the generic storage verbs

### 5.1 Archive

**Archive** ensures that an immutable payload satisfies a durable retention policy on qualifying non-local/archive storage such that local residency can become unnecessary.

Archive alone does not imply local deletion. A higher-level archive-and-evict operation may perform both only in preservation-first order.

### 5.2 Hydrate

**Hydrate** retrieves/verifies an immutable payload into the current physical store.

Hydration preserves the same logical `ContentDigest`; it does not create a new artifact, new execution observation, or logical Resurrection.

### 5.3 GIWRI porcelain: Embalm and Exhume

GIWRI reserves **Embalm** as the user-facing metaphor for policy-checked archival that may free local space after remote durability is proven.

GIWRI reserves **Exhume** as the user-facing metaphor for Hydrate/retrieving archived payload back to the local store.

Conceptual commands are:

```text
giwri embalm <logical-object>
giwri exhume <logical-object>
```

Exact selectors, flags, policy syntax, and command spelling details remain interface work, but the semantic meanings above are reserved.

`Reanimation`/`Waking` remain execution terminology; Exhume does not execute the object.

---

## 6. Embalm is preservation-first and may fail safely

For an object `X`, Embalm must not remove the local copy merely because a remote is configured.

Conceptually:

```text
resolve X and active retention obligations
        |
select qualifying archive provider(s)
        |
replicate missing immutable payload
        |
receive durability acknowledgement(s)
        |
verify immutable identity/content
        |
evaluate post-eviction placement against policy
        |
        +-- insufficient -> FAIL, local payload remains
        |
        +-- sufficient -> local Evict may proceed
```

Examples of reasons Embalm must fail without deleting the local source include:

- no qualifying remote responds;
- a remote reports the payload absent and replication cannot complete;
- integrity/digest verification fails;
- policy requires at least two qualifying durable copies but only one can be established;
- provider/store class does not satisfy the retention requirement;
- durability acknowledgement is ambiguous or insufficient for the configured policy.

The hard law is:

> **Embalm may change local residency only after the desired post-operation state is already known to satisfy active retention obligations.**

---

## 7. Evict and Reclaim are different physical operations

### 7.1 Evict

**Evict** removes this store's physical copy while the payload remains required/recoverable through qualifying other placement(s).

Example:

```text
before:
    laptop = resident
    NAS    = verified durable

after local Evict:
    laptop = absent/promised
    NAS    = verified durable
```

Eviction is a locality/storage-tier decision. It does not change logical liveness or retention history.

### 7.2 Reclaim

**Reclaim** removes physical data/representations that active preservation obligations no longer require this copy to satisfy.

Reclaim may eventually remove the final payload copy only when no active retention/liveness/evidence obligation requires the payload to remain recoverable and historical correctness permits metadata-only survival.

Authoritative identity/provenance/tombstone/history remains according to its own retention laws.

Thus:

> **Evict means “not here.” Reclaim means “this physical copy is no longer required by preservation policy.”**

Both recover storage space; their preconditions differ.

### 7.3 Runtime-provider caches are engine-private residue, and an operator releases them explicitly

A Runtime provider holds physical state that is neither GIWRI payload nor GIWRI authority: acquired image blobs, materialized root filesystems a Waking's sandbox projects, and the garbage-collection roots the Nix provider holds into a store GIWRI does not own. Milestone 2.2's OCI provider keeps that state in a cache **GIWRI owns** rather than in provider-native storage, precisely so its lifecycle is answerable here rather than inside a tool; M2.3's Nix provider holds its roots beside it for the same reason.

Three parts of that lifecycle are settled differently.

**Incomplete residue is provider hygiene, and is already reclaimed.** The composed tooling leaves a partial file behind after an interrupted acquisition and never returns for it. The provider sweeps both blob and root-filesystem residue at startup, opportunistically and without failing for having been unable to, and trusts a cached blob only after re-hashing it against the digest that names it. Nothing about that decision needs a retention policy: the residue is not a copy of anything, and no record references it. Reclamation never touches it: a `.partial.` entry another process is writing is live workspace, and one whose writer is gone belongs to the sweep that already owns it.

**Complete entries are released by explicit operator action, and idleness plus structural safety is what qualifies them.** By owner decision (2026-09-03), a provider cache entry's **reconstructibility is reference-level**, and that supersedes the earlier reading — that a `cache` entry stays while any retained result references it — for this residency class. A durable result keeps the authored reference and the provider-native identity, and under ordinary circumstances those re-realize the same environment; bit-identical re-realization is not a release precondition, and holding content forever is not default behaviour.

Reference-level reconstructibility carries two consequences, and naming only the first would understate it. A released entry may be **unobtainable** when it is next wanted, and — where the authored reference is mutable, as an OCI tag or an unlocked Nix input is — it may **re-realize to different content than it held**. Neither is new: [`runtime-environment-and-secret-semantics.md`](runtime-environment-and-secret-semantics.md) already states that a deliberately mutable source may resolve to a different realization on a later Waking, and already names the mitigation — pin an immutable digest or lock the inputs — for anyone who needs exact runtime constancy. What idle-driven release changes is the frequency, not the property: it makes re-resolution a routine, operator-scheduled event rather than an occasional one. The plan's `reconstruction` column (`digest-pinned` or `reference`) reports which class an entry is in; it is information, never a gate, because the decision of what to pin belongs to whoever authored the reference.

`giwri reclaim runtime-cache plan|apply` is the whole of the surface. An entry is releasable when three things hold together: no Waking naming any result of its operation is missing a `WakingResult` (so no payload may still be running against it), its newest evidence is older than an operator-stated `--idle-days` threshold (default seven, `0` refused), and every record that would explain it decoded cleanly. Evidence counts **permissively toward holding and strictly toward releasing**: any readable evidence protects content, only cleanly decoded evidence ages it, and an undecodable record or an entry no record explains holds its content and says so.

Two consequences of that are worth stating plainly. A realization has no recorded evidence *while it is happening* — the durable result is written after the build or pull returns, and nothing bounds how long that takes — so for as long as no result claims an operation, the entry's own filesystem stamp counts alongside the operation's admission: a root a long realization has just written is fresh however old its admission is, and a realization abandoned before it recorded anything still ages, because the stamp it left stopped moving with it. Once a result is durable the records are the whole evidence again. And a release is whole or it does not happen: where several links pin one store output, a release that cannot move every one of them aside puts back what it moved, frees nothing, and says so per group rather than claiming a release that did not happen.

What the earlier open question worried about is answered rather than argued away. The local-reuse law in [`runtime-environment-and-secret-semantics.md`](runtime-environment-and-secret-semantics.md) §3.1 is untouched, because a live Waking's realization is never a release candidate: a Waking with no terminal fact holds its content whatever its age. And the residency policy is not inside a provider adapter — it is computed from the project's recorded history, under the same exclusive registry handle every other project-state operation takes.

**[Added 2026-12-04] A provider input is evidence; its file beside the project is cache.** A Nix package-set source is rendered into an expression whose bytes are preserved to the CAS and named by the `RuntimeResolutionResult` — on success and on refusal alike — as its `provider_input` ([`runtime-environment-and-secret-semantics.md`](runtime-environment-and-secret-semantics.md) §4.1). That CAS object is retained evidence: CAS reclamation reads it as a reference from the result and keeps it while the result stands, because it is what makes the result reproducible. The copy written under `.giwri/runtime/nix-inputs/` for Nix to evaluate is `cache` in §1.3's sense: it is rewritten on every use, never trusted, and `giwri why runtime-resolution` re-materializes it from the CAS when a rerun needs it, so deleting it costs nothing.

**A release is never a Release.** No preservation obligation changes, no record is written, and no record is removed. See [`payload-release-and-cremation-semantics.md`](payload-release-and-cremation-semantics.md) §7.1 for the distinction between reclaiming a payload copy and reclaiming provider cache residency.

**What remains open** is narrower than it was: OCI layer blobs (`blobs/`) are never released, because a durable result records the platform-manifest digest and not the layer digests beneath it, so nothing today can say which blobs an entry needs; and cache entries no record explains are reported and held rather than removed. Both are `DEFERRED.md` entries.

A provider cache is still never a retention obligation and never satisfies one — it is a `cache` in this document's own residency vocabulary (§1.3), reconstructible from its authored source and holding no evidence. An operator may still remove the cache root entirely at any time; the verb exists because doing it selectively, with the history consulted, is better than doing it with a hammer.

---

## 8. Local payload availability states

A useful conceptual local availability model is:

### Resident

The payload is physically present in a qualifying local object store and verified by immutable identity.

### Promised / archived

The payload is intentionally absent locally but GIWRI has one or more configured qualifying providers expected to supply the immutable object and active retention policy is currently satisfied.

The final persisted/user-facing term may be refined, but the distinction from accidental absence is required.

### Absent by policy

The payload is not locally present and no active preservation obligation requires this replica to recover it. Historical metadata may remain.

### Missing / degraded

The payload is required by active preservation policy but no qualifying resident or reachable/known durable copy currently satisfies that obligation.

`Missing` is a diagnosed integrity/durability violation, not a state that GIWRI-controlled reclamation may intentionally create.

> **GIWRI may discover loss caused by external reality. GIWRI must never intentionally transition required payload from recoverable to unrecoverable.**

---

## 9. Hydration and execution materialization compose automatically

A user may explicitly Exhume/Hydrate an archived logical object for inspection or prewarming.

However, ordinary workflow execution should not require the user to manually Hydrate every historical input first.

If an Activation resolves an immutable value whose payload is archived/not resident locally:

```text
Activation requires ContentDigest X
        |
planner/materializer resolves physical availability
        |
X not local but qualifying provider exists
        |
storage layer Hydrates/verifies X
        |
Materialize X into private execution view
        |
Waking may begin
```

The Waking process itself never receives raw CAS/storage-admin authority. Retrieval occurs in engine/storage infrastructure before execution begins.

A failed Hydrate is an infrastructure/staging failure; the process must not begin with a silently incomplete declared input.

This makes historical reanalysis a first-class workflow behavior: if an old retained input is archived, changing a later Ritual step and rerunning can automatically retrieve only the old immutable payloads actually needed by invalidated downstream computation.

---

## 10. Synchronization converges meaning, not physical absence

Synchronization between AuthorityReplicas exchanges/converges authoritative immutable history according to object type.

At minimum, logical lifecycle history and replicated retention claims may converge.

Per-store residency preference and mere physical absence generally do not.

The critical law is:

> **Absence is not a deletion event.**

Suppose:

```text
Laptop:
    X logically retained
    X payload not local

NAS:
    X logically retained
    X payload resident
```

History synchronization must not infer either:

```text
"Laptop lacks X, therefore delete X from NAS"
```

or:

```text
"NAS has X, therefore every laptop must download X"
```

Payload movement is governed separately by retention/residency policy.

> **Synchronization converges what an object means and why it must be preserved; it does not force all replicas to converge on where its bytes physically live.**

---

## 11. Interment cannot be used as a storage-tier hack

A user who wants:

> preserve `X` durably on NAS/S3 but do not keep it on this laptop

must not model that by Interring `X` locally and then reclaiming it.

That would incorrectly turn a residency preference into replicated logical retirement intent and could create resurrection conflicts when independent live history later reconverges.

The correct conceptual state is:

```text
logical state:       LIVE (or independently INTERRED if truly retired)
retention:           payload required
local residency:     absent-preferred
archive placement:   qualifying durable copy/copies exist
```

Interment remains a logical history operation only.

Retention roots/claims are therefore not Interment targets merely because they influence reclamation eligibility.

---

## 12. Retention obligations constrain reclamation globally; residency constrains it locally

Before removing one physical copy, GIWRI evaluates the post-operation placement set against every active retention obligation relevant to the payload.

Conceptually:

```text
placements_after = placements_before - candidate_copy

for each active RetentionClaim:
    if placements_after does not satisfy claim:
        removal forbidden
```

For example:

```text
claim:
    minimum durable copies = 2

placements:
    laptop
    NAS
    S3

Evict laptop -> allowed if NAS + S3 both qualify
remove S3 next -> forbidden if only NAS would remain
```

Retention policy may eventually distinguish failure domains/storage classes rather than counting every bit-identical copy equally. Exact policy language is deferred.

---

## 13. Replication success is evidence, not immortality

A successful archive/replication operation may record an observation that a provider acknowledged and GIWRI verified the immutable payload.

It must not become an eternal logical assertion that the provider can never lose data.

If a remote store later fails or becomes corrupt/unavailable, GIWRI may discover that an active retention obligation is no longer satisfied.

That produces a degraded/missing condition requiring repair/replication, not a rewriting of historical facts.

The architecture therefore distinguishes:

```text
historical fact:
    replication attempt P17 verified X at provider A

current operational assessment:
    provider A currently satisfies/does not satisfy retention policy
```

Storage-provider durability contracts and revalidation frequency remain implementation/policy questions.

---

## 14. Authority boundaries

Lifecycle/storage administration remains outside workflow Waking capabilities.

A Waking may receive ordinary Materialized input files and declared external effects. It may not directly acquire:

- physical CAS/object-store delete authority;
- retention-claim mutation authority;
- Interment/Resurrection history authority;
- Archive/Embalm/Evict/Reclaim administration authority;
- provider credentials merely because its input came from archived storage.

A command such as `giwri embalm ...` or `giwri reclaim ...` invoked inside an ordinary Waking must not work by ambient access to the host GIWRI authority store/object stores.

The engine/admin process may expose these commands to an authorized user outside the sandbox. That is a separate authority domain.

---

## 14.1 Why the Capture boundary is an allowlist, in storage terms

**[Stated 2026-09-17]** The project Capture grant is an authored-surface question and [`authored-surface-schema.md`](authored-surface-schema.md) settles it. What belongs here is the storage consequence, because it is the one an author will meet as a bill.

Capture is content-addressed and structure-sharing, so the cost of admitting a directory is not its size but its **churn**. A large, stable subtree costs once: every later Capture of an unchanged tree converges on the digest it already had, and admits no novel object at all. A subtree that changes between observations costs on **every** admission, and the cost is the changed content plus a new tree record for every directory on the path to it — so a build output directory that is rewritten on each run is the most expensive thing a project can capture, while a large vendored dependency that never moves is nearly free.

That inverts the intuition a byte count gives, and it is why the default flipped. Under a whole-root default the paths a project accumulates without deciding about — build outputs, package caches, editor state, coverage trees — are exactly the churning ones, and they are admitted silently, forever, by a manifest that says nothing. Under an allowlist a path costs storage only because somebody granted it, in a file they can read.

Reclamation is the answer for content **already admitted**: narrowing a grant changes what later observations take and never retracts an observation, because a recorded Capture is an immutable fact about what the project was. Sections 7 and 12 above govern what may then be released and what retention obligations stand in the way.

---

## 15. V1 boundary

Minimal local-only V1 does **not** require remote object stores, distributed retention claims, Embalm/Exhume, promised payloads, or automatic Hydration.

V1 should nevertheless structure interfaces so these later semantics do not require rewriting logical identity or execution code.

V1 should reserve at least these abstraction boundaries:

1. logical `ContentDigest` identity independent of physical location;
2. `PhysicalObjectStore` adapters independent of AuthorityStore records;
3. engine-private reclamation/retention authority outside Waking sandboxes;
4. materialization that asks storage for a logical value rather than directly assuming one local path;
5. retention/reachability logic distinct from Interment history;
6. physical placement/residency not embedded in reusable execution identity.

A simple V1 may have only one local physical object store and therefore collapse operational availability to `resident` versus `absent`, while preserving the interfaces needed for later provider-aware resolution.

### 15.1 Exact-reuse substitution under the V1 collapse

**[Stated 2026-09-05]** Exact-reuse source eligibility requires every slot value of the candidate resolution to be **present** in the store being asked, checked at lookup time through the same presence primitive the terminal admission path uses. Under the V1 collapse above, a source whose payloads are archived-with-provider is therefore a **miss**, recorded with the reason `source_absent`, rather than a hit that hydrates first. §9's compose-automatically law is not violated: it governs an Activation that has *decided to execute* and needs its declared inputs, and this decision is whether to execute at all. Hydrate-on-hit is the natural successor once operational availability stops being a two-valued question, and it is recorded in `DEFERRED.md`.

Residency is checked, not **held**. Nothing pins a source's payloads between the lookup and the admission of the substitution, so a reclamation in that window is refused at admission — the whole group or none of it — rather than producing a resolution naming content the store cannot provide. Substitution is likewise **not** a retention obligation: a substituted result creates no claim on the source's payloads, and the follow-up to make it a retention *reference* is recorded in `DEFERRED.md`.

---

## 16. Reserved terminology

The architecture reserves the following meanings:

| Term | Meaning |
|---|---|
| **Inter / Interment** | logical retirement in project/history state |
| **Resurrect / Resurrection** | explicit logical reopening after Interment or resolution of a resurrection ambiguity |
| **Retain / Retention claim** | establish payload-preservation obligation |
| **Release** | release one identified retention obligation |
| **Replicate** | add/verify another physical immutable payload copy |
| **Archive** | satisfy durable non-local/archive preservation requirements |
| **Embalm** | GIWRI user-facing archive-and-optionally-evict operation, preservation-first |
| **Hydrate** | retrieve/verify archived/promised payload into a physical store |
| **Exhume** | GIWRI user-facing Hydrate operation |
| **Evict** | remove this store's copy while preservation remains satisfied elsewhere |
| **Reclaim** | remove physical data no longer required by preservation policy through this copy |
| **Sync** | converge authoritative project/history state; payload movement is separate/policy-driven |
| **Materialize** | construct a private process-visible execution view from immutable content |

Surface CLI syntax remains open except that future use should preserve these semantic distinctions.

---

## 17. Required distributed conformance cases

Before remote/tiered storage semantics are implemented as durable schema, tests should demonstrate at least:

1. an Embalm attempt with no responding qualifying provider fails and leaves local payload resident;
2. policy requiring two durable copies refuses local eviction when only one remote copy can be verified;
3. successful Embalm verifies required remote copies before local eviction;
4. Exhume restores the exact `ContentDigest` without changing Interment/Resurrection state;
5. Materialize may transparently Hydrate a required archived input before Waking start;
6. a Waking cannot directly invoke storage-admin authority against CAS/retention state;
7. history synchronization does not propagate local physical absence as remote deletion;
8. history synchronization does not force all replicas to materialize identical payload sets;
9. an Interment does not cancel an independent active retention claim;
10. Release of one retention claim does not cancel a concurrent/unrelated claim;
11. local Evict is forbidden when it would violate post-operation retention requirements;
12. remote/provider loss may create a diagnosed retention violation but does not rewrite prior replication history;
13. physically reintroducing/fetching an Interred payload does not Resurrect it;
14. Resurrecting a logical target does not by itself imply immediate local Hydration;
15. a developer replica may remain authority-complete but payload-sparse while a separate store retains required large experimental payloads.

---

## 18. Design posture

GIWRI is intended to support experiments whose durable data history may be much larger than the developer workstation that created it.

A scientific workflow may generate terabytes of raw/intermediate data that are rarely needed after summary analysis but remain essential if a later methodological flaw requires reanalysis. The architecture should make that state ordinary:

```text
workflow/history/provenance: available locally
large retained payload:      durably archived elsewhere
local disk:                  free of cold payload
```

Years later, a revised Ritual may reference the same immutable historical data; GIWRI can Hydrate only the required payload and Materialize it automatically as execution reaches the affected branch.

The practical law is:

> **Cold bytes may leave the workstation without leaving the experiment.**

And the safety law is:

> **GIWRI may move or forget physical copies only when preservation policy says the experiment can still remember the data.**
