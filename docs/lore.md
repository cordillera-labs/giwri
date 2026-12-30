# GIWRI Lore Guide

> **Nothing is dead. It is merely cached incorrectly.**
>
> — Skivrik Gravegrin, Senior Dependency Necromancer

This document contains the GIWRI-focused lore needed by the implementation and CLI. The broader city, Necro Engineering methodology, Woundkeeping research, and architectural-ablation lore belong in the separate Necro research repository.

Technical semantics are authoritative. Lore may clarify, remember, or make fun of them; it must not secretly redefine them.

## Why the metaphors exist

The lore is partly for fun and partly a **systems-engineering memory layer**. Industry vocabulary changes much faster than the underlying problems. Build systems, workflow graphs, agent loops, orchestration frameworks, durable execution, and whatever category appears next repeatedly return to the same questions about identity, causality, state, authority, isolation, failure, recovery, and lifecycle.

The lore gives recurring principles stable mental anchors while technical fashions rotate around them. A **Vigil** is easier to remember than “durably suspended execution awaiting external human judgment”; the **Dragon** makes an overly broad destructive effect difficult to mistake for ordinary invalidation; the **Stash Vaults** make the distinction between immutable retained state and a worker directory concrete.

The metaphor must compress a real principle. It must never replace the definition. The industry may rename the department every six months; Necroburough keeps the filing cabinet.

## Names

GIWRI began as **Gravegrin’s Inferior-but-Working Ritual Index**, Skivrik Gravegrin's boiler-room name for what he insists is “a list.”

After it became critical infrastructure, the High Wizards retrospectively established the formal backronym **Grimoire Index of Warding, Ritual, and Interment** rather than renaming the system and disturbing years of interfaces, seals, cache records, inscriptions, and paperwork.

The friendly technical product name is **Goblin Loop Engine**. Operators commonly call it **Goblin**. During incidents, High Wizards may refer to it as **The Thing Under the Boiler Room**. Critics called it **The Corpse Compiler**, which only caused everyone else to start doing so too.

## The story

giwri was created in a boiler room so deep beneath the ivory spires of the high wizards that its function is not consistently recorded in the municipal ledgers, despite the systems passing through it being critical to the city above. Necroburough is capable of impossible feats of magic, but direct civic heat magic is heavily restricted after centuries of fires, elemental incidents, runaway enchantments, and other reasons the High Ossuary insists are available in the relevant appendices. The legally straightforward solution is therefore an enormous, soot-blackened network of boilers, pumps, heat exchangers, and steam mains that would not look out of place in the nineteenth century.

Much of the steamworks is fed by residual heat leaking upward from the municipal Dragon's lair while it slumbers. The Dragon is an engine of terrifying destructive potential and is, by all available evidence, bored to tears by its accidental career in district heating. The dead do not particularly care whether a chamber is warm, but the living operators, apprentices, clerks, hospitals, kitchens, baths, and residences do. This makes the steamworks both indispensable and strangely easy for a mostly undead bureaucracy to treat as ancillary infrastructure.

Skivrik Gravegrin began there: self taught, effectively outside the formal magical hierarchy, maintaining systems too low in the city and too mundane in purpose to attract prestige but too interconnected to be allowed to fail. He built GIWRI as an illicit system of magical automations to route around the bureaucratic nonsense imposed on his municipal necropolis.

Skivrik called his invention:

>    GIWRI — Gravegrin’s Inferior-but-Working Ritual Index

The word inferior was a strategic choice. Skivrik knew the High Wizards would dismiss something that sounded important. He described GIWRI as a private list that happened to wake only the **Summons** actually required by a **Ritual**. It was also a prank. The official systems were technically sophisticated, highly ceremonial, and routinely over-eager. Skivrik wanted to prove that they could be outperformed by “a list.”

The list worked.

When the city became dependent on GIWRI, the High Ossuary could not bear to acknowledge that critical municipal infrastructure was called Gravegrin’s Inferior-but-Working Ritual Index. Renaming it would have broken source inscriptions, ritual interfaces, cache records, old seals, boiler-room signage, and a great deal of institutional pride. So the Wizards performed the most natural bureaucratic act available: they declared that the acronym had always meant something else.

>    GIWRI — Grimoire Index of Warding, Ritual, and Interment

The official institutional explanation is that giwri is and has always been a sanctioned project of the High Ossuary, given that it stared in their basement. Skivrik doesn't mind too much because his familiar Mori, Principal Raven of Cache Invalidation, reminds all bystanders where it came form.

> “*IN-FER-IOR*.”
>
> - Mori, every single time. 

