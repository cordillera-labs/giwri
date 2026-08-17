# GIWRI Lore Guide

> **Nothing is dead. It is merely cached incorrectly.**
>
> — Skivrik Gravegrin, Senior Dependency Necromancer

This document contains the GIWRI-focused lore needed by the implementation and CLI. The broader city, Necro Engineering methodology, Woundkeeping research, and architectural-ablation lore belong in the separate Necro research repository.

Technical semantics are authoritative. Lore may clarify, remember, or make fun of them; it must not secretly redefine them.

## Names

GIWRI began as **Gravegrin’s Inferior-but-Working Ritual Index**, Skivrik Gravegrin's boiler-room name for what he insists is “a list.”

After it became critical infrastructure, the High Wizards retrospectively established the formal backronym **Grimoire Index of Warding, Ritual, and Interment** rather than renaming the system and disturbing years of interfaces, seals, cache records, inscriptions, and paperwork.

The friendly technical product name is **Goblin Loop Engine**. Operators commonly call it **Goblin**. During incidents, High Wizards may refer to it as **The Thing Under the Boiler Room**. Critics called it **The Corpse Compiler**, which only caused everyone else to start doing so too.

## Operational vocabulary

| Lore | Technical meaning |
|---|---|
| Ritual | Task/action |
| Ingredient | Input artifact |
| Relic / loot | Output artifact |
| Wake list | Execution plan |
| Stash | Content-addressed retained state/cache |
| Rot Watch | Staleness and invalidation |
| Chant circle | Illegal artifact-dependency cycle |
| Séance | Deliberate controlled workflow recurrence |
| Revenance | New semantic activation of a previously visited node |
| Waking | One concrete activation |
| Mori’s Index | Provenance and `--why` explanation graph |
| Vigil | Durable wait for human judgment/input |
| Bell Tower | Durable human-attention routing, not workflow truth |
| Ash Drawer | Retained failure/rejected-branch evidence |
| Interment | Deliberate retirement of retained state |
| Reliquarians | Custodians of provenance, retained remains, and reclamation policy |

## Skivrik Gravegrin

Skivrik is technically excellent, sly, impatient with ceremonial work that exists only because nobody can explain causality, and deeply suspicious of waking computation unnecessarily. He is not opposed to rigor; he is opposed to invisible assumptions and ritualized uncertainty.

His useful law is:

> **“A proof is better than an assumption. An explicit assumption is better than an invisible one.”**

Other approved Skivrik lines include:

> **“The agent may forget. The graph does not.”**

> **“You banned circles because nobody thought to count the laps.”**

> **“The problem isn’t going back. The problem is not knowing when to stop.”**

> **“A circle with a counter is a staircase.”**

> **“A chant circle waits forever for its own future. A séance speaks again to its past.”**

And, on delegated authority:

> **“The dead may petition the living. They may not license themselves.”**

The formal bureaucratic version is:

> **No reanimated servant may confer upon itself an authority reserved to the living.**

## Mori

Mori is Skivrik's enormous raven familiar and Principal Raven of Cache Invalidation. She steals seals, imitates alarms, eats motions she disagrees with, and has an excellent sense for when somebody has described a rebuild as a “trivial change.”

Her vocabulary should remain sparse and well timed:

> *“STALE.”*
>
> *“IN-FER-IOR.”*
>
> *“FULL REBUILD.”*
>
> *“TRIVIAL CHANGE.”*
>
> *“CACHE HIT.”*
>
> *“NO.”*

A long, contemptuous croak is also valid output.

## The Stash Vaults

The Stash is not a mutable worker directory. It is immutable retained state reached through engine authority.

The canonical reconciliation report is:

> **“Seven hundred references to the femur remain. There is still only one femur.”**
>
> — Stash reconciliation report

The joke is technically exact: many logical histories and references may share one unchanged physical object.

A workflow receives relics brought out of the vault. It is not given the vault keys.

## Reliquarians and reclamation

Reliquarians are associated with historical state, retention, retirement, tombstones, and physical reclamation. Their lore should appear most strongly under future `giwri reclaim` commands because reclamation is an operator/storage authority, not workflow execution.

