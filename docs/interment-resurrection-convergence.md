# Interment, resurrection, and convergent history

GIWRI's decentralized project-state model creates a difficult case that ordinary local garbage collection does not have to answer:

> Replica A logically inters an artifact or lineage while Replica B, unaware of that Interment, continues creating descendants. The histories later merge. Is the artifact dead, alive, or resurrected?

The answer must come from causal history rather than wall-clock ordering or merge direction.

This document records the required semantics before exact storage records or CLI vocabulary are frozen.

## Physical reclamation is not Interment

A replica deleting local bytes because they are evictable is a physical storage decision. It does not create a project-wide historical statement.

Logical **Interment** is different. It is a durable project-history event expressing retirement intent for some target at a particular causal frontier.

Therefore GIWRI must distinguish:

```text
physical local eviction
    -> these bytes are not materialized here

logical Interment
    -> this lineage/object/reference was deliberately retired
       relative to an observed historical state
```

An Interment event does not erase the immutable objects that preceded it. It becomes another immutable fact in the project history.

## Nothing authoritative is fully deleted

Within GIWRI's authoritative project history, logical deletion should never mean total erasure.

Payload bytes, local materializations, derived indexes, caches, and other replaceable physical representations may be reclaimed. But once an identity or historical relationship is part of authoritative history, GIWRI must retain at least an irreducible immutable **tombstone** sufficient to preserve the fact that it existed and to participate correctly in later decentralized merge.

A tombstone is therefore not merely a database marker meaning "row deleted." It is the minimum surviving historical object required to make deletion/interment causally meaningful.

Conceptually it must preserve enough information to establish facts such as:

```text
what identity was interred
what kind of object/lineage/reference it was
the Interment event identity
the causal parent/frontier observed by the Interment
Interment target and scope
schema/digest identity needed to recognize related history
origin/actor metadata where required by provenance policy
```

The exact fields remain open, and compacted tombstones may be much smaller than the objects they describe. But they cannot be reduced below the point where an old replica or previously unknown descendant can no longer be compared against the Interment.

This yields a strong persistence law:

> **GIWRI may forget the body. It must not forget the grave.**

A later replica that presents an old payload does not thereby undo the tombstone. A later replica that presents descendants concurrent with the tombstone creates the resurrection-ambiguity case described below. Without the tombstone, GIWRI would be unable to distinguish legitimate resurrection/continuation from accidental historical amnesia.

This is also why reclamation cannot be modeled as removing an object from the replicated set. Replicated logical history remains monotonic/additive; reclamation changes physical availability, while Interment adds a durable historical fact.

## Interment is causally scoped

A logical Interment must record enough parent/frontier information to say what history the actor had observed when the decision was made.

Consider two replicas that share revision `R1`:

```text
                 R1
                /  \
               /    \
      A: Interment T  R2 -> R3 :B
```

If `T` and `R2/R3` both descend from `R1`, but neither branch includes the other, then they are **concurrent histories** even if wall-clock timestamps say that R2 or R3 happened after T.

Replica B did not create descendants *after learning that the lineage was interred*. It created descendants after the replicas diverged.

The merged history therefore contains both facts:

```text
- A deliberately interred the lineage as A knew it.
- B independently continued that lineage without observing the Interment.
```

Neither fact is allowed to silently destroy the other.

> **Later in wall-clock time is not the same as later in causal history.**

## Resurrection ambiguity is a real merge conflict

When concurrent Interment and continuation meet, the merged immutable object graph can converge automatically, but a single live/retired interpretation cannot always do so.

This is analogous to a source-control delete/modify conflict:

```text
                 R1
                /  \
        Interment T  R2 -> R3
                \    /
                 \  /
             merged history
                  |
         unresolved retirement intent
```

GIWRI should preserve this as an explicit **resurrection ambiguity** rather than choosing whichever side was merged second.

The ambiguity is not "which bytes exist?" The bytes and history may be perfectly well known. The ambiguity is:

> **Does the merged lineage remain intentionally retired, or should the concurrent continuation remain live?**

That decision belongs to an explicit reconciliation operation.

## Explicit resolution creates new history

Resolving resurrection ambiguity should create a new durable history event/revision whose parents include both sides of the conflict.

Possible semantic resolutions include:

