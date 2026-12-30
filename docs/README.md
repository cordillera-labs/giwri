# Documentation

Start with [Using GIWRI](using-giwri.md) and the [examples](../examples/README.md).
The rest are design documents: they define how GIWRI must behave and why, and
are written for people changing it.

## Using it

- [Using GIWRI](using-giwri.md)
- [Every key a Ritual can use](authored-surface-schema.md)
- [Command output and `--json`](cli-presentation-and-machine-contract.md)
- [Installing and host setup](packaging-and-host-integration.md)
- [Composing Rituals from several files](ritual-composition-and-alcoves.md)
- [Definition history](definition-revision-store.md)
- [Desktop application](../apps/giwri-desktop/README.md)

## Understanding the design

- [Technical specification](technical-spec.md), the best single overview
- [Control flow and execution](control-execution-semantics.md)
- [Fan-out and gather](mapped-expansion-runtime-semantics.md)
- [Storage and private file views](storage-and-execution-view-semantics.md)
- [Sandbox](execution-sandbox-isolation.md)
- [Capture and Publish](boundary-summon-semantics.md)
- [Recorded history and causality](causal-history-and-convergence-semantics.md)
- [Glossary](../GLOSSARY.md)

[`CLAUDE.md`](../CLAUDE.md#authoritative-documents) lists every design document by subject.

## Working on it

- [Roadmap](roadmap.md)
- [Engineering rules](engineering-rules.md) and [contributing](../CONTRIBUTING.md)
- [Deferred work](../DEFERRED.md)
- [User stories](user-stories.md)

## Background

- [Research notes](research/README.md) behind the design
- [Lore](lore.md)
