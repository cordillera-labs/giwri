# GIWRI as version control for experimental workflows and state

GIWRI's execution, storage, lineage, and replication requirements are converging on a broader product shape than an ordinary workflow runner with a cache.

> **GIWRI is becoming a version-control system for experimental workflows and their evidence.**

This does not mean GIWRI must reimplement every feature of Git or make replacing Git for ordinary software development a product goal. It means a GIWRI project should be self-sufficient as the authoritative history of an experiment: workflow definitions, source/input states, execution instances, results, failures, provenance, lineage, Interments, and later analytical interpretations can all be related through one durable decentralized history.

Git remains useful prior art and may remain an excellent interoperability layer for source code. But GIWRI's own historical correctness should not depend on an external Git repository continuing to exist.

## The experimental-data problem

Experimental work has an awkward storage profile:

- results are often expensive or impossible to reproduce exactly;
- future relevance is difficult to predict at creation time;
- negative and failed results can become useful later;
- successive experiments often duplicate enormous amounts of prior state;
- large directories may differ in only a few files;
- large individual files may differ in only a few regions;
- researchers therefore tend to accumulate copies rather than confidently delete data.

Conventional source control handles small evolving text trees extremely well, but it is a poor complete model for "retain a giant heavily duplicated experimental history indefinitely because we do not yet know which parts will matter."

GIWRI already needs the ingredients of a storage model better matched to that problem:

- immutable content identities;
- Merkle-style directory/project states;
- structural sharing between descendants;
- later content-defined chunking for large objects;
- logical identity independent of physical representation;
- immutable execution/provenance records;
- decentralized copy/branch/merge;
- sparse/lazy physical materialization as an optimization;
- Interment/tombstones instead of pretending historical existence can be erased;
- derived statistics that can be discarded and rebuilt from retained evidence.

The goal is therefore not simply to keep more files. It is to make keeping historical experimental state cheap enough, structured enough, and deduplicated enough that destructive cleanup is rarely necessary.

> **Oblivion is not a lifecycle state.**

## The versioned unit is broader than source code

A software VCS primarily answers which source tree existed at a revision.

An experimental VCS needs to answer a broader question:

> **What exact state made this experiment possible, what happened when it ran, what did it produce, and how does all of that relate to later work?**

A graph instance may therefore bind together references to:

```text
workflow-definition revision
canonical elaborated graph
source/project state
input datasets/artifacts
effective configuration and treatment
runtime/executor/environment cohort
execution observations
successful outputs
retained failure/negative evidence
lineage relationships
Interment/resurrection history
```

Not every one of these objects has the same merge semantics. They should nevertheless participate in one inspectable historical graph.

## Type-aware convergence

Calling GIWRI a VCS does **not** mean forcing every object through one generic text-merge algorithm.

Different authoritative domains converge differently:

```text
workflow definitions
    -> semantic branch/merge plus lineage reconciliation

execution observations
    -> stable-identity set union

source/project trees
    -> snapshot/tree history and ordinary three-way merge where meaningful

large/binary artifacts
    -> immutable identity and deduplicated storage; usually no semantic merge

Interment/tombstone history
    -> causal convergence plus explicit resurrection-conflict resolution

derived statistics/indexes
    -> disposable; rebuild from authoritative history
```

This type-aware merge model is a feature, not a failure of abstraction. Experimental history contains different kinds of truth.

## A project can be self-contained without Git

GIWRI should not require Git for its own definition, execution, artifact, or provenance histories.

If a GIWRI project is copied to a machine that has no `.git` directory, the GIWRI history should still be capable of answering what definitions and project states were executed, which branches exist, what evidence was produced, and how replicas converge.

Git-controlled source may still be imported as an origin and Git commit identities should be retained where available. The distinction is:

> **Git may be an origin or interoperability layer. It is not GIWRI's historical authority.**

Whether users eventually choose to stop using Git for some GIWRI-native projects is an interface/ecosystem outcome rather than a requirement to clone Git's entire porcelain.

## Generic project-state history is required if Git independence is real

There is an important design consequence.

GIWRI already has strong semantics for workflow-definition history and immutable execution evidence. If a project should truly remain usable without an external source VCS, then arbitrary project/source states also need first-class historical ancestry rather than being anonymous CAS blobs.

At minimum the persisted model must be able to represent:

- exact immutable project-tree identity;
- parent project state(s);
- branches created by concurrent edits;
- merge project states with multiple parents;
- the source/project state pinned by each graph instance;
- checkout/materialization of a selected historical state;
- conflict reporting when generic tree/file merge cannot reconcile descendants automatically;
- origin metadata for imported Git commits or other external snapshots without making that origin authoritative.

