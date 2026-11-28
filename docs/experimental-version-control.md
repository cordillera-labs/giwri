# GIWRI as version control for experimental workflows and state

GIWRI's execution, storage, lineage, and replication requirements are converging on a broader product shape than an ordinary workflow runner with a cache.

> **GIWRI is becoming a version-control system for experimental workflows and their evidence.**

This does not mean GIWRI must reimplement every feature of Git or make replacing Git for ordinary software development a product goal. It means a GIWRI project should be self-sufficient as the authoritative history of an experiment: workflow definitions, source/input states, execution instances, results, failures, provenance, project-state ancestry, named selection lineages, Interments, retention obligations, and later analytical interpretations can all be related through one durable decentralized history.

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
- explicit project-state ancestry;
- named maintained state lineages only where selection matters;
- later optional content-defined chunking/packing;
- logical identity independent of physical representation and location;
- immutable execution/provenance records;
- decentralized copy/branch/merge;
- authority-complete but payload-sparse replicas;
- explicit payload-retention obligations separate from named-lineage Interment;
- later Archive/Hydrate and tiered storage without changing identity;
- derived statistics that can be discarded/rebuilt;
- explicit Capture/Publish boundaries between mutable working files and immutable history.

> **Oblivion is not a lifecycle state.**

## The versioned unit is broader than source code

A software VCS primarily answers which source tree existed at a revision.

An experimental VCS needs to answer:

> **What exact state made this experiment possible, what happened when it ran, what did it produce, what was selected to continue, and how does all of that relate to later work?**

A GraphInstance may therefore bind together references to:

```text
workflow-definition revision
normalized definition identity
source/project state
input datasets/artifacts
resolved Activation inputs
effective configuration/treatment
runtime/executor/environment cohort
execution observations
successful outputs
retained failure/negative evidence
project-state ancestry
nearest named lineage anchors
Promotion/selection events
Interment/resurrection history for maintained lineages
payload-retention obligations
Capture/Publish boundary observations
```

Not every object has the same merge semantics. They nevertheless participate in one inspectable historical graph.

## Selection, not integration, is the dominant experimental operation

Conventional source-control workflows commonly assume that useful independent changes will ultimately be integrated into one maintained branch:

```text
main
 |
 +-- feature A --\
 +-- feature B ---+--> integrated main
 +-- feature C --/
```

Version-control systems can represent permanent divergence, but their common workflow model and porcelain are integration-oriented.

Experimental and agentic workflows often have a different design center:

```text
accepted state
 |
 +-- experiment A -> no continuation
 +-- experiment B -> no continuation
 +-- experiment C -> SELECTED -> next accepted state
 +-- experiment D -> failed but retained
 +-- experiment E -> no continuation
```

The expected fate of most experimental descendants is **not** to merge back together.

They exist to create variation. Evaluation and policy select one or a small number of descendants to continue. The rest remain evidence.

> **Source-control workflows are commonly integration-oriented. GIWRI experimental history is selection-oriented.**

This is the central philosophical distinction between an ordinary branch-oriented VCS and GIWRI's project-state history.

## Project-state ancestry is the experimental phylogeny

Recorded project states form immutable ancestry:

```text
R0
├── R1
│   └── R4
├── R2
└── R3
    ├── R5
    └── R6
```

Explicit merge/reconciliation may create multiple-parent descendants:

```text
R4 ----\
        M
R6 ----/
```

This makes the useful conceptual model closer to a phylogeny or genealogy than to a list of temporary branches waiting to be merged.

Named maintained project-state lineages are sparse accepted paths through a much larger historical population.

For example:

```text
analysis/main @ R0
        |
        +-- R1 -> R4        no continuation
        +-- R2              no continuation
        +-- R3 -> R5 -> R7  SELECTED
                           |
                     Promote R7
                           |
                    analysis/main @ R7
```

The unnamed sister clades remain part of the experiment's historical record.

The biological analogy remains coherent even with multiple-parent ancestry: recombination, hybridization, introgression, and horizontal transfer all produce reticulate ancestry rather than a strict tree.

The persisted schema does not need biological terminology; the topology is the important part.

Normative state-lineage semantics live in [`project-state-lineage-and-selection.md`](project-state-lineage-and-selection.md).

## Promotion records explicit selection

GIWRI distinguishes three acts that ordinary systems often blur:

```text
Record
    -> this immutable state/evidence exists

Promotion / Advance
    -> this selected immutable state continues named lineage L

Publish
    -> this immutable state is projected into an external mutable filesystem
```

> **Historical existence is not lineage membership. Successful execution is not promotion. Promotion is explicit selection.**

A workflow may generate tens of thousands of candidates and promote none or exactly one.

A high evaluator score, successful Waking, or last completion time is not enough to infer acceptance. A selection policy may recommend a candidate, but authoritative selection is a durable Promotion event.

This also means failed/rejected work stays in the correct genealogy without accidentally joining future maintained lineages.

## Named anchors give every anonymous experiment context

An unnamed descendant can inherit meaningful genealogical context from the nearest promoted states in its ancestry.

