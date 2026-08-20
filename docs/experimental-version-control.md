# GIWRI as version control for experimental workflows and state

GIWRI's execution, storage, lineage, and replication requirements are converging on a broader product shape than an ordinary workflow runner with a cache.

> **GIWRI is becoming a version-control system for experimental workflows and their evidence.**

This does not mean GIWRI must reimplement every feature of Git or make replacing Git for ordinary software development a product goal. It means a GIWRI project should be self-sufficient as the authoritative history of an experiment: workflow definitions, source/input states, execution instances, results, failures, provenance, lineage, Interments, retention obligations, and later analytical interpretations can all be related through one durable decentralized history.

Git remains useful prior art and may remain an excellent interoperability layer for source code. But GIWRI's own historical correctness should not depend on an external Git repository continuing to exist.

## The experimental-data problem

Experimental work has an awkward storage profile:

- results are often expensive or impossible to reproduce exactly;
- future relevance is difficult to predict at creation time;
- negative and failed results can become useful later;
- successive experiments often duplicate enormous amounts of prior state;
- large directories may differ in only a few files;
- large individual files may differ in only a few regions;
- raw/intermediate scientific payload may be too large to keep resident on every workstation;
- researchers therefore tend to accumulate copies rather than confidently delete data.

GIWRI's storage/state architecture is matched to that problem:

- immutable content identities;
- Merkle-style directory/project states;
- structural sharing between descendants;
- later optional content-defined chunking/packing;
- logical identity independent of physical representation and location;
- immutable execution/provenance records;
- decentralized copy/branch/merge;
- authority-complete but payload-sparse replicas;
- explicit payload-retention obligations separate from logical Interment;
- later Archive/Hydrate and tiered storage without changing identity;
- Interment/tombstones rather than historical erasure;
- derived statistics that can be discarded/rebuilt;
- explicit Capture/Publish boundaries between mutable working files and immutable history.

> **Oblivion is not a lifecycle state.**

## The versioned unit is broader than source code

A software VCS primarily answers which source tree existed at a revision.

An experimental VCS needs to answer:

> **What exact state made this experiment possible, what happened when it ran, what did it produce, and how does all of that relate to later work?**

A GraphInstance may therefore bind together references to:

```text
workflow-definition revision
canonical elaborated graph
source/project state
input datasets/artifacts
resolved Activation inputs
effective configuration/treatment
runtime/executor/environment cohort
execution observations
successful outputs
retained failure/negative evidence
lineage relationships
Interment/resurrection history
payload-retention obligations
Capture/Publish boundary observations
```

Not every object has the same merge semantics. They nevertheless participate in one inspectable historical graph.

## Type-aware convergence

Calling GIWRI a VCS does **not** mean forcing every object through one generic text-merge algorithm.

Different authoritative domains converge differently:

```text
workflow definitions
    -> semantic branch/merge plus lineage reconciliation

execution observations
    -> stable-identity set union

source/project trees
    -> immutable snapshot ancestry and explicit merge computation

large/binary artifacts
    -> immutable identity and deduplicated storage; usually no semantic merge

Interment/tombstone history
    -> causal convergence plus explicit resurrection-conflict resolution

retention claims/releases
    -> identified additive obligations/releases; one release cannot erase unrelated claims

derived statistics/indexes
    -> disposable; rebuild from authoritative history
```

Physical residency and mere payload absence are not another replicated logical merge domain. They are store-local/operational state governed by storage policy.

This type-aware convergence model is a feature, not a failure of abstraction.

## Capture and Publish define the working-tree boundary

The ordinary mutable project root is a working projection, not GIWRI's authoritative project state.

GIWRI uses four distinct state-transition verbs:

- **Commit** — establish authoritative immutable GIWRI state/history;
- **Capture** — observe mutable filesystem state and commit it as immutable state;
- **Materialize** — reconstruct immutable state into a private Waking execution view;
- **Publish** — apply selected immutable state to an external mutable filesystem.

Capture may occur at Ritual start, before a preservation-first Publish, or as a standalone manual checkpoint without running any workflow.

Publish is likewise not limited to a final successful workflow result. A user or built-in Publish node may select a committed final result, intermediate branch, retained failure state, manually captured tree, or other historical immutable state.

> **Committing a result does not make it the working tree. Publishing a result does.**

This is especially important for long-running parallel experiments. A user may Capture `R0`, continue editing/Git operations in the live tree, allow GIWRI to produce many immutable descendants, and later choose whether/how to Publish one selected state.