The exact authoring/merge UX can remain open. The identity/history shape cannot be postponed indefinitely if "no Git required" becomes part of the product promise.

## Large experimental data should exploit structural sharing aggressively

The storage objective is not that every historical run retains a physically independent copy of every result.

A useful expectation is:

> **Logical history should grow with experiments; physical storage should grow mostly with novel information.**

Merkle directory trees deduplicate unchanged files and subtrees naturally. Whole-object content addressing deduplicates identical files regardless of path or run. For very large files whose contents evolve incrementally, content-defined chunking can later allow physical reuse below file granularity.

Compression, chunk representation, packing, tiering, and remote materialization are physical choices. They must not change historical semantic identity.

This is especially important for experiments because retention decisions are made under uncertainty. A good system should let a researcher retain broad historical possibility without paying the full cost of naïve directory copies.

## Historical retention and physical storage are intentionally asymmetric

"Never delete experimental history" should not require "keep every byte on every disk forever."

GIWRI distinguishes:

- **authoritative historical fact** — identities, ancestry, execution evidence, Interments, and tombstones needed to interpret/converge history;
- **retained payload** — artifact bytes that policy says remain worth preserving somewhere;
- **local materialization** — bytes currently present on this replica;
- **derived state** — indexes/statistics/caches that can be regenerated.

Physical eviction, archival tiers, sparse replicas, and recomputable artifacts may reduce local storage without making the past cease to exist.

The irreducible tombstone rule remains:

> **GIWRI may forget the body. It must not forget the grave.**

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

The branches do not need a central coordinator to remain meaningful. Definition ancestry, project state, treatments, inputs, and execution evidence identify the cohorts after histories converge.

That makes version control part of the empirical method rather than merely a way to store the workflow file.

## Closed-loop self-improvement is a composition test, not the core product

GIWRI's architecture may eventually make an unusually complete self-hosting research loop possible:

```text
current GIWRI source + Rituals
        ↓
GIWRI executes development experiments
        ↓
candidate source/workflow descendants
        ↓
independent tests/evaluators/Necro treatments
        ↓
retained evidence + comparative analysis
        ↓
explicit promotion of an accepted descendant
        ↓
new source/workflow state
        ↺
```

The same system could therefore version its source and workflows, run experiments over both, retain failures, compare descendants, and use accepted descendants as the basis for later experiments.

That is a compelling **late self-hosting specimen** because it tests whether the architecture composes cleanly across execution, provenance, workflow lineage, project-state history, and experimental evaluation.

It must not become a requirement that GIWRI core autonomously redesign, evaluate, or promote itself.

The boundaries remain:

- the **execution kernel** executes pinned graphs and records facts;
- **history/storage** preserves versions, evidence, ancestry, and mergeable state;
- **analytics/research tooling** derives comparisons and recommendations;
- **Necro Engineering workflows** may generate, ablate, reconstruct, score, and compare candidate descendants using ordinary GIWRI primitives;
- **promotion policy** determines whether a candidate becomes a new selected project/workflow head and remains explicit authority, potentially including a Vigil/human gate.

A recommendation is not a mutation of history, and a statistically favored candidate does not acquire authority merely by scoring well.

> **Self-hosting should prove the substrate, not define the substrate.**

The architecture should permit the loop without requiring every layer of the loop to ship before GIWRI is useful.

## Scope guard

GIWRI should resist turning "experimental VCS" into an obligation to reproduce every mature source-control feature before the workflow engine exists.

The immediate requirements are structural:

1. immutable portable identities and ancestry;
2. content-addressed structural sharing;
3. branch-safe authoring;
4. type-appropriate convergence;
5. exact execution pinning;
6. idempotent evidence merge;
7. permanent minimum tombstone/history metadata;
8. eventual scalable storage for large duplicated experimental artifacts.

Line-oriented source merge algorithms, blame UX, hosted code review, patch email workflows, and the rest of the software-VCS ecosystem can remain delegated to Git where useful.

Likewise, automatic workflow search, autonomous code modification, evaluator construction, candidate selection, continuous self-improvement, hosted synchronization, and automated promotion are **not prerequisites for the core engine or V1**. They are higher-level workflows and research programs that may eventually use the substrate.

The useful product claim is narrower and stronger:

> **A GIWRI experiment should not need an external VCS in order to remember itself.**