- **remain interred** — retain the concurrent descendants as historical evidence, but keep the lineage retired from the resolved head;
- **continue / resurrect** — acknowledge the prior Interment and deliberately make the continued lineage live again;
- **split** — preserve the interred lineage while treating the concurrent descendants as a distinct/new lineage where that best reflects author intent;
- **leave unresolved** — retain both histories without selecting a single resolved live state yet.

The exact record vocabulary remains open. The important requirement is that resolution is an additive historical fact, not mutation or deletion of either side.

Conceptually:

```text
          Interment T      R3
                 \        /
                  \      /
                 resolution M
                /     |      \
          interred  resurrect  split
```

Historical observations produced from `R2/R3` remain valid regardless of which later resolution is chosen.

## A descendant that observed Interment is different

A different case occurs when a replica first receives the Interment and then deliberately creates new descendants.

Conceptually:

```text
R1 -> Interment T -> explicit reopening/resurrection -> R2
```

This is not resurrection ambiguity. The later continuation is causally descended from the Interment and can therefore represent an intentional reopening/resurrection of retired state.

GIWRI-mediated authoring should eventually make that intent explicit rather than allowing an ordinary child revision to accidentally negate Interment. The exact command or record type remains open.

Raw/untracked edits may still create an unbound or otherwise unresolved state, but they must not rewrite away the known Interment event.

## Merge direction must not decide historical truth

The authoritative convergence operation should be **commutative and idempotent at the immutable-history level**.

Given replicas A and B:

```text
merge(A, B)
merge(B, A)
```

must discover the same immutable objects, causal relationships, and resurrection ambiguity.

It would be a serious design error if "merge B into A" meant the artifact remains interred while "merge A into B" meant it becomes live merely because one side was designated receiver.

Local presentation may still be directional. For example, a command may preserve the receiving replica's current checkout/reference as the initially selected working view. But that local mutable reference is not authoritative merged history.

A useful law is:

> **Merge direction may affect the working view. It must not affect what history exists or which conflicts exist.**

Once a user or agent explicitly resolves the ambiguity, that resolution itself becomes new immutable history and may legitimately choose one interpretation.

## Interment needs a target and scope

The word "artifact" can hide several different retirement targets. Before durable schema freeze GIWRI must be able to distinguish at least conceptually whether an Interment applies to:

- one exact immutable artifact/revision;
- a longitudinal artifact lineage;
- a mutable convenience reference/head;
- a retention root or publication state;
- another explicitly named logical object.

These scopes have different consequences. Interring one immutable revision cannot mean that all unknown future descendants across disconnected replicas are retroactively erased.

A broad lineage Interment can express intent about the lineage as known at its causal frontier, but concurrent descendants remain concurrent facts that require reconciliation when discovered.

## Reclamation and resurrection are separate layers

Logical resurrection does not necessarily imply that all historical physical payloads must be immediately rematerialized. Conversely, a physically present blob does not imply that its logical lineage is live.

The state model should therefore support combinations such as:

```text
logically interred + physically present
logically interred + physically evicted
logically live     + physically present
logically live     + payload referenced remotely/not materialized
```

This follows the broader rule that physical representation is not semantic authority.

## Convergence invariants

Before GIWRI freezes replicated retention/interment records, conformance cases should demonstrate:

1. concurrent Interment and continuation both survive project merge;
2. wall-clock timestamp order does not override causal concurrency;
3. `merge(A, B)` and `merge(B, A)` discover the same immutable history and the same unresolved resurrection ambiguity;
4. repeated merge is idempotent;
5. resolving ambiguity creates new history rather than mutating either branch;
6. a continuation causally descended from an observed Interment is distinguishable from an unaware concurrent continuation;
7. retained execution observations remain interpretable even when their producing artifact lineage is later interred;
8. physical eviction/rematerialization cannot by itself create or erase logical Interment/resurrection state;
9. reclaiming an object's payload cannot erase the tombstone metadata required to recognize that identity and its causal Interment later;
10. importing an old replica after local reclamation cannot turn historical absence into "never existed."

## Design posture

Interment is not deletion of history. Resurrection is not rediscovery of bytes. Both are statements about the intended live state of a lineage relative to causal history.

> **The dead may remain in the record without remaining in service.**

> **GIWRI may forget the body. It must not forget the grave.**

And the distributed corollary is:

> **You cannot resolve a resurrection dispute by asking which cemetery received the paperwork first.**
