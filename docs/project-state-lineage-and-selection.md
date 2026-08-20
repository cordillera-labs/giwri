# Project-state lineage, selection, and experimental ancestry

**Status:** normative architecture companion for project-state history and selection  
**Scope:** immutable project-state ancestry, named maintained lineages, Promotion/Advance, ancestry queries, selection-oriented branching, concurrent lineage heads, merge/recombination, extinction/fossil terminology, and the interaction with Publish, Interment, and retention  
**Non-goals:** freezing exact CLI syntax, requiring every experiment to belong to a named lineage, replacing Git for ordinary source-control workflows, or assigning lifecycle state to every immutable CAS object

GIWRI's project-state history is not designed around the assumption that most useful branches will eventually merge back into one privileged main branch.

Experimental and agentic workflows commonly follow a different pattern:

```text
accepted state
     |
     +-- candidate A -> rejected / no continuation
     +-- candidate B -> rejected / no continuation
     +-- candidate C -> selected
     +-- candidate D -> failed but retained as evidence
     +-- candidate E -> interesting but not continued
                          |
                       selected
                          |
                    new accepted state
```

The dominant operation is often **selection**, not integration.

GIWRI therefore treats immutable project states as an ancestry graph and adds explicit **named project-state lineages** only where a user or higher-level policy wants to maintain a durable accepted line through that graph.

The central laws are:

> **Commit says that a state or observation exists. Promotion says that a selected state advances a named maintained lineage. Publish says that selected immutable state is projected into an external mutable filesystem. None implies another.**

> **Historical existence is not lineage membership. Successful execution is not promotion. Promotion is explicit selection.**

> **Most experimental branches may remain unnamed forever. Their ancestry is still meaningful.**

> **Named lineages are sparse semantic anchors over a much larger immutable experimental ancestry graph.**

---

## 1. Immutable project states form ancestry, not a global current tree

GIWRI already defines immutable project/source states and explicitly rejects a global mutable "latest project tree" inside execution.

A committed project-state result may have one or more immutable parent states:

```text
R0
├── R1
├── R2
│   └── R4
└── R3
    ├── R5
    └── R6
```

A merge/reconciliation computation may produce a state with multiple parents:

```text
R4 ----\
        M
R6 ----/
```

This ancestry exists whether or not any state is ever named, selected, published, or retained physically forever.

An immutable state therefore does **not** acquire a generic `LIVE`/`INTERRED` bit merely because it exists in CAS/history.

It is historical state.

---

## 2. Named project-state lineages are explicit maintained concepts

A **named project-state lineage** identifies an intentionally maintained evolutionary line through immutable project-state ancestry.

Examples might eventually include names such as:

```text
analysis/main
implementation/main
dataset/curated
model/baseline
experiment/accepted
```

Exact naming rules and CLI syntax remain open.

A named lineage is **not** automatically created for every GraphInstance, Activation, candidate, branch, or successful output.

Most workflow outputs should remain ordinary unnamed immutable descendants unless a user or explicit selection policy promotes one.

This keeps massive agentic fan-out cheap semantically:

```text
named accepted anchor R0
          |
   10,000 descendants
          |
   one state selected
          |
   next named anchor
```

There is no requirement to create 10,000 branch names.

---

## 3. Promotion / Advance is the selection event

GIWRI reserves the conceptual operation **Promotion** (or **Advance** at the record/API level if that proves clearer) for selecting an immutable state as the next maintained anchor of a named project-state lineage.

Conceptually:

```text
Promote R17 -> analysis/main
```

means:

> `R17` is intentionally selected as an accepted continuation/anchor for the named lineage `analysis/main`.

Promotion does not imply that `R17` is written into the mutable project root.

Promotion does not imply that all sibling branches are deleted, Interred, reclaimed, or unimportant.

Promotion does not mean that `R17` was merely the latest state to finish or the highest-scoring state according to an evaluator.

An evaluator or policy may recommend a state. **Selection authority must still create an explicit Promotion event.**

The separation is:

```text
Commit
    -> this state/evidence exists

Promotion / Advance
    -> this selected state continues named lineage L

Publish
    -> place selected immutable state into external mutable filesystem
```

---

## 4. Named anchors give unnamed descendants inherited context

Because immutable states preserve parent ancestry, every unnamed descendant can be related to the nearest named promoted anchors in its causal ancestry.

For a simple single-parent branch:

```text
analysis/main @ R0
        |
        +-- R1
        |   └-- R4
        |
        +-- R2
        |
        └-- R3
            └-- R5
                └-- R7
```

queries can derive:

