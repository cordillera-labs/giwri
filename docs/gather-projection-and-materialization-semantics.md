# Gather projection and materialization semantics

This document refines the Gather commitments in `control-execution-semantics.md` and the V1 authored surface in `authored-surface-schema.md`. It does not introduce a second join mechanism or a special execution language. It makes explicit the boundary between the engine-known Expansion population, authored Gather projection, ordinary downstream input materialization, and provenance-only observation identity.

## Core decomposition

> **Expansion defines who exists. Gather declares which facts about that population become data. Summons decide what those facts mean.**

A Gather is a **projection declaration** over one authoritative terminal `ExpansionInstance` population. It is not a winner selector or a reconciliation operator. Under the consumer-declared surface a Gather may additionally declare **count outcomes**, which make it a cohort gate (see [Gather completion and outcomes](#gather-completion-and-outcomes)); that is the only acceptance judgment it can make.

**Runtime status (2026-12-28).** Expansion and Gather run on the `giwri_schema = "0.6.0"` surface. [mapped expansion runtime semantics](mapped-expansion-runtime-semantics.md) fixes the runtime contract, including the directory a Gather's consumer reads, and supersedes this document where the two describe the default projection.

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

"Total" here means that every semantic choice which matters to the population has one canonical representation. In particular, membership is exhaustive and each template resolution/candidate-evidence slot has an explicit value or `null`. It does **not** require every derivable aggregate or empty collection to be serialized if the eventual canonical record schema defines one unique omitted/derived representation for that fact.

Conceptually, each member carries the stable semantic facts needed for downstream population computation:

- mapped key and ordinal/addressing information only where those are part of the semantic population vocabulary;
- the mapped semantic item that drove the member Activation;
- terminal disposition and its registered typed semantic detail;
- one named resolution-value entry for every slot declared by the mapped Summon template, with `null` when that slot did not participate in an `ActivationResolution` for this member;
- one named retained candidate-evidence entry for every declared template slot, with `null` when no retained candidate value exists for the relevant terminal attempt;
- the other closed terminal facts V1 deliberately exposes for population reasoning.

At population level the engine also knows exact authoritative cardinality/completeness and deterministic disposition counts or equivalent derivable facts.

> **Every authoritative member is represented. Unavailable resolution/candidate-evidence values are `null`; failed members do not disappear.**

## Semantic population and provenance are different identity layers

The `GatherPopulation` semantic value is content-addressed. Incidental observation identities are not part of that content by default.

The semantic population therefore does not carry `ExpansionInstanceId`, `MappedOccurrenceId`, `ActivationId`, `WakingId`, continuation identity, executor/scheduler identity, wall-clock observations, or another runtime observation identifier. It also does not carry the authored expansion-site name merely to identify where the value happened to arise. Two distinct sites or visits that produce the same canonical semantic population are allowed to converge to the same population content identity.

The separate UUIDv7 provenance manifest owns those observation-specific relationships. It identifies the `ExpansionInstance` and authored site, occurrences, Activations, Wakings/results, timing/origin facts, and the authoritative semantic records from which the population value is reconstructed.

The association is one-way in semantic payload: the provenance manifest authoritatively references the `GatherPopulation` content identity, while the pure-content `GatherPopulation` does not contain a provenance-manifest UUID. Reverse lookup from a population digest to one or more observing manifests is a derived index/query. This is required for convergence: several independent observations may legitimately reference one identical population value.

The association records atomically after referenced semantic content is durable. If the same population content already exists, a later observation records a new manifest→population association rather than manufacturing a second semantic value or mutating the population to point back at the new observation.

> **Source linkage explains where a population was observed. It is not part of what the population value is.**

The authored expansion-site reference is source/structural linkage; runtime UUIDs such as `ExpansionInstanceId` and `WakingId` are observation identities. Both belong in provenance by default, but they are different identity roles.

A workflow may deliberately bind provenance when observation identity, source linkage, or timing itself is experimental input. Doing so intentionally makes those observations semantic to that downstream Activation; they are never ambient Gather context.

## Reconstructability means provenance plus its authoritative record closure

The provenance manifest does not need to duplicate every semantic fact present in the population. Instead it must identify enough authoritative history to reconstruct those facts deterministically: the Expansion membership, mapped items, member Activations/resolutions or terminal facts, Wakings/results where needed, and retained immutable candidate evidence.

A conformance reconstruction therefore starts from the manifest **plus the authoritative record closure it references**. Recomputing the semantic population from that closure must produce byte-identical canonical `GatherPopulation` content. This is stronger and less duplicative than requiring the manifest payload itself to repeat every semantic value reference.

## Candidate-slot evidence and terminal-detail evidence are distinct

A retained candidate file/tree/collection corresponding to a declared template slot can be a fact an authored Gather projection legitimately exposes to downstream computation. Its immutable semantic value reference therefore belongs in the semantic population's exhaustive candidate-evidence map when retained, with `null` when it was not.

The identity of the `Waking`/`WakingResult` that produced that candidate belongs to the provenance manifest. This distinction keeps failure-evaluation workflows expressible without contaminating ordinary population identity with incidental execution UUIDs.

Terminal/disposition detail is a separate typed layer. Process outcome facts, contract-validation details, structured abandonment/skip reason, or other registered terminal evidence may participate in `disposition_detail` without being declared-slot candidate values. Implementations must not duplicate one immutable candidate-slot evidence reference in both the exhaustive candidate-evidence map and terminal detail merely because that value helped classify the outcome.

This refines the earlier shorthand in `persistence-schema-freeze-requirements.md` §15: the provenance manifest owns the **observation provenance** of retained evidence; the immutable retained candidate-evidence **content reference** is semantic population data when present; and registered terminal-detail evidence occupies its own typed semantic detail vocabulary.

Retention/residency administration must not rewrite population meaning. Once the authoritative population references an immutable retained-evidence value, later Archive/Evict/Reclaim state may change where or whether payload bytes remain physically resident, but not the logical content reference or the already-recorded population identity. Physical unavailability is storage state, not retroactive semantic absence.

## Observation timestamps do not contaminate semantic population identity

Authoritative runtime disposition/history records may carry wall-clock timestamps and other chronology evidence. `GatherPopulation` carries the semantic terminal disposition and semantic typed detail, not the timestamp at which that disposition was observed. Otherwise two semantically identical populations observed at different times could not converge.

The same rule applies to executor identity, scheduler order, Waking IDs, and other observation-local facts. They remain provenance unless explicitly projected as experimental input.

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
- terminal disposition, typed terminal detail, and aggregate counts;
- mapped semantic item data;
- mapped key/ordinal information where ordering/addressing is deliberately semantic;
- retained candidate evidence for selected slots;
- other members of the closed population vocabulary.

They do not answer which candidates are best, how divergent trees reconcile, or what a consumer should do. Whether a count threshold holds is a separate, declared Gather outcome (below), not a projection option.

A lightweight decision Summon may need only `resolved/total` plus score-like result data. A failure evaluator may instead need the mapped item, terminal disposition/detail, and retained workspace evidence. An experimental analysis may deliberately request a richer projection. These are different projections over the same underlying population facts, not different Gather semantics.

Facts not projected remain historical/provenance information rather than hidden semantic context for the consumer.

## Ordering is provenance

Mapped occurrence identity and source ordinal are not semantic population identity. The population is a canonical multiset of member records ordered by their own bytes, as [`gather-population-record-encoding.md`](gather-population-record-encoding.md) settles, so incidental ordering never affects reuse. If a workflow deliberately consumes order, the mapped item carries it and it thereby becomes semantic to that consumer.

## Named Gather outputs and downstream materialization

A Gather projection produces **named semantic output slots**. The Gather does not know or declare a particular consumer path.

A downstream Summon binds a Gather output through the same ordinary consumer-side `input` declaration used for any other semantic producer. That binding gives GIWRI the authority and instructions needed to resolve/materialize the referenced immutable values into that consumer's private execution view.

The `population` output materializes as one directory: a canonical `index.json` and one numbered folder per member. [`mapped-expansion-runtime-semantics.md`](mapped-expansion-runtime-semantics.md) fixes that layout.

The command sees its normal process-visible execution view. It does not receive a requirement to dereference CAS addresses itself.

```text
results.summary
    -> input target /inputs/population.json

results.failed-workspaces
    -> input target /inputs/workspaces/
    -> GIWRI materializes the declared retained tree values
```

The exact richer projection/materialization syntax beyond the current surface remains subject to schema evolution, but the authority boundary is settled now:

> **Gather projects an Expansion population into named semantic outputs. Consumer input bindings determine how those outputs are materialized into downstream execution views.**

## Authored Gather surface

The authored Gather remains intentionally small:

```toml
[ritual.gather.results]
expansion   = "runs"
member-slot = "result"
```

`member-slot` is the first projection shorthand: it selects one declared template slot for the population projection. `population` is the one Gather output of this schema version. It is produced by the engine under that name, so a Gather declares no slots, and it is its own value rather than a `collection` slot: a consumer reads it as a directory, and an Expansion cannot map it.

**[Settled 2026-12-30, owner decision]** The `slots.population = { kind = "collection" }` line every Gather once had to carry is gone: it admitted one spelling, and named the wrong kind. An authored document that has it is refused; recorded text that has it still reads as the same definition. A `slots` table returns only with a projection that gives an author something to choose.

The underlying total population model is richer than this first shorthand. Future schema versions may expose richer projection declarations and named materializable outputs without changing what an Expansion population means.

**[Settled 2026-12-28, owner decision]** The `population` output is not a minimal projection of successful values. Its index carries every member's key, disposition, detail, and outcomes, so a failed or cancelled member stays visible to the reader, and all of those facts participate in that reader's reuse identity. A future projection may expose further facts, such as retained candidate evidence or the mapped item, and its consumers then depend on those.

## Gather completion and outcomes

Gather closes only when every authoritative Expansion member is terminal. When a Gather projection is authoritatively recorded, its named semantic output slots are resolved, and consumers that read them through ordinary `input` become admissible like readers of any other resolved producer. A Gather never names its consumers.

A Gather may declare count outcomes in the shared cohort vocabulary (plan §4.7): `at-least`, `fewer-than`, `all`, `any`, and `"vacuous"`, over criteria naming authored member labels or `{ disposition = … }` atoms. Its cohort result is then one disposition, `resolved`, plus the **set** of every declared outcome that holds — possibly empty — evaluated once every member has settled. Consumers test membership with `when = { producer = "<gather>", outcome = "<label>" }`, and `<gather>.disposition` delivers the order-free cohort body `{ outcomes, n, schema }`. Each member occurrence counts once per criterion, however many of its labels match, and the full frozen membership is the denominator. A Gather whose expansion is a member of a fail-fast group may not declare outcomes. Richer population logic stays in an ordinary Summon over the Gather outputs.

Mixed fan-in is the ordinary consumer-declared join: a downstream Summon is admitted once each of its required inputs has resolved, the Gather's among them (plan §5.3). A conditionally selected Expansion/Gather branch joins only on the selected Gather's complete population, including a genuine zero-member one, as [conditional outcomes and causal eligibility](conditional-outcomes-and-causal-eligibility.md) §4 states.

## Population interpretation remains ordinary computation

A downstream Summon may implement arbitrary deterministic or agentic logic over Gather outputs, including:

- require every member to have resolved;
- require at least one member to have resolved;
- require a fraction/count threshold;
- select top-k results;
- use successful outputs while separately handling failures;
- classify retained candidate evidence and typed terminal evidence;
- construct retry sets;
- reconcile divergent immutable trees;
- score, filter, compare, or synthesize member results.

Common count thresholds (require-all, require-any, a resolved fraction) are expressible directly as Gather count outcomes. Any further helper GIWRI may ship must consume the same Gather semantic outputs available to user-authored Summons, and declare its own outcomes like any ordinary Summon.

> **Any supplied population helper must be reproducible by an ordinary Summon from Gather-exposed semantic values.**

Gather remains a factual collector/projection layer. Meaning stays in the authored graph.