Necroburough has been around for untold eons, filled with magic, monsters, and mayhem. But centuries ago the high wizards tamed it into a marvel of undead civilization through rigorous bureaucracy, self-enforcing magic with provable outcomes, and rigorous licensure and certification programs on the use of magic, production and enchantment of artifacts, and disposal of damaged, decaying, and wild magical artifacts and creatures. At least, that's what the wizards say. A djinn in the underspires might call it a stifling boot on the natural magical spirit of all living and unliving things. Do mind that the wizards have ruled that no one is to speak or listen to a djinn without at least 5 years of apprenticeship experience in the writing of Arcane Covenants and an 85% score on the Binding Arts & Rites (B.A.R.) Examination as a result of countless incidents. The wizards are not incompetent, per se, but their bureaucracy creaks and groans under it's own weight every minute of every moon. Their rules are just as likely to cause problems as to prevent them, and no one has time to read every tome anyway. But every rune has been written in blood that gives the rule itself a life of sorts to enforce it's edict, often in ways no one predicted and no one remembers how to change, given the age of most of them. And so, the wizards add yet more rules every time a problem arises, and Necroburough creaks along despite the difficulty of doing anything at all.

giwri started as a 'little list' of **Rituals**, each composed of **Summons** that could wake reanimated labor only when work actually needed doing. The runtime workers raised to perform those **Wakings** came to be called **Servitors**. It was neither rigorous nor certified, but it made the plumbing work. The dead are not the most reliable of agents, and the wizards distrust such things which lack their vital judgement and obliviousness to mortal danger. The undead are perfectly happy to build a bridge to nowhere over a lava pit and then route deliveries through it. Relying on the unreliable offends many wizards, but their own systems had broken down to the point where the mostly reliable undead were a substantial improvement in managing the mundane affairs of Necroburough.

Skivrik's rise through the High Ossuary is less a story of institutional acceptance than of accumulating dependency. He starts beneath the bottom of the formal hierarchy and is promoted, titled, licensed, exempted, and repeatedly disciplined because each attempt to treat him as disposable reveals another municipal system that is not. Eventually the self-enforcing disciplinary magic itself begins consulting GIWRI to determine whether Skivrik's access is operationally required. More than one order barring him from critical infrastructure has therefore opened the forbidden door for him because maintaining the system enforcing the order was, according to the Index, necessary work.

The resulting carve-outs are now part of the same blood-written bureaucracy the Wizards intended to use to contain him. Skivrik finds this extremely funny. The High Ossuary does not. GIWRI becomes critical infrastructure of exactly the kind that gains exceptions, approvals, forgotten sections, and sacred compatibility requirements, and the circle of dead bureaucracy begins to repeat again.

That is also where the technical recursion becomes literal. Once GIWRI's own Rituals accumulate enough retries, recovery paths, evaluator stages, prompts, exceptions, and inherited graph structure, Skivrik does not merely turn destructive software-maintenance techniques on GIWRI's source code. He turns the Index on its own operational doctrine: measure which paths are actually traversed, perturb rare failures, ablate inherited branches, compare alternative graph structures, and ask what evidence says each piece still deserves to exist.

> **“Ah. We’ve become Wizards.”**

> Skivrik Gravegrin, Senior Dependency Necromancer, Unauthorized Reanimator of the Lesser Dead, Keeper of the Second Spare Key, and Repeatedly Barred from Six Cemeteries.
> 
> - Skivrik's legal title on Official Letterhead when he must produce a notarized Arcane Covenant.

Skivrik is not evil in a grand, world-ending sense. He is a brilliant, observant, deeply unserious systems necromancer who learned the art because it gave him new and better ways to irritate pompous people.

Under the jokes, Skivrik has a stubbornly serious engineering ethic: wake only what needs waking, explain why it woke, keep known facts separate from guesses, and let failures happen only inside bounded blast radii. He distrusts ceremony without evidence and inherited rules without witnesses; if a High Wizard says “that cannot possibly happen,” Skivrik would rather build the smallest safe counterexample than argue about it for six meetings. His methods are irreverent, but the point is always causal clarity, reversible experiments, and less needless work for both the living and the dead.

> **“The dead deserve rest. The living deserve short feedback loops.”**

## Operational vocabulary

| Lore | Technical meaning |
|---|---|
| Ritual | Workflow / workflow graph |
| Summon | Declared node/action within a Ritual |
| Ingredient | Input artifact |
| Relic / loot | Output artifact |
| Wake list | Execution plan / set of required Wakings |
| Servitor | Runtime executor/worker that performs Wakings |
| Stash | Content-addressed retained state/cache |
| Rot Watch | Staleness and invalidation |
| Chant circle | Illegal artifact-dependency cycle |
| Séance | Deliberate controlled recurrence within a Ritual |
| Revenance | Later semantic Waking of a previously visited Summon |
| Waking | One concrete activation of a Summon |
| Mori’s Index | Provenance and `--why` explanation graph |
| Vigil | Durable wait for human judgment/input |
| Bell Tower | Durable human-attention routing, not workflow truth |
| Ash Drawer | Retained failure/rejected-branch evidence |
| Interment | Deliberate retirement of retained state |
| Obliteration | **Reserved, not implemented.** Time-altering erasure: records and references rewritten out of history, as if the action never happened. Illegal by treaty |
| Extinct branch | A revision authored and permanently preserved, but never joined to a maintained tracked lineage |
| Resurrection ambiguity | The cross-replica case where one history continues a lineage unaware another has already treated it as settled; convergence never silently picks a winner |
| Reliquarians | Custodians of provenance, retained remains, and reclamation policy |
| Useful Bone Drawer | A generic `util` / `utils` / `helper` / `helpers` module that accumulates unrelated responsibilities |