```text
nearest_named_anchors(R4)
    = { analysis/main @ R0 }

nearest_named_anchors(R7)
    = { analysis/main @ R0 }
```

If `R7` is promoted:

```text
Promote R7 -> analysis/main
```

then future descendants of `R7` inherit `analysis/main @ R7` as their nearest named anchor.

This yields an important agent/user-facing interpretation:

> **For any anonymous experimental state, GIWRI can explain which explicitly accepted state(s) it most recently descended from.**

That is useful context even when the candidate itself never receives a name.

---

## 5. The ancestry graph is phylogenetic/reticulate rather than branch-and-merge-centric

The strongest conceptual analogy is an experimental phylogeny.

A named promoted state is an accepted lineage anchor. Parallel work creates variation. Selection promotes one or more descendants. Unselected descendants remain historical clades.

This differs in design center from common source-control practice:

```text
integration-oriented VCS workflow

main
 |
 +-- feature A --\
 +-- feature B ---+--> integrated main
 +-- feature C --/
```

versus:

```text
selection-oriented experimental workflow

accepted state
 |
 +-- experiment A -> no continuation
 +-- experiment B -> no continuation
 +-- experiment C -> SELECTED -> next accepted state
 +-- experiment D -> no continuation
 +-- experiment E -> no continuation
```

Version-control systems can technically represent long-lived divergent branches, but their common model and porcelain are optimized around integrating useful parallel edits.

GIWRI is optimized around **preserving variation, evaluating it, selecting descendants, and retaining the rest as evidence**.

> **Source-control workflows are commonly integration-oriented. GIWRI experimental history is selection-oriented.**

This distinction is especially important for agentic fan-out, optimization, scientific parameter exploration, rendering/search workflows, and other cases where merging every successful candidate would be nonsensical.

---

## 6. Multiple-parent ancestry is coherent

Project-state ancestry is a DAG, not necessarily a strict tree.

Explicit merge/reconciliation may combine states:

```text
analysis/main @ A
       |
      A1 ----\
              M
      B1 ----/
       |
method/x @ B
```

`M` has ancestry from both named lineages.

Therefore the rigorous ancestry query is not always a single `last_named_ancestor`.

Conceptually:

```text
nearest_named_anchors(M)
    = {
        analysis/main @ A,
        method/x @ B
      }
```

The phylogenetic analogy remains useful because biological ancestry also admits reticulation through recombination, hybridization, introgression, and horizontal transfer.

GIWRI does not need biological terminology in persisted schema; the point is that multiple-parent ancestry is not an exception that breaks the model.

---

## 7. Named lineage state is derived from immutable lineage events

A named lineage must not be one mutable last-writer-wins database pointer.

Its accepted anchors should be represented through immutable events/relationships sufficient to preserve decentralized concurrency.

Conceptually:

```text
Lineage L17 = analysis/main

Promotion P1
    lineage = L17
    target = R0
    observed lineage frontier = root

Promotion P2
    lineage = L17
    target = R7
    observed lineage frontier = P1
```

The current resolved anchor/head is derived from the event history.

Two disconnected replicas may concurrently promote descendants from the same observed frontier:

```text
             R7
            /  \
          R8    R9
```

After history convergence the named lineage has multiple concurrent candidate heads rather than silently selecting whichever write arrived last.

Conceptually:

```text
lineage L17
    status = DIVERGED
    heads = {R8, R9}
```

Explicit merge/selection/reconciliation may later create a new Promotion event resolving the lineage.

The exact persisted record names remain a schema decision. The concurrency property does not.

---

## 8. Failure and rejection remain genealogy without becoming maintained lineage

GIWRI intentionally preserves failed, rejected, negative, and alternate work when retention policy says the evidence is useful.

For example:

```text
R100 accepted candidate
R101 rejected candidate
R102 retained crash/failure state
R103 accepted candidate
R104 evaluator-negative candidate
```

All may exist in immutable project/evidence ancestry.

Only an explicit Promotion such as:

```text
Promote R103 -> implementation/main
```

makes `R103` a maintained lineage anchor.

This gives three independent facts:

```text
historical existence != success
success              != promotion
promotion            != Publish
```

A failed experimental branch can therefore remain richly queryable without contaminating future accepted lineage.

---

## 9. Extinction and the fossil record are derived concepts

A historical clade is **extinct** when no currently active named project-state lineage continues through it.

Example:

```text
            A  [named anchor]
           / \
          B   C
         /     \
        D       E
                |
                F  [later promoted]
```

The `B -> D` branch remains historical but has no active named lineage descendant.

