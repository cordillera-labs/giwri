# Decentralized project state and evidence convergence

GIWRI should treat durable project state according to the fundamental philosophy of a decentralized version-control system rather than as a client of one authoritative database.

> **A GIWRI project is a replicable authority, not a cache of a server-owned truth.**

A complete project state may be copied to another machine, worked on independently and offline, allowed to diverge, allowed to accumulate new workflow revisions and execution evidence, and later merged with another copy. Local paths, network filesystems, removable media, peer machines, and remote services are transport/location choices rather than different semantic modes.

This is a design direction for the authoritative state model. Exact CLI vocabulary, wire protocols, packing formats, signatures, and remote-service implementations remain open.

The cross-cutting merge algebra and causal-order vocabulary are specified in [`causal-history-and-convergence-semantics.md`](causal-history-and-convergence-semantics.md): durable authority is an immutable causal fact graph, compatible histories converge by an identity-preserving commutative/associative/idempotent join, and derived conflict state is not the same thing as fact-layer merge failure.

## Tentative vocabulary for independently advancing histories

GIWRI has several genuinely similar but operationally independent history domains. A mutable project root may advance while a Ritual definition does not; a Ritual definition may advance while the mutable project root does not; both histories may diverge into multiple concurrently maintained experimental alternatives; and external Git history may move independently of either. Because GIWRI is expected to integrate with Git, its own user-facing vocabulary should not overload Git's `branch`, `HEAD`, checkout, or related source-control terms.

The preferred tentative term for a **named maintained history of captured project state** is **Chronicle**. A Chronicle is a movable named reference through the immutable project-state history: for example, a project may maintain Chronicles such as `baseline`, `high-noise`, or `alternate-inputs` concurrently while running one or more Ritual-definition histories against them. **Lineage** is the runner-up term if Chronicle proves awkward in later CLI/storage design, but Chronicle is preferred because it is distinctive and less likely to collide with terminology from Git, execution graphs, provenance systems, or other workflow tooling.

The preferred tentative term for the **ProjectState revision currently nominated by a Chronicle** is **Quill**. A Quill is an explicit movable reference, not a graph-theoretic or chronological property of the referenced revision. Moving a Chronicle's Quill does not assert that the target is the newest ProjectState revision, a leaf of the history graph, or globally preferred; it states only that this Chronicle presently continues from that revision. This distinction is especially important for future Git integration, where a Chronicle Quill and a Git branch tip may be related or synchronized without either being mistaken for Git `HEAD` or for the mutable project root itself.

For Ritual-definition history, the corresponding tentative vocabulary is **Bloodline** for a named maintained definition history and **Scion** for the DefinitionRevision currently nominated by that Bloodline. A Ritual need not have one privileged globally current definition: several Bloodlines may remain concurrently active, each with its own Scion, and graph instances pin exact DefinitionRevision identities rather than following a moving Scion after creation.

These names describe different state domains even though the underlying structures are homologous:

```text
project-state history
    Chronicle "baseline"      -> Quill P42
    Chronicle "high-noise"    -> Quill P57

Ritual-definition history
    Bloodline "baseline"      -> Scion R42
    Bloodline "new-grader"    -> Scion R57

external Git history
    Git branch / Git HEAD      -> Git objects and refs
```

Advancement in any row implies nothing about advancement in another. The same captured project state may be exercised by several Ritual Bloodlines; the same Ritual Scion may be exercised against several Chronicles; and neither relation implies anything about the Git worktree or Git `HEAD`.

**Strand** is tentatively reserved for execution-side graph traversal/path vocabulary rather than project-state history. That preserves a useful term for describing runtime traversal without creating another cross-domain collision.

The complete immutable ancestry graph may still be described generically as a history graph; **phylogeny** remains a possible architecture/lore term for the complete ancestry structure if a stronger distinction becomes useful. The tentative terms above name maintained references within those histories, not graph-theoretic properties inferred from recency. In particular, neither a Chronicle's Quill nor a Bloodline's Scion is defined by timestamp, UUID ordering, filesystem ordering, or absence of descendants.

## Full replication is the semantic baseline

The baseline model is analogous to decentralized source control: a full authority replica has enough authoritative state to remain independently useful without a network connection.

A complete authority replica should be able to:

- inspect workflow-definition and lineage history;
- author new workflow revisions and divergent maintained histories;
- execute pinned definitions when required payload is locally resident or retrievable from configured stores;
- preserve exact configuration and runtime evidence;
- accumulate new graph instances, activations, Wakings, outcomes, and retained evidence;
- perform local analysis over the evidence it possesses;
- later exchange and merge state with another replica.

Partial clones, sparse payload residency, lazy artifact retrieval, remote object stores, and tiered storage may later be valuable physical optimizations. They should not become the conceptual source of truth or require the execution kernel to behave as a thin client.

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

## Authority completeness and payload completeness are different

A replica can possess complete authoritative history without storing every retained payload byte locally.

GIWRI should distinguish:

