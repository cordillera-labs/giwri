# Decentralized project state and evidence convergence

GIWRI should treat durable project state according to the fundamental philosophy of a decentralized version-control system rather than as a client of one authoritative database.

> **A GIWRI project is a replicable authority, not a cache of a server-owned truth.**

A complete project state may be copied to another machine, worked on independently and offline, branched, allowed to accumulate new workflow revisions and execution evidence, and later merged with another copy. Local paths, network filesystems, removable media, peer machines, and remote services are transport/location choices rather than different semantic modes.

This is a design direction for the authoritative state model. Exact CLI vocabulary, wire protocols, packing formats, signatures, and remote-service implementations remain open.

## Full replication is the semantic baseline

The baseline model is analogous to decentralized source control: a full clone has enough authoritative state to remain independently useful without a network connection.

A complete replica should be able to:

- inspect workflow-definition and lineage history;
- author new workflow revisions and branches;
- execute pinned definitions;
- preserve exact configuration and runtime evidence;
- accumulate new graph instances, activations, Wakings, outcomes, and retained evidence;
- perform local analysis over the evidence it possesses;
- later exchange and merge state with another replica.

Partial clones, sparse histories, lazy artifact retrieval, remote object stores, and tiered storage may later be valuable physical optimizations. They should not become the conceptual source of truth or require the execution kernel to behave as a thin client.

The system should therefore be designed so that location is orthogonal to identity:

```text
same immutable project objects
        |
        +-- local filesystem
        +-- another workstation
        +-- shared/network storage
        +-- removable/offline bundle
        +-- remote service/object endpoint
```

## Authoritative state is an immutable object graph plus movable references

The natural convergence model is an immutable object graph containing at least:

- workflow-definition revisions;
- lineage/entity-correspondence records;
- canonical elaborated graph identities/snapshots;
- graph-instance definitions and pinned configuration snapshots;
- activation and Waking observations;
- outcome, retry, reuse, traversal, treatment, and resource observations;
- references to retained successful artifacts and failure evidence;
- schema/version metadata needed to interpret those records.

Mutable convenience references such as a current workflow head may point into that immutable graph. Branching creates multiple legitimate descendants rather than overwriting history.

Identity used for synchronization must not depend on one machine's database row numbers or insertion order. Exact immutable objects should have globally portable stable identity, preferably content-derived where semantics permit it; entities and independently created observations require stable globally unique identities whose values survive copying unchanged.

## Definition history merges like source history

Concurrent workflow authoring is expected rather than exceptional.

If two replicas both begin from revision `R42`, they may independently produce:

```text
        R42
       /   \
    R43a   R43b
```

Neither descendant is silently overwritten by the other when state converges.

Reconciling the designs produces an explicit new definition revision whose parents and semantic lineage relationships are recorded:

```text
    R43a   R43b
       \   /
        R44
```

The merge operation is therefore itself durable workflow-definition history. GIWRI-mediated authoring should create child revisions against an exact expected parent rather than relying on a mutable global "latest" value.

Raw-text editing, unbound lineage, and apocryphal imports remain compatible with this model: exact definitions are still immutable objects that can be exchanged, while uncertain lineage remains explicit rather than being fabricated during synchronization.

## Execution evidence converges primarily by set union

Execution history has a different merge character from workflow definitions.

> **Definitions may need semantic reconciliation. Observations normally need identity-preserving union.**

If replica A and replica B both contain a copied observation `O17`, merging their state must retain one logical `O17`, not count it twice. If each replica independently performs new work, their new observations have distinct stable identities and both survive the merge.

Conceptually:

```text
Replica A evidence: { O1, O2, O3, OA }
Replica B evidence: { O1, O2, O3, OB }

merged evidence:    { O1, O2, O3, OA, OB }
```

This property is essential for long-term empirical analysis. Copying a project to five machines and later reconverging it must not quintuple the historical sample count.

The authoritative empirical substrate should therefore be immutable observations, not incremented aggregate counters whose provenance cannot be reconstructed.

## Longitudinal statistics are rebuilt over converged evidence

A major purpose of synchronization is to combine empirical history collected on multiple machines into one coherent evidence corpus.

For example:

```text
workstation A
  410 graph instances

workstation B
  265 graph instances

laptop C
   73 graph instances

        merge evidence
             |
             v
coherent project history
  748 distinct graph instances
```

assuming no duplicated graph-instance identities beyond replicated history.

Derived statistics such as duration distributions, retry marginal value, edge traversal frequency, outcome rates, resource use, and path-density measures should then be recomputed or incrementally materialized from the merged raw evidence.