No `ExtinctEvent` is required merely for this state. Extinction can be derived from the named-lineage topology.

Likewise **fossil** / **fossil record** are useful UI/lore terms for preserved historical branches that no longer continue into active maintained lineages.

They should not become another physical-retention state.

A fossil branch may independently be:

```text
payload resident locally
payload archived remotely
payload reclaimed while irreducible history remains
```

Genealogy and physical storage remain orthogonal.

---

## 10. Interment applies to maintained named lineages, not arbitrary immutable states

The project-state lineage model gives Interment a precise target.

Conceptually:

```text
Inter analysis/old-method
```

means:

> Intentionally retire the maintained named project-state lineage `analysis/old-method`.

The immutable states that constitute its history remain historical facts.

Interment does not apply a generic live/dead property to every committed `TreeDigest`, retained failure state, or anonymous experimental descendant.

This corrects an overly broad earlier framing in which arbitrary exact immutable project states could themselves be Interment targets.

For project-state lifecycle semantics:

> **Interment retires maintained named lineages. Immutable historical states remain history.**

Other future named logical entities may have their own explicitly defined lifecycle if they possess an objective maintained-service meaning, but no generic CAS-object Interment is implied.

---

## 11. Interment/concurrent Promotion creates a real resurrection ambiguity

Named lineages also make the decentralized Resurrection conflict coherent.

Suppose two replicas agree on:

```text
analysis/main -> R7
```

then disconnect.

Replica A creates:

```text
Interment T
    lineage = analysis/main
    observed frontier = R7/P7
```

Replica B, unaware of `T`, creates:

```text
Promotion P9
    lineage = analysis/main
    target = R9
    observed frontier = R7/P7
```

When history converges:

```text
                  analysis/main @ R7
                         / \
                        /   \
              Interment T   Promotion P9 -> R9
                        \   /
                         \ /
                 resurrection ambiguity
```

This is a genuine disagreement over a maintained logical lineage.

It is materially different from an arbitrary historical `ContentDigest` being reused after someone called it dead.

Resolution must be explicit and additive:

- remain Interred;
- Resurrect/continue at a selected descendant;
- split into distinct named lineages;
- remain unresolved.

---

## 12. Promotion and Publish are deliberately separate

A named lineage is authoritative GIWRI project-history state.

The mutable project root is an external working projection.

Therefore:

```text
Promote R17 -> analysis/main
```

may occur without touching the project root.

And:

```text
Publish analysis/main -> ./project
```

conceptually resolves the selected lineage anchor to immutable state and then performs the ordinary explicit Publish effect.

Likewise a user may Publish an unnamed historical state without promoting it:

```text
Publish R23 -> ./debug-reproduction
```

This separation supports inspection/recovery without asserting acceptance.

---

## 13. Promotion and retention are deliberately separate

Promotion establishes accepted lineage, not permanent physical retention policy.

An active named lineage may create an **implicit liveness-derived retention root** sufficient to preserve the state/payload required to continue or reproduce its maintained anchor according to project policy.

Interment may remove that implicit lineage-derived root.

Independent explicit `RetentionClaim`s remain separate and survive Interment until released through retention semantics.

Example:

```text
analysis/main @ R17
    implicit lineage retention -> current accepted state / required ancestry

RetentionClaim C9
    target = raw dataset X
    minimum durable copies = 2
```

After:

```text
Inter analysis/main
```

the lineage-derived retention reason may disappear, making some intermediate payloads newly reclaimable.

`C9` remains active, so raw dataset `X` remains preserved.

No bytes are removed by Interment itself. Evict/Reclaim remain physical storage operations.

---

## 14. Selection evidence is empirical evidence

Promotion is also valuable to EAGE and longitudinal agentic analysis because it records which variants were actually selected.

For a fan-out cohort:

```text
accepted ancestor R0
        |
      candidates
   / / / | \ \ \
  A B C  D  E F G
        |
     Promotion
        |
        D
```

GIWRI can later ask:

- what fraction of candidates are ever promoted?
- what evaluator/treatment characteristics correlate with selection?
- how far do promoted descendants tend to diverge from their nearest accepted anchor?
- which graph paths produce candidates that survive selection?
- which failure/rejection clades recur?
- how much compute/storage is spent on extinct branches?
- how much useful evidence comes from branches that were never promoted?

Promotion must therefore have durable provenance: actor/policy, selected state, named lineage, observed lineage frontier, and relevant causal ancestry.

A score does not retroactively become selection evidence. Promotion is the authoritative selection fact.

---

## 15. User-facing ancestry queries should be first-class