Conceptually:

```text
nearest_named_anchors(R928)
    = { analysis/main @ R801 }
```

After multi-parent recombination/merge the result may contain multiple anchors.

This gives humans and agents a powerful answer to:

> **Which explicitly accepted state did this experiment most recently descend from?**

It avoids needing a branch name for every candidate while still making ancestry legible.

## Extinct branches are the fossil record

A historical clade with no continuation into an active named project-state lineage is **extinct** in derived/UI terminology.

No special deletion or Interment event is required.

Its historical states may still be:

- locally resident;
- archived remotely;
- retained as failure evidence;
- physically reclaimed while irreducible provenance remains.

Thus extinction/genealogy is orthogonal to storage retention.

**Fossil record** is useful user-facing/lore language for the preserved ancestry of experiments that were tried but not selected to continue.

> **GIWRI preserves the population; Promotion records selection.**

> **The extinct branches are not garbage. They are the fossil record of the experiment.**

## Type-aware convergence

Calling GIWRI a VCS does **not** mean forcing every object through one generic text-merge algorithm.

Different authoritative domains converge differently:

```text
workflow definitions
    -> semantic branch/merge plus lineage reconciliation

execution observations
    -> stable-identity set union

project states
    -> immutable ancestry and explicit merge/reconciliation computation

named project-state lineages
    -> immutable Promotion/Interment history; concurrent heads preserved

large/binary artifacts
    -> immutable identity and deduplicated storage; usually no semantic merge

retention claims/releases
    -> identified additive obligations/releases; one release cannot erase unrelated claims

derived statistics/indexes
    -> disposable; rebuild from authoritative history
```

Physical residency and mere payload absence are not another replicated logical merge domain. They are store-local/operational state governed by storage policy.

This type-aware convergence model is a feature, not a failure of abstraction.

## Capture, Promotion, and Publish define different boundaries

The ordinary mutable project root is a working projection, not GIWRI's authoritative project state.

GIWRI uses distinct operations:

- **Preserve** — make immutable semantic values durably available;
- **Record** — establish authoritative historical facts/references;
- **Capture** — observe mutable filesystem state, preserve it as immutable content, and record the Capture observation;
- **Promotion / Advance** — select immutable state as the next accepted anchor of a named project-state lineage;
- **Materialize** — reconstruct immutable state into a private Waking execution view;
- **Publish** — apply selected immutable state to an external mutable filesystem.

A user may Promote without Publish:

```text
Promote R17 -> analysis/main
```

which changes authoritative lineage history but does not touch the working tree.

A user may Publish without Promotion:

```text
Publish R23 -> ./debug-reproduction
```

which materializes historical state externally without declaring it accepted lineage.

> **Recording a result does not select it. Promoting it selects it. Publishing it changes a mutable external projection.**

### Preservation-first Publish

Publish remains an explicit external effect.

Safe/create-only mode does not overwrite existing conflicting paths.

Merge mode captures the current mutable destination, computes a merge from preserved immutable operands, records the merge result, and only then mutates the destination.

Force mode bypasses reconciliation but not preservation. Any managed mutable state GIWRI would overwrite/delete must become recoverable immutable GIWRI state before GIWRI makes it unreachable from the live root.

> **Force means “make this selected state win,” not “erase evidence that another state existed.”**

The normative filesystem-transition rules live in [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md).

## Interment is a named-lineage lifecycle operation

Interment does not assign a live/dead state to every immutable project snapshot.

For project state, it means deliberately retiring a maintained named lineage such as `analysis/old-method`.

Historical states and unnamed experimental clades remain immutable ancestry.

This makes decentralized resurrection ambiguity concrete: one replica may Inter a named lineage while another, unaware of that event, concurrently Promotes a new descendant to the same lineage.

That disagreement requires explicit causal reconciliation.

See [`interment-resurrection-convergence.md`](interment-resurrection-convergence.md).

## A project can be self-contained without Git

GIWRI should not require Git for its own definition, execution, artifact, project-state, lineage-selection, or provenance histories.

If a GIWRI project is copied to a machine that has no `.git` directory, its history should still answer what definitions/project states were executed, which ancestry exists, which states were selected to continue named lineages, what evidence was produced, and how replicas converge.

Git-controlled source may still be imported as an origin and Git revision identities should be retained where available.

> **Git may be an origin or interoperability layer. It is not GIWRI's historical authority.**

## Generic project-state history is required

At minimum the persisted model must represent:

- exact immutable project-tree identity;
- parent project state(s);
- concurrent descendants;
- merge states with multiple parents;
- source/project state pinned by each GraphInstance;
- stable named project-state lineage identity;
- immutable Promotion/Advance events;
- concurrent lineage heads rather than last-writer-wins pointers;
- ancestry from unnamed states to nearest promoted anchor(s);
- Interment/Resurrection against maintained named lineages;
- Capture observations introducing external mutable state;
- independent Materialize/Publish selection of historical states;
- conflict reporting when generic merge cannot reconcile descendants;
- origin metadata for Git revisions/external snapshots without making that origin authoritative.