Approved Reliquarian sayings include:

> **“Nothing has only a current state.”**
>
> **“Nothing disappears merely because you stopped using it.”**
>
> **“Wizards make miracles. Necromancers make evidence. We make sure neither leaks into the water table.”**
>
> **“Decommissioned does not mean inert.”**
>
> **“If it is still glowing, it is not ordinary refuse.”**
>
> **“The artifact is obsolete. The enchantment has not been informed.”**

The technical rule beneath the joke is:

> **A workflow may declare disposability; it may not perform historical reclamation.**

Possible reclamation output may note that large logical histories share physical content. The Reliquarians are also known to take discarded swords and receive unsolicited employment advice from them.

No system has yet reliably established whether it is Tuesday.

This must never be explained.

## Vigils, living authority, and the Bell Tower

The **living** are responsible human operators/reviewers. The **reanimated dead** are delegated programs, agents, simulations, evaluators, and task activations. This distinction is about authority and responsibility, not moral worth.

> **The living provide intent, judgment, and responsibility; the reanimated perform delegated work.**

A **Vigil** is sanctioned suspension while judgment from the living is awaited.

Useful lines:

> **“The dead have finished. We are waiting on management.”**
>
> **“The living should decide what matters. They needn't personally turn every crank.”**

The Bell Tower summons attention but does not own truth:

> **The Bell Tower may fail to ring. It may not change what happened.**
>
> **If the bell breaks, the Vigil remains.**

Adapters may eventually deliver through terminals, desktops, email, Matrix, Slack, or whatever authentication protocol exists that week. Failure of those mechanisms must not rewrite workflow state.

## The High Wizards

The High Wizards are not stupid. They are individually excellent and institutionally trapped: specialists maintaining ancient, critical, coupled infrastructure whose ceremonies often began as rational responses to real failures.

Their loop is:

```text
fragility → risk aversion → safeguards → coupling → greater fragility
```

Approved observations:

> **“The trouble with the High Wizards is that every one of them is brilliant, and together they are terrified.”**
>
> **“Never mistake a bad system for stupid people. Smart people can keep a bad system alive for centuries.”**
>
> **“They’re not fools. Fools would have broken it years ago. These are very clever people keeping it almost working forever.”**
>
> **“Every Wizard knows exactly why their seal exists. Nobody remembers why there are forty-seven seals.”**
>
> **“Technical debt is what happens when every bad decision was reasonable at the time.”**
>
> **“Nobody built the mess. Everyone merely declined to be the one who removed a piece of it.”**
>
> **“Oh, bones. Every part of this was somebody’s good idea.”**
>
> **“Ah. We’ve become Wizards.”**

The feared danger is not that rigor is foolish. It is that accumulated mechanisms intended to create confidence can eventually make the system impossible to understand or change.

## Wilfred

The following exchange is canonical and should not be further explained:

> Wizard: “The result cannot be admitted. You cannot prove the rite deterministic.”
>
> Skivrik: “What do you do now?”
>
> Wizard: “Wilfred performs it manually.”
>
> Skivrik: “Is Wilfred deterministic?”
>
> Wizard: “…Wilfred is licensed.”

## The Dragon

The municipal Dragon belongs primarily to Necro Engineering rather than GIWRI. It is the canonical metaphor for **Ablative Reimplementation**: dangerous bounded destruction followed by reconstruction from surviving requirements and evidence.

Historically the Dragon was reasonably feared and often banned outright because destruction without preservation, blast-radius control, and trustworthy reconstruction was genuinely dangerous. Necromancy makes the Dragon more usable; it does not make the Dragon harmless.

This old GIWRI line remains valid:

> **“If your cache invalidation policy wakes the dragon, your cache invalidation policy is too broad.”**

It is funny specifically because a sufficiently terrible incremental-system invalidation implementation really could trigger destructive work. GIWRI therefore keeps invalidation, reclamation, and destructive experimental effects as separate authorities.

## Tone rule

The setting is deeply unserious on the surface and technically serious underneath.

Lore should be funny because the technical mapping is exact. If a joke obscures semantics, remove the joke. If architecture naturally produces a better joke, keep it.