Exact CLI syntax is open, but the model should support efficient queries such as:

```text
ancestry R928
nearest promoted anchors for R928
all descendants of analysis/main@R801
all promoted descendants from cohort C17
all extinct clades below R801
show divergence of analysis/main
show unresolved concurrent lineage heads
```

An inspection result for an anonymous candidate might conceptually say:

```text
state: R928

nearest named anchor:
    analysis/main @ R801

ancestry distance:
    4 state transitions

named lineage membership:
    none

active named descendants:
    none

derived clade status:
    extinct

payload state:
    archived
```

The exact derived metrics and labels remain UI/analytics work.

---

## 16. V1/schema boundary

The architecture needs to reserve this model before durable schema freeze because project-state ancestry and selection identities are expensive to retrofit.

Minimal V1 does not require sophisticated lineage visualization, automatic selection policy, biological terminology, or every future reconciliation command.

The persisted model should nevertheless be capable of representing:

- stable named project-state lineage identity;
- immutable Promotion/Advance events;
- selected immutable target state;
- observed lineage frontier/parent Promotion(s);
- concurrent/divergent lineage heads;
- multiple-parent project-state ancestry;
- Interment/Resurrection targeted at named maintained lineages;
- exact ancestry from anonymous states back to named anchors;
- explicit distinction between Promotion and Publish;
- actor/policy provenance for selection;
- implicit lineage-derived retention roots distinct from explicit retention claims.

A simple local implementation may initially support one lineage and straightforward single-parent advance while preserving record structure for divergence/merge.

---

## 17. Terminology

The architecture reserves these project-state meanings:

| Term | Meaning |
|---|---|
| **project state** | one exact immutable Merkle/content state |
| **project-state ancestry** | immutable parent relationship(s) among states |
| **named project-state lineage** | explicitly maintained accepted line through project-state ancestry |
| **Promotion / Advance** | explicit selection event that advances a named lineage to a chosen immutable state |
| **named anchor** | immutable state selected by a Promotion on a named lineage |
| **nearest named anchors** | most recent named promoted states reachable through ancestry; may be plural after recombination/merge |
| **divergence** | concurrent legitimate lineage advances from one observed frontier |
| **extinct clade** | derived historical branch with no continuation into an active named lineage |
| **fossil record** | UI/lore framing for retained historical ancestry, especially extinct experimental branches |
| **Interment** | explicit retirement of a maintained named lineage |
| **Resurrection** | explicit reopening/continuation of an Interred lineage or resolution of concurrent Interment/Promotion ambiguity |
| **Publish** | immutable state -> external mutable filesystem projection; not selection |

`Lineage` in this document means **project-state lineage**. GIWRI also has separate **workflow-definition lineage** for longitudinal identity of Ritual/Summon definitions. Implementations and docs must keep those domains distinguishable.

---

## 18. Required conformance cases

Before durable project-state lineage schema is frozen, tests should demonstrate at least:

1. thousands of committed sibling descendants can exist without creating named lineages;
2. Promotion selects exactly one immutable descendant as a named anchor without deleting siblings;
3. successful execution does not automatically create a Promotion;
4. an unnamed failed/rejected descendant remains ancestrally queryable;
5. nearest named anchor queries return the correct promoted ancestor for ordinary single-parent descent;
6. multiple-parent merge ancestry may return multiple nearest named anchors;
7. two replicas concurrently advancing one named lineage preserve both Promotions after merge;
8. concurrent Promotion and Interment create explicit resurrection ambiguity rather than last-writer-wins state;
9. Interment cannot erase immutable project states or historical ancestry;
10. Interment cannot cancel unrelated explicit retention claims;
11. Publish of an unnamed state does not Promote it;
12. Promotion does not mutate an external filesystem;
13. extinct/fossil status can be recomputed from lineage topology and is not required as mutable authoritative state;
14. copied Promotion events retain identity and reconverge idempotently;
15. selection provenance remains distinguishable from evaluator score/recommendation evidence.

---

## 19. Design posture

GIWRI's experimental history should look less like a queue of temporary feature branches waiting to merge and more like a preserved population evolving under explicit selection.

The vast majority of committed experimental descendants may never enter a maintained lineage. That is expected.

They remain useful because the historical population explains what was tried, what failed, what was rejected, what alternatives existed, and what accepted states were selected from that variation.

> **GIWRI preserves the population; Promotion records selection.**

> **The branching leaves show what was tried. Named lineages show what was intentionally carried forward.**

> **The extinct branches are not garbage. They are the fossil record of the experiment.**