This follows the top-level law:

> **Preserve observations; recompute interpretations.**

Derived analytical caches may later use mergeable sufficient statistics for performance, but they are not the authoritative evidence and must be invalidatable/rebuildable.

## Merging evidence does not mean pooling away context

Combining observations from many machines creates one evidence corpus, not one homogeneous statistical population.

Each observation must retain enough context to distinguish relevant cohorts, such as:

- exact workflow and elaborated graph revision;
- workload/input identity;
- runtime/tool/model identity;
- declared and observed resource context;
- machine/executor/environment identity where useful and safe;
- treatment/fault-campaign identity;
- time/version epoch;
- provenance/trust origin where relevant.

A later analyst may decide that two cohorts are comparable and pool them, or may stratify them. Synchronization itself must not erase those distinctions.

This is especially important for agentic work, where model versions, service behavior, hardware, network conditions, and external state may change over time.

## Graph-instance identity and copied execution state

Independent executions of the same workflow revision on two replicas should create distinct graph-instance identities and merge naturally as independent observations.

A harder case is copying a project containing an unfinished graph instance and then resuming that *same* graph instance independently on more than one replica. That can create conflicting continuations of one semantic execution.

GIWRI must not resolve such split execution with last-writer-wins semantics.

The exact mechanism remains open, but the persisted identity model must be capable of detecting that two continuation histories descend from the same unresolved instance state. Possible later mechanisms include explicit continuation/fork identity, single-writer epochs, or preserving both continuations as divergent execution branches requiring an explicit resolution policy.

The early invariant is:

> **Concurrent project histories may merge automatically; conflicting continuations of one graph instance must never be silently collapsed.**

## Transport is not authority

Synchronization should eventually support a transport-neutral object exchange model.

A "remote" is another reachable project/object store, not the semantic owner of the project. The same logical operations should be possible through local copies, bundle files, peer transfer, or hosted services.

The first implementation does not need a hosted synchronization service. A portable full-history bundle plus deterministic import/merge is sufficient to prove the state model before network protocol complexity is introduced.

Later fetch/push/clone-style interfaces should move immutable objects and references without changing their identities.

## Artifact data and full logical state

The semantic baseline is a complete project history. Large artifact payloads may dominate physical storage, so later implementations may distinguish the complete logical object graph from whether every referenced physical artifact blob is materialized locally at a particular moment.

Any sparse/lazy representation must remain explicit. A replica must be able to say which retained objects are locally materialized and which are referenced elsewhere; missing physical payload must not be mistaken for missing provenance.

For definition history and execution observations themselves, full replication should remain the normal expectation because those records are the evidence needed for longitudinal analysis.

## Provenance and trust survive replication

State exchange must preserve origin rather than laundering imported observations into indistinguishable local facts.

At minimum, observations and definition history should retain their source/provenance identity across replicas. Cryptographic signing, organizational trust roots, authenticated remotes, or attestation may later become useful, especially when merging empirical histories across organizational boundaries.

Trust is an analytical/filtering dimension, not a reason to rewrite identity during import.

An observation copied from another replica remains the same observation.

## Schema evolution is part of long-term durability

Decentralized histories may outlive the GIWRI version that produced them.

Persisted definition, lineage, graph-instance, and execution-observation envelopes therefore require explicit schema/version identity and migration/compatibility rules. A new replica must be able to ingest old objects without silently changing their semantic identity.

Physical representation may evolve. Historical meaning must not.

## Design consequences

This direction implies several early constraints:

1. no machine-local auto-increment key may be the sole durable identity for mergeable state;
2. immutable records should be exchangeable without rewriting identity;
3. duplicate imported evidence must converge idempotently;
4. definition branches are preserved and merged explicitly rather than overwritten;
5. raw execution evidence is authoritative while aggregate statistics remain derived;
6. cohort/environment provenance survives evidence merging;
7. project state must remain useful offline;
8. remote/network storage is an optional transport/replication layer, not a required semantic dependency;
9. retained execution evidence and the definition history needed to interpret it move together;
10. schema/version compatibility is part of the persistence contract from the beginning.

## Relationship to the boring-kernel law

Decentralized replication should not make the execution kernel distributed.

The kernel still consumes one pinned definition and writes detailed immutable observations into the local authoritative project state. Replication, branch reconciliation, history exchange, and cross-machine statistical analysis are higher-level state/history services around that kernel.

> **Boring execution kernel, rich immutable evidence.**

The stronger distributed corollary is:

> **Make the evidence portable and convergent; do not make the kernel network-dependent.**