## Rituals, Summons, Wakings, and Servitors

A **Ritual** is a complete workflow: a declared graph of work, dependencies, bindings, effects, gates, and later controlled recurrence.

An **Invocation** requests the start of a Ritual with selected inputs and parameters.

A **Summon** is one declared node/action within that Ritual. A Summon says what may execute and under what declared contract; it does not imply whether the underlying work is a shell command, compiler, renderer, agent, optimizer, HTTP request, manual gate, or something else.

A **Waking** is one concrete activation of a Summon. The same Summon may wake more than once. A later semantic visit is a **Revenance**; bounded recurrence across a Ritual is a **Séance**.

A **Servitor** is runtime machinery that performs Wakings. Servitors belong to scheduling and execution, not to the persistent graph definition. A Waking may be performed by any suitable Servitor, and a later Waking of the same Summon need not use the same Servitor.

The CLI remains technically conventional: parallel execution is controlled with concepts such as `--jobs`, not by requiring users to count servitors in command-line flags. Lore may describe GIWRI as raising, resting, dismissing, or discovering unquiet Servitors, especially as runtime management grows to include local processes, remote executors, and cleanup of workers that fail to terminate cleanly.

The useful distinction is:

> **Rituals define the work. Summons declare what may wake. Wakings are what happened. Servitors are what performed them.**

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

A Ritual receives relics brought out of the vault. It is not given the vault keys.

## The Useful Bone Drawer

The High Ossuary once maintained a drawer labeled **USEFUL BONES**. Anything useful that did not have an obvious departmental home went into it. Every item was, individually, useful. Nothing in the drawer shared a responsibility beyond having been inconvenient to classify.

Over time, Summons across many Rituals began depending on objects in the drawer. That made the drawer important, which made moving anything out of it risky, which made still more clerks put things there. Eventually nobody could explain what the drawer was *for* without listing half its contents.

This is the canonical metaphor for generic `util`, `utils`, `helper`, and `helpers` modules.

Skivrik's ruling is:

> **“There is no such thing as a general-purpose femur.”**

Also approved:

> **“Useful is not a department.”**

> **“If five departments depend on the junk drawer, you have not discovered a shared abstraction. You have discovered a drawer.”**

The engineering rule is simpler than the story: modules are named for coherent responsibilities. Formatting belongs with formatting, time handling with time handling, path logic with paths, serialization with serialization, and so on. Generic buckets are rejected before dependency gravity turns them into accidental architecture.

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

**Obliteration** is time-altering magic. It does not destroy a thing; it rewrites history so the thing never was. It was once a well-known and formidable combat art — the practitioner who can revise reality outranks any hurler of fire — until the age of treaties. Altering history has sweeping effects far outside the intended edit: battles were won at the cost of causes quietly losing their effects three kingdoms away, and nobody who ordered such a casting could ever fully say what it had cost. The practice is now formally illegal under the great non-proliferation accords, which every capital signed and none entirely honors: it is widely assumed the art is still studied in clandestine military workshops by signatories who agreed never to use it in the field but declined to stop knowing how. The knowledge itself is, of course, highly controlled.

The engineering rule beneath the story: **Obliteration is a reserved term naming the one operation this system refuses to have** — the permanent erasure of records and references as if the action never happened, the opposite of everything above. It is declined, not designed, and the treaty is the reservation itself. The term may be revisited only if it solves a specific storage problem or distributed-systems problem that cannot be handled elegantly any other way, and any revisiting arrives as its own explicitly owner-approved design. If ever admitted, it is a rare, dangerous operation requiring explicit human approval every time, and it is banned from — and must be unusable by — workflows entirely. Until then, no feature, flag, or function may claim the name.

> **"We do not own an eraser. We know where one could be purchased. We have voted, annually, not to."**

The technical rule beneath the joke is:

> **A workflow may declare disposability; it may not perform historical reclamation.**

Possible reclamation output may note that large logical histories share physical content. The Reliquarians are also known to take discarded swords and receive unsolicited employment advice from them.

No system has yet reliably established whether it is Tuesday.

This must never be explained.

## Vigils, living authority, and the Bell Tower

The **living** are responsible human operators/reviewers. The **reanimated dead** are delegated programs, agents, simulations, evaluators, Servitors, and Wakings. This distinction is about authority and responsibility, not moral worth.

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