### Preservation-first Publish

Publish is an explicit external effect.

Safe/create-only mode does not overwrite existing conflicting paths.

Merge mode captures the current mutable destination, computes a merge from preserved immutable operands, commits the merge result, and only then mutates the destination.

Force mode bypasses reconciliation but not preservation. Any managed mutable state GIWRI would overwrite/delete must become recoverable immutable GIWRI state before GIWRI makes it unreachable from the live root.

> **Force means “make this selected state win,” not “erase evidence that another state existed.”**

Entirely disjoint destination-only files may remain and become part of the next Capture. Stronger clean/prune authority is separate.

The normative rules live in [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md).

## Resurrection is not Publish, Archive, or Hydrate

GIWRI uses **Resurrection** in the Interment model for intentional reopening/continuation of logically interred history.

That meaning remains reserved.

Publish means immutable-to-external-mutable filesystem projection. Archive/Hydrate change physical payload placement. Resurrection means a causal historical decision about interred logical state.

Fetching an Interred payload does not Resurrect it. Resurrecting a logical target does not require that its payload immediately become locally resident.

## A project can be self-contained without Git

GIWRI should not require Git for its own definition, execution, artifact, project-state, or provenance histories.

If a GIWRI project is copied to a machine that has no `.git` directory, its history should still answer what definitions/project states were executed, which branches exist, what evidence was produced, how states descend/merge, and how replicas converge.

Git-controlled source may still be imported as an origin and Git commit identities should be retained where available.

> **Git may be an origin or interoperability layer. It is not GIWRI's historical authority.**

Whether users eventually stop using Git for some GIWRI-native projects is an ecosystem outcome rather than a requirement to clone Git's entire porcelain.

## Generic project-state history is required

Arbitrary project/source states need first-class historical ancestry rather than being anonymous CAS blobs.

At minimum the persisted model must represent:

- exact immutable project-tree identity;
- parent project state(s);
- branches created by concurrent edits;
- merge project states with multiple parents;
- source/project state pinned by each GraphInstance;
- Capture observations that introduce/advance external mutable state;
- Materialize/Publish selection of historical states;
- conflict reporting when generic merge cannot reconcile descendants;
- origin metadata for Git commits/external snapshots without making that origin authoritative.

The exact source-merge UX can remain open. The identity/history shape cannot.

## Large experimental data should exploit structural sharing aggressively

> **Logical history should grow with experiments; physical storage should grow mostly with novel information.**

Merkle directory trees deduplicate unchanged files/subtrees naturally. Whole-object content addressing deduplicates identical files regardless of path/run. For large incrementally changing files, content-defined chunking may later permit physical reuse below file granularity.

Compression, packing, chunk representation, tiering, and remote materialization are physical choices. They must not change semantic identity.

## Historical retention and physical storage are intentionally asymmetric

"Never erase experimental history" should not require every byte on every disk forever.

GIWRI distinguishes four questions:

- **logical lifecycle** — is a logical object/lineage live, interred, or unresolved?
- **payload retention** — must its bytes remain recoverable somewhere, and under what durability policy?
- **store residency** — does this particular machine/store want a local physical copy?
- **observed placement** — which stores currently have verified copies?

These dimensions are orthogonal.

A common scientific state should be:

```text
logical history:         complete and queryable on laptop
raw/intermediate payload retained: yes
local payload residency: no
archive placement:       NAS/S3 or other qualifying durable store(s)
```

The laptop remains authority-complete even though it is payload-sparse.

### Archive/Hydrate and Embalm/Exhume

The generic physical operations are:

- **Archive** — establish policy-satisfying durable non-local/archive placement;
- **Hydrate** — retrieve/verify archived payload into a physical store;
- **Evict** — remove this store's copy while preservation remains satisfied elsewhere;
- **Reclaim** — remove physical data no active preservation obligation requires this copy to satisfy.

GIWRI reserves **Embalm** as the user-facing archive-and-optionally-evict metaphor and **Exhume** as the user-facing Hydrate metaphor.

Conceptually:

```text
giwri embalm <logical-object>
giwri exhume <logical-object>
```

Exact CLI syntax is not frozen.

Embalm is preservation-first. If policy requires two qualifying durable copies and only one remote can be verified, if a provider is unreachable, or if integrity verification fails, the operation must fail **without evicting the local source payload**.

> **Cold bytes may leave the workstation without leaving the experiment.**

