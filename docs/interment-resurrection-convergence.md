# Interment, resurrection, and convergent history

GIWRI's project-state lineage model creates a difficult decentralized case:

> Replica A intentionally retires a maintained named project-state lineage while Replica B, unaware of that Interment, continues that same lineage by promoting a new descendant. The histories later converge. Is the lineage retired or continued?

The answer must come from causal history rather than wall-clock ordering or merge direction.

This document records the logical-lifecycle semantics for **named maintained project-state lineages**. Immutable project-state ancestry and Promotion/selection are defined in [`project-state-lineage-and-selection.md`](project-state-lineage-and-selection.md). Physical payload retention, residency, Archive/Hydrate, Embalm/Exhume, Evict/Reclaim, and remote-placement policy are defined separately in [`retention-residency-and-archive-semantics.md`](retention-residency-and-archive-semantics.md).

## Interment does not apply generic liveness to immutable historical states

An exact committed `TreeDigest`, retained failed candidate, historical Capture, or anonymous experimental descendant does not need a `LIVE`/`INTERRED` bit merely because it exists.

It is immutable historical state.

Project-state Interment instead targets an explicitly maintained **named project-state lineage** such as:

```text
analysis/main
implementation/main
dataset/curated
```

Thus:

```text
immutable state R17
    -> historical fact; no generic liveness state

named lineage analysis/main
    -> maintained logical concept; may be active, interred, divergent, or ambiguous
```

> **Interment retires maintained named lineages. Immutable historical states remain history.**

This corrects an earlier, overly broad framing in which one exact immutable artifact/revision could itself be treated as an Interment target.

## Physical reclamation is not Interment

A replica deleting or evicting local bytes is a physical storage decision. It does not create a project-wide historical statement.

Logical **Interment** is a durable project-history event expressing retirement intent for one maintained named lineage at an observed causal frontier.

Therefore GIWRI must distinguish:

```text
physical Evict/Reclaim
    -> this physical payload copy is removed under storage policy

logical Interment
    -> this named maintained lineage is intentionally retired
       relative to an observed lineage frontier
```

If a user wants payload preserved on NAS/S3 but absent locally, that is Archive/Embalm + residency policy, not Interment.

If an unnamed experimental branch has no active named lineage descending through it, it may be described as an **extinct clade** in derived/UI terminology; no Interment event is necessary.

## Promotion defines continuation of a named lineage

A lineage advances only through explicit Promotion/Advance events.

Conceptually:

```text
analysis/main @ R7
        |
        | Promotion P9
        v
analysis/main @ R9
```

Successful execution, high evaluator score, latest completion, CAS presence, and Publish to a filesystem do not by themselves advance the lineage.

This is important for agentic and experimental workflows because most committed descendants are expected **not** to continue a maintained lineage.

## Logical lineage state

For one named lineage at a resolved causal frontier, the lifecycle interpretation is conceptually one of:

```text
ACTIVE
INTERRED
DIVERGED
AMBIGUOUS
```

`DIVERGED` describes concurrent legitimate Promotions/Advances from one observed lineage frontier.

`AMBIGUOUS` includes unresolved concurrent lifecycle claims such as Interment versus unaware Promotion.

`Resurrection` is an additive transition/history event, not a physical retrieval operation and not a steady-state storage bit.

## Interment is causally scoped

An Interment must record enough frontier/parent information to say which lineage history the actor had observed.

Suppose replicas A and B agree on:

```text
analysis/main @ R7
```

then disconnect.

Replica A creates:

```text
Interment T
    lineage = analysis/main
    observed frontier = P7 / R7
```

Replica B, unaware of `T`, creates:

```text
Promotion P9
    lineage = analysis/main
    target = R9
    observed frontier = P7 / R7
```

These are concurrent historical claims even if wall-clock timestamps happen to order them.

> **Later in wall-clock time is not the same as later in causal history.**

## Concurrent Interment and Promotion create resurrection ambiguity

After convergence:

```text
                  analysis/main @ R7
                         / \
                        /   \
              Interment T   Promotion P9 -> R9
                        \   /
                         \ /
                 resurrection ambiguity
```

The immutable history can converge automatically. The lifecycle interpretation cannot always do so.

The ambiguity is not which bytes exist. It is:

> **Was this maintained lineage intentionally terminated, or should the unaware concurrent continuation remain part of the maintained lineage?**

Physical placement cannot answer this question.

