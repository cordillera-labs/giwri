# Fractal Ritual Workspace experiment

**Status:** interaction prototype; non-normative with respect to execution semantics and production frontend architecture  
**Branch:** `experiment/fractal-ritual-workspace`  
**Baseline:** desktop workstation landed in PR #110  
**Primary question:** can GIWRI let the Ritual graph become the operator's spatial workspace without turning view layout into workflow semantics?

## Hypothesis

The current GUI doctrine says that the Ritual graph is the conjured machine and that panels are auxiliary apparitions. This experiment pushes that idea further:

> A selected computational object may become a local workspace when the operator enters it, while remaining the same canonical object in the same canonical graph.

The interaction model is **semantic zoom without semantic mutation**.

The first descent spine is deliberately narrow:

```text
Ritual
  -> Summon
      -> Activation
          -> Waking
```

Changing depth changes only the projection. It does not:

- create containment edges;
- rewrite authored topology;
- move a Summon into another Summon;
- mutate durable history;
- reinterpret a Waking as a child workflow;
- make window or pane geometry authoritative.

## Why this exists

The landed desktop baseline already corrected GIWRI away from permanent sidebars and toward a conjured workstation. The next question is whether the graph can become the workstation itself.

The useful idea borrowed from fractal workspace systems is not their visual styling. It is the ability to preserve spatial context while entering progressively more local working surfaces.

For GIWRI, that suggests:

- the Ritual remains the home coordinate system;
- entering a Summon reveals instruments around that Summon;
- entering an Activation reveals one semantic visit and its reuse/provenance context;
- entering a Waking reveals one physical attempt and its command/result/artifacts;
- returning outward collapses those instruments back into the graph;
- saved vantages alter emphasis without changing the object being viewed.

## Required anti-disorientation affordances

This prototype treats navigation safety as part of the experiment, not cleanup work.

It includes:

- a stable breadcrumb carrying canonical object identity;
- one-key / one-control return to the Ritual;
- a positional depth seal;
- visible projection-law text saying that view changes do not mutate topology;
- keyboard navigation for inward/outward movement;
- stable saved vantages instead of arbitrary app-page routes.

A fractal workspace that requires the operator to remember where they are has failed.

## Saved vantages

The prototype includes five presentation vantages:

- **Author** — authored/static structure emphasis;
- **Execute** — current/realized attempt emphasis;
- **Why** — provenance, reuse, and resolution emphasis;
- **Replay** — retained history / temporal-context emphasis;
- **Storage** — immutable artifact/value-reference emphasis.

These are view projections. They are not new GIWRI semantic modes and do not imply that the engine has special node-purpose types.

## Evidence boundary

The prototype uses a small synthetic fixture so the interaction can be tested without a backend.

Any Activation/Waking identities, outcomes, artifact digests, or provenance shown in this artifact are **illustrative prototype evidence**, not claims about a real retained GIWRI run.

The prototype must not be used as a source for protocol, persistence, or execution semantics.

## First acceptance questions

1. Does entering a Summon feel like focusing the same object rather than opening an unrelated modal?
2. Can an operator always answer "where am I?" from peripheral vision?
3. Does the Ritual remain mentally present at Activation and Waking depth?
4. Do saved vantages feel more useful than fixed application pages for this class of work?
5. Can local logs, provenance, values, and artifacts materialize around the focused object without becoming permanent SaaS panels?
6. Does returning outward feel like collapsing instrumentation back into the graph?
7. Does the interaction remain obviously view-only?
8. Is the anti-real GIWRI instrument grammar still legible when the primary structural metaphor becomes spatial depth?

## Explicit non-goals for this pass

- production Svelte/Tauri integration;
- arbitrary recursive pane management;
- persisted workspace layout;
- graph authoring by drag/drop;
- new execution semantics;
- real history queries;
- live telemetry;
- multi-monitor orchestration;
- proving that every GIWRI object should be spatially enterable.

The prototype should earn those questions before any of them enter the production architecture.
