# Boundary Summons and expansion templates

**Status:** accepted implementation decision for Boundary Summons 0.3.0, 2026-09-01  
**Scope:** whether explicit Capture and Publish Summons may be expansion templates, and the resulting `GatherPopulation` schema consequence  
**Consumes:** `docs/boundary-summon-semantics.md`, `docs/state-transition-and-dataflow-semantics.md`, and the frozen `GatherPopulation` schema-1 terminal-disposition encoding

**Still in force on the 0.6 surface (2026-11-27).** `giwri_schema = "0.6.0"` validation refuses a boundary Summon as an expansion template too. The consumer-declared admission plan (§4.9) gives the runtime Expansion/Gather a new schema-2 population layout, which records `cancelled` and outcome labels; lifting this restriction still requires the explicit reopening decision below, not merely that layout. Expansion and Gather have run on 0.6 since 2026-12-28, under this restriction.

**Schema 2 (2026-12-28).** `GatherPopulation` schema 1 is retired and schema 2 is the live encoding. It has no Publish disposition either, so this prohibition stands unchanged.

## Decision

In `giwri_schema = "0.3.0"`, **Capture and Publish Summons may not be expansion templates**.

Ordinary command Summons retain the existing expansion-template surface. A boundary Summon is valid as an ordinary entry or later statically declared graph node, but the definition/graph layer must refuse any authored shape that would place a Capture or Publish action in an expansion template.

This restriction is part of the 0.3.0 boundary surface, not an inference from executor limitations.

## Why

The generic terminal-disposition vocabulary now contains `publish_ambiguous`, while the frozen `GatherPopulation` schema-1 encoding predates that disposition. Allowing Publish templates would therefore require one of two incorrect outcomes:

1. silently extending schema 1 with a seventh disposition, changing a frozen canonical encoding without its required version/domain evolution; or
2. permitting a template whose realized population cannot represent every terminal outcome the action is allowed to produce.

Neither is acceptable.

Capture templates also add no necessary 0.3.0 capability. Explicit Capture remains available at any statically declared causal position and performs a fresh observation per Activation. Dynamic multiplicity can be revisited together with the population-record evolution rather than coupling mutable-boundary semantics to that schema change now.

Keeping both boundary action kinds out of expansion templates gives the 0.3.0 surface one simple law and avoids asymmetric template rules between Capture and Publish.

## Consequence for persistence

`GatherPopulation` schema 1 remains byte-for-byte unchanged. It continues to encode only the terminal-disposition set for action kinds that may participate in expansion populations under that schema.

`publish_ambiguous` belongs to generic Activation/terminal-disposition persistence and Publish inspection, but no schema-1 GatherPopulation can contain a Publish Activation because Publish cannot be an expansion template in 0.3.0.

No GatherPopulation codec/version bump is therefore part of Boundary Summons 0.3.0.

## Reopening condition

Boundary Summons may become expansion templates only through a later explicit surface decision that:

- evolves the GatherPopulation disposition encoding under its documented version/domain-evolution law;
- defines how boundary executor locality and mutable-state observations interact with mapped activation cardinality; and
- adds red-first parser/graph/persistence tests before the restriction is removed.

Until then, accepting a boundary action as an expansion template is a definition/graph error, not a runtime refusal.