The exact source-merge UX can remain open. The identity/history shape cannot.

## Large experimental data should exploit structural sharing aggressively

> **Logical history should grow with experiments; physical storage should grow mostly with novel information.**

Merkle directory trees deduplicate unchanged files/subtrees naturally. Whole-object content addressing deduplicates identical files regardless of path/run. For large incrementally changing files, content-defined chunking may later permit physical reuse below file granularity.

Compression, packing, chunk representation, tiering, and remote materialization are physical choices. They must not change semantic identity or ancestry.

## Historical retention and physical storage are intentionally asymmetric

"Never erase experimental history" should not require every byte on every disk forever.

GIWRI distinguishes:

- **project-state genealogy** — immutable ancestry and named lineage selection;
- **payload retention** — must bytes remain recoverable somewhere, and under what durability policy?;
- **store residency** — does this particular machine/store want a physical copy?;
- **observed placement** — which stores currently have verified copies?

A common scientific state is:

```text
history/ancestry:        complete and queryable on laptop
raw payload retained:    yes
local payload residency: no
archive placement:       qualifying durable store(s)
```

The laptop remains authority-complete even though it is payload-sparse.

### Archive/Hydrate and Embalm/Exhume

The generic physical operations are:

- **Archive** — establish policy-satisfying durable non-local/archive placement;
- **Hydrate** — retrieve/verify archived payload into a physical store;
- **Evict** — remove this store's copy while preservation remains satisfied elsewhere;
- **Reclaim** — remove physical data no active preservation obligation requires this copy to satisfy.

GIWRI reserves **Embalm** as the user-facing archive-and-optionally-evict metaphor and **Exhume** as the user-facing Hydrate metaphor.

Embalm is preservation-first. If required remote durability cannot be proven, the operation must fail without evicting the local source payload.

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

This matters for long-lived scientific work. If a methodological error is discovered years later, the user should be able to correct a downstream Ritual step and run the revised workflow. Compatible upstream work may exact-reuse; only required archived inputs are retrieved; affected descendants recompute; the original flawed result remains historical evidence.

## Synchronization must not turn sparse storage into deletion

Authority/history synchronization and physical payload placement are separate.

> **Absence is not a deletion event.**

Retention obligations may converge. Per-store residency generally remains local policy. Physical placement is operational evidence, not eternal logical truth.

## Experimental branching is first-class

The decentralized model naturally supports populations of experiments:

```text
                  promoted anchor S
                 /   /   |   \   \
                /   /    |    \   \
               A   B     C     D   E
                   |           |
                evidence    evidence
                    \         /
                 comparative analysis
                        |
                    select C
                        |
                   Promotion
                        |
                 next named anchor
```

Branches need no central coordinator to remain meaningful. Definition ancestry, project-state ancestry, named anchors, treatments, inputs, and execution evidence identify cohorts after histories converge.

The unselected branches remain empirical evidence rather than being treated as temporary garbage merely because they did not survive selection.

## Closed-loop self-improvement is a composition test, not the core product

GIWRI's architecture may eventually support:

```text
Capture current source + Rituals
        ↓
GIWRI executes development experiments
        ↓
candidate immutable descendants
        ↓
tests/evaluators/Necro treatments
        ↓
retained evidence + comparative analysis
        ↓
explicit selection / optional Vigil
        ↓
Promotion of accepted descendant
        ↓
optional Publish to mutable working tree
        ↺
```

The boundaries remain:

- **execution kernel** executes pinned graphs and records facts;
- **history/storage** preserves versions/evidence/ancestry;
- **analytics/research tooling** derives comparisons/recommendations;
- **selection policy** recommends which immutable candidate is desired;
- **Promotion authority** records accepted continuation of a named lineage;
- **Publish authority** determines whether selected immutable state modifies an external working projection.

A statistically favored candidate does not acquire Promotion or filesystem authority merely by scoring well.

> **Self-hosting should prove the substrate, not define the substrate.**

## Scope guard

Immediate structural requirements are:

1. immutable portable identities and ancestry;
2. content-addressed structural sharing;
3. selection-oriented named project-state lineages;
4. immutable Promotion/Advance events and concurrent lineage-head preservation;
5. type-appropriate convergence;
6. exact immutable-value execution/dataflow pinning;
7. idempotent evidence merge;
8. Capture/Promotion/Publish boundary separation;
9. Interment scoped to maintained named lineages;
10. separation of genealogy, payload retention, residency, and placement;
11. eventual scalable/tiered storage for large duplicated artifacts.

Line-oriented source merge, blame UX, hosted review, patch email workflows, and the rest of the source-control ecosystem may remain delegated to Git where useful.

Likewise remote Archive/Hydrate implementation, automatic workflow search, autonomous code modification, evaluator construction, candidate selection, continuous self-improvement, hosted synchronization, and automated Promotion/Publish policy are not prerequisites for core GIWRI.

The useful product claim remains:

> **A GIWRI experiment should not need an external VCS in order to remember itself.**