## Explicit resolution creates new history

Resolution is additive historical state, never mutation/deletion of either side.

Possible resolutions include:

- **remain Interred** — keep concurrent descendants as historical evidence but do not continue the named lineage through them;
- **Resurrect / continue** — explicitly acknowledge the Interment and continue the lineage at a selected state;
- **split** — preserve the old lineage as Interred and establish/continue a distinct named lineage through the concurrent descendant;
- **leave unresolved** — preserve both histories without choosing one resolved lifecycle interpretation.

A continuation causally descended from an observed Interment must use explicit Resurrection/continuation semantics rather than silently behaving as though the Interment never existed.

## Merge direction must not decide historical truth

At the immutable-history level, convergence must be commutative and idempotent.

```text
merge(A, B)
merge(B, A)
```

must discover the same Promotions, Interments, ancestry, and unresolved conflicts.

Local mutable presentation may be directional. Authoritative historical truth may not be.

> **Merge direction may affect a working projection. It must not affect what history exists or which lineage conflicts exist.**

## Interment does not erase the fossil record

An Interment event does not erase:

- prior promoted anchors;
- unnamed experimental descendants;
- retained failed/rejected states;
- project-state ancestry;
- execution observations;
- selection provenance.

Historical branches remain inspectable even when no active named lineage continues through them.

This yields the familiar law:

> **GIWRI may forget the body. It must not forget the grave.**

For project-state history, the stronger selection-oriented interpretation is:

> **The extinct branches are not garbage. They are the fossil record of the experiment.**

## Interment and retention are separate

An active named lineage may create an implicit lineage-derived retention root sufficient to preserve its selected anchor and whatever supporting state project policy requires.

Interment may remove that **implicit lineage-derived retention reason**.

It must not cancel independent explicit `RetentionClaim`s.

For example:

```text
analysis/main @ R17
    implicit lineage retention

RetentionClaim C9
    raw dataset X
    minimum durable copies = 2
```

After:

```text
Inter analysis/main
```

some intermediate payload may become eligible for later Reclaim, but `C9` remains active until explicitly released.

No bytes are removed by Interment itself.

## Interment does not rewrite already-resolved execution inputs

If a GraphInstance/Activation has already pinned immutable content `R17`, later Interment of a named lineage associated with that ancestry does not mutate those causal facts.

Retries retain their original resolved input set. Historical and explicit immutable references remain interpretable.

Interment changes the maintained-lineage state, not the meaning of prior execution history.

## Authority boundary

Interment, Resurrection, Promotion reconciliation, and lineage-head resolution are project-history administration/selection operations. They are not ambient Waking capabilities.

A Waking may consume materialized immutable inputs but must not receive ambient authority over:

- named-lineage Promotion/Advance;
- Interment/Resurrection history;
- retention claims;
- physical reclamation/eviction controls;
- underlying CAS/object-store administration.

An evaluator may recommend a candidate. It does not thereby receive selection authority.

## Convergence invariants

Before durable lineage/lifecycle records are frozen, conformance cases should demonstrate:

1. arbitrary immutable states exist without generic live/interred state;
2. Promotion explicitly advances a named lineage;
3. concurrent Promotions preserve multiple lineage heads rather than last-writer-wins;
4. concurrent Interment and Promotion both survive history convergence;
5. wall-clock ordering does not override causal concurrency;
6. repeated merge is idempotent;
7. resolving resurrection ambiguity creates new history rather than mutating either branch;
8. unnamed failed/rejected descendants remain historical even after their nearest maintained lineage advances elsewhere;
9. Interment cannot erase project-state ancestry or retained execution observations;
10. Interment cannot cancel an independent active retention claim;
11. physical Evict/Reclaim/Hydrate/Exhume cannot create or erase Interment/Resurrection state;
12. Interment cannot alter already-committed resolved inputs;
13. a Waking cannot directly perform Promotion, Interment, Resurrection, or storage administration through ambient engine authority.

## Design posture

Interment is not deletion of history. Resurrection is not rediscovery of bytes. Both concern the maintenance lifecycle of **named project-state lineages**.

Immutable project states form the historical population underneath those sparse maintained lineages.

> **The dead may remain in the record without remaining in service.**

> **GIWRI preserves the population; Promotion records selection.**

And the distributed corollary remains:

> **You cannot resolve a resurrection dispute by asking which cemetery received the paperwork first.**