Normative semantics live in [`retention-residency-and-archive-semantics.md`](retention-residency-and-archive-semantics.md).

## Reanalysis should not require manual Exhume

Explicit Exhume is useful for inspection or prewarming, but a historical Ritual should be able to reference archived immutable input normally.

When execution reaches an Activation requiring archived `ContentDigest X`:

```text
resolved immutable input X
        |
storage layer finds qualifying provider
        |
Hydrate/verify X locally
        |
Materialize X into private execution view
        |
Waking starts
```

The Waking never sees raw storage-admin APIs or provider credentials.

This matters for long-lived scientific work. If a methodological error is discovered years later, the user should be able to correct a downstream Ritual step and run the revised workflow. Compatible upstream work may exact-reuse; only required archived inputs are retrieved; affected descendants recompute; the original flawed result remains historical evidence.

The system is useful because it preserves the relationship among workflow definition, exact data state, execution history, and later reanalysis—not merely because it stores blobs.

## Synchronization must not turn sparse storage into deletion

Authority/history synchronization and physical payload placement are separate.

A laptop can legitimately know that `X` is retained while keeping no local copy, and a NAS can legitimately hold the payload.

> **Absence is not a deletion event.**

History synchronization must not reason:

```text
"Laptop lacks X, therefore delete X from NAS"
```

and it must not force every authority replica to materialize every payload merely because another store has it.

Retention obligations may converge. Per-store residency generally remains local policy. Physical placement is operational evidence, not eternal logical truth.

## Experimental branching is first-class

The decentralized model naturally supports experimental development:

```text
                  shared state S
                 /      |       \
                /       |        \
          treatment A baseline treatment B
              |          |          |
           evidence   evidence    evidence
                \       |       /
                 \      |      /
                 converged history
                         |
                  comparative analysis
```

Branches need no central coordinator to remain meaningful. Definition ancestry, project state, treatments, inputs, and execution evidence identify cohorts after histories converge.

## Closed-loop self-improvement is a composition test, not the core product

GIWRI's architecture may eventually support:

```text
Capture current GIWRI source + Rituals
        ↓
GIWRI executes development experiments
        ↓
candidate immutable source/workflow descendants
        ↓
independent tests/evaluators/Necro treatments
        ↓
retained evidence + comparative analysis
        ↓
explicit selection / optional Vigil
        ↓
Publish selected committed descendant
        ↓
new mutable working projection
        ↺
```

The same system can therefore version its source/workflows, run experiments over both, retain failures, compare descendants, and explicitly Publish an accepted descendant.

That is a compelling late self-hosting specimen because it tests composition across execution, provenance, workflow lineage, project-state history, state transitions, effects, and experimental evaluation.

It must not become a requirement that GIWRI core autonomously redesign/evaluate/promote itself.

The boundaries remain:

- **execution kernel** executes pinned graphs and records facts;
- **history/storage** preserves versions/evidence/ancestry;
- **analytics/research tooling** derives comparisons/recommendations;
- **Necro Engineering workflows** may generate/ablate/reconstruct/score candidates using ordinary GIWRI primitives;
- **selection policy** determines which immutable candidate is desired;
- **Publish authority** explicitly determines whether selected state modifies an external working projection.

A recommendation is not a mutation of history, and a statistically favored candidate does not acquire filesystem authority merely by scoring well.

> **Self-hosting should prove the substrate, not define the substrate.**

## Scope guard

GIWRI should resist turning "experimental VCS" into an obligation to reproduce every mature source-control feature before the workflow engine exists.

Immediate structural requirements are:

1. immutable portable identities and ancestry;
2. content-addressed structural sharing;
3. branch-safe authoring;
4. type-appropriate convergence;
5. exact immutable-value execution/dataflow pinning;
6. idempotent evidence merge;
7. permanent minimum tombstone/history metadata;
8. Capture/Publish mutable-boundary semantics;
9. separation of logical lifecycle, payload retention, residency, and placement;
10. eventual scalable/tiered storage for large duplicated artifacts.

Line-oriented source merge, blame UX, hosted review, patch email workflows, and the rest of the source-control ecosystem may remain delegated to Git where useful.

Likewise remote Archive/Hydrate implementation, automatic workflow search, autonomous code modification, evaluator construction, candidate selection, continuous self-improvement, hosted synchronization, and automated Publish policy are not prerequisites for core GIWRI.

The useful product claim remains:

> **A GIWRI experiment should not need an external VCS in order to remember itself.**
