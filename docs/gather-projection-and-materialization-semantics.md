# Gather projection and materialization semantics

This document refines the Gather commitments in `control-execution-semantics.md` and the V1 authored surface in `authored-surface-schema.md`. It does not introduce a second join mechanism or a special execution language. It makes explicit the boundary between the engine-known Expansion population, authored Gather projection, ordinary downstream input materialization, and provenance-only observation identity.

## Core decomposition

> **Expansion defines who exists. Gather declares which facts about that population become data. Summons decide what those facts mean.**

A Gather is a **projection declaration** over one authoritative terminal `ExpansionInstance` population. It is not an acceptance policy, a winner selector, a reconciliation operator, or a control-flow node.

The engine has one canonical total population model. Gather authoring narrows that model into named semantic outputs. Downstream Summons consume those outputs through the ordinary `input` mechanism. A shell command therefore never needs to know how to dereference CAS identities.

```text
ExpansionInstance terminal population
        |
        | provenance establishes the observation
        v
canonical semantic population value
        |
        | authored Gather projection
        v
named Gather semantic outputs
        |
        | ordinary consumer input binding
        | GIWRI resolves/materializes semantic values
        v
downstream private execution view
        |
        v
shell/agent/ordinary Summon computation
```

## V1 total population model

For V1, the engine-side Gather source population is **total over authoritative membership** and uses a closed vocabulary. Every authoritative expanded member appears exactly once. Absence caused by failure is represented explicitly rather than by dropping the member.

"Total" here means that every semantic choice which matters to the population has one canonical representation. In particular, membership is exhaustive and each template resolution/evidence slot has an explicit value or `null`. It does **not** require every derivable aggregate or empty collection to be serialized if the eventual canonical record schema defines one unique omitted/derived representation for that fact.

Conceptually, each member carries the stable semantic facts needed for downstream population computation:

- mapped key and ordinal/addressing information where those are part of the semantic population vocabulary;
- the mapped semantic item that drove the member Activation;
- terminal disposition and its registered typed detail;
- one named resolution-value entry for every slot declared by the mapped Summon template, with `null` when that slot did not participate in an `ActivationResolution` for this member;
- one named retained-evidence entry for every declared template slot, with `null` when no retained candidate value exists for the relevant terminal attempt;
- the other closed terminal facts V1 deliberately exposes for population reasoning.

At population level the engine also knows exact authoritative cardinality/completeness and deterministic disposition counts or equivalent derivable facts.

> **Every authoritative member is represented. Unavailable resolution/evidence values are `null`; failed members do not disappear.**

## Semantic population and provenance are different identity layers

The `GatherPopulation` semantic value is content-addressed. Incidental observation identities are not part of that content by default.

The semantic population therefore does not need to carry `ExpansionInstanceId`, `MappedOccurrenceId`, `ActivationId`, `WakingId`, continuation identity, scheduler identity/order, wall-clock observations, or another runtime observation identifier. It also does not need the authored expansion-site name merely to identify where the value happened to arise. Two distinct sites or visits that produce the same canonical semantic population are allowed to converge to the same population content identity.

The separate UUIDv7 provenance manifest owns those observation-specific relationships. It identifies the `ExpansionInstance` and authored site, occurrences, Activations, Wakings/results, timing/origin facts, and cross-references the semantic item/output/evidence values from which the population value is reconstructed. The provenance manifest and semantic population commit together according to the persistence contract and explicitly cross-reference one another.

> **Source identity explains where a population was observed. It is not part of what the population value is.**

A workflow may deliberately bind provenance/evidence when observation identity itself is experimental input. Doing so intentionally makes those observations semantic to that downstream Activation; they are never ambient Gather context.

## Retained evidence is semantic content; producing-attempt identity is provenance

A retained candidate file/tree/collection can be a fact an authored Gather projection legitimately exposes to downstream computation. Its immutable semantic value reference therefore belongs in the semantic population model when that evidence was retained, with `null` when it was not.

The identity of the `Waking`/`WakingResult` that produced that candidate belongs to the provenance manifest. This distinction keeps failure-evaluation workflows expressible without contaminating ordinary population identity with incidental execution UUIDs.

This refines the earlier shorthand in `persistence-schema-freeze-requirements.md` §15: the provenance manifest owns the **observation provenance** of retained evidence, but the immutable retained-evidence **content reference** is part of the semantic population when present, because ordinary Gather projections must be able to expose it without consulting hidden scheduler state.

Retention/residency administration must not rewrite population meaning. Once the authoritative population references an immutable retained-evidence value, later Archive/Evict/Reclaim state may change where or whether payload bytes remain physically resident, but not the logical content reference or the already-committed population identity. Physical unavailability is storage state, not retroactive semantic absence.

## Semantic values are handles, not workflow-visible CAS addresses

The total population may internally identify immutable values by content digest, but the workflow-facing abstraction remains the declared semantic slot name and value kind.

A file/tree/collection reference inside the population is therefore an engine-known immutable semantic value, not a requirement that workflow code parse a raw digest and call into the CAS.