- **authority-complete** — enough immutable project/history state is present to understand definitions, executions, ancestry, provenance, retention obligations, and logical object identity;
- **payload-complete** — all payload bytes required by the relevant retained logical state are also resident locally;
- **payload-sparse** — authoritative history is complete enough to reason about the project while some retained payloads are intentionally archived/promised elsewhere.

A developer laptop may therefore be authority-complete and payload-sparse while a laboratory NAS or object store retains terabytes of cold experimental payload.

This does not make the remote store the semantic owner of the project.

## Authoritative state is an immutable object graph plus movable references

The natural convergence model is an immutable object graph containing at least:

- workflow-definition revisions;
- lineage/entity-correspondence records;
- normalized definition identities and the static topology documents they identify;
- graph-instance definitions and pinned configuration snapshots;
- activation and Waking observations;
- outcome, retry, reuse, traversal, treatment, and resource observations;
- references to retained successful artifacts and failure evidence;
- logical lifecycle events such as Interment/Resurrection;
- replicated payload-retention claims/releases where those semantics are used;
- schema/version metadata needed to interpret those records.

Mutable named references may point into that immutable graph. Tentatively, a project Chronicle selects its Quill ProjectState revision, while a Ritual Bloodline selects its Scion DefinitionRevision. Divergence creates multiple legitimate descendants rather than overwriting history, and no reference is inferred merely from which descendant is newest.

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

The merge operation is therefore itself durable workflow-definition history. GIWRI-mediated authoring should create child revisions against exact expected parent identities rather than relying on a mutable global "latest" value. Named Bloodlines and Scions are references into this graph, not substitutes for the graph and not properties inferred from it.

Raw-text editing, unbound lineage, and apocryphal imports remain compatible with this model: exact definitions are still immutable objects that can be exchanged, while uncertain lineage remains explicit rather than being fabricated during synchronization.

## Execution evidence converges by identity-compatible set union

Execution history has a different merge character from workflow definitions. In the conventional distributed-systems formulation, these observations are the simplest case of the compatible-history join: copied stable identities reconverge idempotently, independent observations coexist, and ingestion order carries no authority.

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

## Retention claims converge; residency does not need to

Payload preservation intent and payload location are separate distributed concerns.

A durable retention claim may say that payload for logical object `X` must remain recoverable under some policy. Such claims participate in authoritative project history and can converge between authority replicas.

Per-store residency preferences generally do not. A laptop may prefer `X` absent locally while a laboratory NAS requires `X` resident.

The machine-local Capture `unmapped` policy is also outside project history.
It may refuse an admission on one host while another host proceeds, but the
refusing host writes no competing Capture fact. The tracked grant still alone
decides which bytes a successful admission captures; neither the local policy
nor the observed unmapped names are recorded or merged.

Likewise physical absence is not an authoritative replicated deletion event.

> **Synchronization converges what an object means and why it must be preserved; it does not force all replicas to converge on where its bytes physically live.**

This implies:

```text
Laptop:
    X retention claim = active
    X payload = archived/not local

NAS:
    X retention claim = active
    X payload = resident
```

is a normal converged logical state.

Synchronization must never infer:

```text
"Laptop lacks X, therefore delete X from NAS"
```

or require the reverse download merely because the NAS has a copy.

Exact retention/residency/archive semantics live in [`retention-residency-and-archive-semantics.md`](retention-residency-and-archive-semantics.md).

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

- exact workflow-definition revision and normalized definition identity;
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

The persisted identity model must detect that two continuation histories descend from the same unresolved instance state. `ExecutionContinuation` ancestry provides the required structure: independent resumes from one recorded frontier create sibling continuations that survive merge.

The invariant is:

> **Concurrent project histories may merge automatically; conflicting continuations of one graph instance must never be silently collapsed.**

## Transport is not authority

Synchronization should eventually support a transport-neutral object exchange model.

A "remote" may be another authority replica, a payload object store, or both. Those roles are separate.

The same logical history exchange should be possible through local copies, bundle files, peer transfer, or hosted services. Payload replication may use NAS/object stores without requiring them to understand GIWRI's complete authority-history schema.

The first implementation does not need a hosted synchronization service. A portable full-history bundle plus deterministic import/merge is sufficient to prove the authority-state model before network protocol complexity is introduced.

Later fetch/push/clone-style interfaces should move immutable objects and references without changing identities.

