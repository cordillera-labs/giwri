# Gather projection and materialization semantics

This document refines the Gather commitments in `control-execution-semantics.md` and the V1 authored surface in `authored-surface-schema.md`. It does not introduce a second join mechanism or a special execution language. It makes explicit the boundary between the engine-known Expansion population, authored Gather projection, and ordinary downstream input materialization.

## Core decomposition

> **Expansion defines who exists. Gather declares which facts about that population become data. Summons decide what those facts mean.**

A Gather is a **projection declaration** over one authoritative terminal `ExpansionInstance` population. It is not an acceptance policy, a winner selector, a reconciliation operator, or a control-flow node.

The engine has one canonical total population model. Gather authoring narrows that model into named semantic outputs. Downstream Summons consume those outputs through the ordinary `input` mechanism. A shell command therefore never needs to know how to dereference CAS identities.

```text
ExpansionInstance terminal population
        |
        v
canonical total population facts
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

Conceptually, each member carries the stable semantic facts needed for downstream population computation:

- mapped key and ordinal/addressing information;
- terminal disposition;
- the mapped semantic item information required to identify the member inside this Expansion population;
- one named resolution-value entry for every slot declared by the mapped Summon template, with `null` when that slot did not participate in an `ActivationResolution` for this member;
- one named retained-evidence entry for every declared template slot, with `null` when no retained candidate value exists for the relevant terminal attempt;
- the closed terminal/failure facts V1 exposes for population reasoning.

At population level the engine also knows exact cardinality, completeness, and deterministic disposition counts or equivalent derivable facts.

The semantic population and the complete provenance manifest remain distinct. Incidental run identities such as `ExpansionInstanceId`, `OccurrenceId`, `ActivationId`, `WakingId`, continuation identity, scheduler order, or wall-clock observations remain inspectable provenance by default rather than automatically becoming semantic Gather input. A workflow may explicitly project such observations later when its experiment genuinely depends on them.

> **Every authoritative member is represented. Unavailable semantic values are `null`; failed members do not disappear.**

## Semantic values are handles, not workflow-visible CAS addresses

The total population may internally identify immutable values by content digest, but the workflow-facing abstraction remains the declared semantic slot name and value kind.

A file/tree/collection reference inside the population is therefore an engine-known immutable semantic value, not a requirement that workflow code parse a raw digest and call into the CAS.

> **Workflow authors name semantic values; GIWRI resolves content identities.**

CAS presence is never ambient authority. A command cannot obtain an arbitrary stored value merely because it knows or guesses its digest.

## Gather options are projection choices

Gather options answer:

> **Which facts and semantic values from this authoritative population should become named downstream data?**

They may narrow the total source population by selecting, for example:

- one or more template output slots;
- terminal disposition and aggregate counts;
- mapped key/ordinal information;
- retained candidate evidence for selected slots;
- other members of the closed population vocabulary.

They do not answer whether the population is acceptable, what fraction is sufficient, which candidates are best, how divergent trees reconcile, or which control branch should run.

A lightweight decision Summon may need only `resolved/total` plus score-like result data. A failure evaluator may instead need terminal disposition plus retained workspace evidence. An experimental analysis may deliberately request a richer projection. These are different projections over the same underlying population facts, not different Gather semantics.

Facts not projected remain provenance/history rather than hidden semantic context.

## Named Gather outputs and downstream materialization

A Gather projection produces **named semantic output slots**. The Gather does not know or declare a particular consumer path.

A downstream Summon binds a Gather output through the same ordinary consumer-side `input` declaration used for any other semantic producer. That binding gives GIWRI the authority and instructions needed to resolve/materialize the referenced immutable values into that consumer's private execution view.

For a scalar/summary collection this may produce ordinary canonical JSON at the consumer target. For a projected population of file/tree values, the binding/materialization mechanism presents ordinary files/directories under a deterministic member-key layout appropriate to the declared semantic shape.

The command sees its normal process-visible execution view. It does not receive a requirement to dereference CAS addresses itself.

```text
results.summary
    -> input target /inputs/population.json

results.successful-workspaces
    -> input target /inputs/workspaces/
    -> GIWRI materializes the declared member tree values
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

Accordingly, the V0.0.1 parser should accept exactly this Gather output shape. Arbitrary Gather slot names or `file`/`tree` Gather-slot kinds would claim projection/materialization semantics the schema has not defined and therefore require a future `giwri_schema` version rather than permissive acceptance today.

The underlying total population model is richer than this first shorthand. Future schema versions may expose richer projection declarations and named materializable outputs without changing what an Expansion population means.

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
- classify failure evidence;
- construct retry sets;
- reconcile divergent immutable trees;
- score, filter, compare, or synthesize member results.

GIWRI may ship reusable ordinary Summons or authoring sugar for common cases such as require-all, require-any, resolved-fraction gates, or split-success/failure handling. Such helpers must consume the same Gather semantic outputs available to user-authored Summons and route through the same ordinary Summon result/output-policy machinery.

> **Any supplied population helper must be reproducible by an ordinary Summon from Gather-exposed semantic values.**

Gather remains a factual collector/projection layer. Meaning stays in the authored graph.