> **Workflow authors name semantic values; GIWRI resolves content identities.**

CAS presence is never ambient authority. A command cannot obtain an arbitrary stored value merely because it knows or guesses its digest.

## Gather options are projection choices

Gather options answer:

> **Which facts and semantic values from this authoritative population should become named downstream data?**

They may narrow the total source population by selecting, for example:

- one or more template resolution slots;
- terminal disposition and aggregate counts;
- mapped semantic item data;
- mapped key/ordinal information;
- retained candidate evidence for selected slots;
- other members of the closed population vocabulary.

They do not answer whether the population is acceptable, what fraction is sufficient, which candidates are best, how divergent trees reconcile, or which control branch should run.

A lightweight decision Summon may need only `resolved/total` plus score-like result data. A failure evaluator may instead need the mapped item, terminal disposition, and retained workspace evidence. An experimental analysis may deliberately request a richer projection. These are different projections over the same underlying population facts, not different Gather semantics.

Facts not projected remain historical/provenance information rather than hidden semantic context for the consumer.

## Named Gather outputs and downstream materialization

A Gather projection produces **named semantic output slots**. The Gather does not know or declare a particular consumer path.

A downstream Summon binds a Gather output through the same ordinary consumer-side `input` declaration used for any other semantic producer. That binding gives GIWRI the authority and instructions needed to resolve/materialize the referenced immutable values into that consumer's private execution view.

For a scalar/summary collection this may produce ordinary canonical JSON at the consumer target. For a projected population of file/tree values, the binding/materialization mechanism presents ordinary files/directories under a deterministic member layout appropriate to the declared semantic shape.

The command sees its normal process-visible execution view. It does not receive a requirement to dereference CAS addresses itself.

```text
results.summary
    -> input target /inputs/population.json

results.failed-workspaces
    -> input target /inputs/workspaces/
    -> GIWRI materializes the declared retained tree values
```

The exact richer projection/materialization syntax beyond the V0.0.1 surface remains subject to schema evolution, but the authority boundary is settled now:

> **Gather projects an Expansion population into named semantic outputs. Consumer input bindings determine how those outputs are materialized into downstream execution views.**

## V0.0.1 authored Gather surface

The V0.0.1 authored Gather remains intentionally small:

```toml
[ritual.gather.results]
expansion   = "runs"
member-slot = "result"
slots.population = { kind = "collection" }
```

`member-slot` is the first projection shorthand: it selects one declared template slot for the population projection. `population` is the one defined Gather output of this schema version and is a collection semantic value.

Accordingly, the V0.0.1 parser must accept exactly this Gather output shape. Arbitrary Gather slot names or `file`/`tree` Gather-slot kinds would claim projection/materialization semantics the schema has not defined and therefore require a future `giwri_schema` version rather than permissive acceptance today.

The underlying total population model is richer than this first shorthand. Future schema versions may expose richer projection declarations and named materializable outputs without changing what an Expansion population means.

The minimal/default projection may legitimately omit failure facts that its consumer did not request; that does **not** make failed members disappear from the authoritative total population. A consumer that cares about dispositions, failure membership, mapped items, counts, ordering, or retained evidence binds a projection that carries those facts, and those projected facts then correctly participate in its reuse identity.

## Gather completion and outgoing dataflow

Gather closes only when every authoritative Expansion member is terminal. It has no Summon terminal disposition and no producer output policy.

When a Gather projection is authoritatively committed, its named semantic output slots are resolved. Ordinary outgoing value bindings from those slots are therefore satisfied and may participate in downstream fan-in. Gather cannot choose among successors; any judgment or conditional branching happens in an ordinary Summon consuming the Gather outputs.

This is not a second branching mechanism:

```text
Summon producer
    terminal disposition
        -> Summon output policy chooses outgoing edges

Gather producer
    projection committed
        -> declared Gather value bindings become available
        -> no policy, no alternative routing
```

Mixed fan-in remains the ordinary V1 AND-join: a downstream Summon waits for each ordinary predecessor binding to become decided/available according to that predecessor's own semantics.

## Population interpretation remains ordinary computation

A downstream Summon may implement arbitrary deterministic or agentic logic over Gather outputs, including:

- require every member to have resolved;
- require at least one member to have resolved;
- require a fraction/count threshold;
- select top-k results;
- use successful outputs while separately handling failures;
- classify retained failure evidence;
- construct retry sets;
- reconcile divergent immutable trees;
- score, filter, compare, or synthesize member results.

GIWRI may ship reusable ordinary Summons or authoring sugar for common cases such as require-all, require-any, resolved-fraction gates, or split-success/failure handling. Such helpers must consume the same Gather semantic outputs available to user-authored Summons and route through the same ordinary Summon result/output-policy machinery.

> **Any supplied population helper must be reproducible by an ordinary Summon from Gather-exposed semantic values.**

Gather remains a factual collector/projection layer. Meaning stays in the authored graph.