Because every object moved is immutable and self-verifying and every reference exchange is an idempotent union, the exchange is set reconciliation, not a filesystem over the wire: no rename, no partial write, no cache to keep coherent, and any operation may be retried without a retry policy. What the transport must be good at is instead the shape of the traffic — many thousands of small objects, a few very large ones, and no reason for one slow object to hold the others back. That argues for a multiplexed transport with independent streams (QUIC, or a batching/packing layer over one stream, as git's packfile is) rather than one ordered byte stream per exchange; the choice is open and is not an authority question.

## Artifact data and full logical state

The semantic baseline is a complete logical project history. Large artifact payloads may dominate physical storage, so later implementations may distinguish complete authoritative object/history state from whether every retained physical artifact payload is resident locally at a particular moment.

Any sparse/lazy representation must remain explicit. A replica must be able to distinguish at least conceptually:

```text
resident payload
archived/promised payload
payload intentionally absent by policy
required payload missing/degraded
```

Missing physical payload must never be mistaken for missing provenance.

For definition history and execution observations themselves, full replication should remain the normal expectation because those records are the evidence needed for longitudinal analysis.

Archive/Hydrate (GIWRI-facing Embalm/Exhume), Evict/Reclaim, retention claims, and provider-aware placement are defined in [`retention-residency-and-archive-semantics.md`](retention-residency-and-archive-semantics.md).

## Provenance and trust survive replication

State exchange must preserve origin rather than laundering imported observations into indistinguishable local facts.

At minimum, observations and definition history should retain their source/provenance identity across replicas. Cryptographic signing, organizational trust roots, authenticated remotes, or attestation may later become useful, especially when merging empirical histories across organizational boundaries.

Trust is an analytical/filtering dimension, not a reason to rewrite identity during import.

An observation copied from another replica remains the same observation.

## Project attribution converges like the observations it labels

`ProjectId` — the project's own durable identity, carried as a required member of every authority-bearing observation's `AuthorityContext` — is not a special case of convergence. It is ordinary content on an ordinary observation, and it converges exactly as [`causal-history-and-convergence-semantics.md`](causal-history-and-convergence-semantics.md) already requires: an identity-compatible join preserves whatever a record already says, attribution included.

Two replicas of one project are the plain case. Both carry the same `ProjectId`, because it travels with the project directory rather than being generated per replica, so every observation each replica records independently and every observation the two exchange still say the same thing about which project they belong to. Joining their histories does not create a conflict to resolve; it is set union over observations that already agree.

A duplicated `ProjectId` across copies is **not** an integrity failure. `docs/causal-history-and-convergence-semantics.md` scopes the same-identity/different-body integrity check to *record* identity — two records claiming one `RecordId` with different bytes. `ProjectId` is not a record identity; nothing constrains how many records, replicas, or observations may legitimately carry the same one, in the same way nothing constrains how many observations may legitimately share one `PrincipalId`. Seeing one `ProjectId` on records from two machines is exactly what a healthy copy looks like, not evidence of a corrupted merge.

What convergence does not do is invent agreement that was never recorded. If two projects that were never one — distinct `ProjectId`s from distinct `giwri init` runs — happen to accumulate a shared Grimoire, their observations converge as the independent facts they are: each keeps its own attribution, and nothing about the join collapses two projects into one or infers a relationship neither project declared.

## Schema evolution is part of long-term durability

Decentralized histories may outlive the GIWRI version that produced them.

Persisted definition, lineage, graph-instance, execution-observation, lifecycle, and retention envelopes produced at or after the `1.0.0` authoritative-history compatibility boundary require explicit schema/version identity and migration/compatibility rules. A new replica must be able to ingest those old authoritative objects without silently changing their semantic identity. This obligation does not turn disposable caches or tightly build-coupled helper protocols into long-term exchange surfaces; their own declared policies govern them.

Physical representation may evolve. Historical meaning must not.

## Design consequences

This direction implies several early constraints:

1. no machine-local auto-increment key may be the sole durable identity for mergeable state;
2. immutable records should be exchangeable without rewriting identity;
3. duplicate imported evidence must converge idempotently;
4. divergent definition histories are preserved and merged explicitly rather than overwritten;
5. raw execution evidence is authoritative while aggregate statistics remain derived;
6. cohort/environment provenance survives evidence merging;
7. project authority state must remain useful offline;
8. remote/network storage is an optional transport/replication layer, not a required semantic dependency;
9. retained execution evidence and the definition history needed to interpret it move together;
10. schema/version compatibility is part of the persistence contract from the beginning;
11. physical absence is never interpreted as logical deletion intent;
12. storage placement/residency is separate from logical liveness and replicated retention obligations;
13. an authority-complete replica may legitimately be payload-sparse;
14. mutable project-state roots, Chronicles/Quills, Ritual Bloodlines/Scions, pinned graph instances, and external Git refs are distinct reference domains whose advancement must never be inferred from one another.

## Relationship to the boring-kernel law

Decentralized replication should not make the execution kernel distributed.

The kernel still consumes one pinned definition and exact immutable inputs and writes detailed immutable observations into local authoritative project state. Replication, history reconciliation, retention-policy convergence, history exchange, remote payload placement, and cross-machine statistical analysis are higher-level state/history/storage services around the kernel.

A Materializer may ask the storage layer to Hydrate an archived required input before a Waking starts, but the Waking itself remains ignorant of distributed storage and receives only the ordinary execution view.

> **Boring execution kernel, rich immutable evidence.**

The stronger distributed corollary is:

> **Make the evidence portable and convergent; do not make the kernel network-dependent.**
