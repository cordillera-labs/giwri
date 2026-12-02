# Operation messages and annotation provenance

**Status:** Accepted architecture semantics as of 2026-08-26. Exact CLI spelling, Ritual surface syntax, field encoding, size limits, and message-binding syntax remain unfrozen.

GIWRI authority-bearing operations should be able to carry an optional custom message supplied by a human, agent, service, or authored Ritual. These messages exist to preserve intent and explanation alongside immutable historical observations without becoming hidden effect-control semantics.

This document composes with [`principal-and-invocation-provenance.md`](principal-and-invocation-provenance.md), [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md), and the durable-record requirements in [`persistence-schema-freeze-requirements.md`](persistence-schema-freeze-requirements.md).

## Core law

> **An operation message explains an authority-bearing observation or effect. Its text is annotation, not an instruction to the operation.**

An operation message is therefore:

- optional;
- free-form authored text carried by an immutable value or supplied directly at invocation;
- immutable once recorded with the historical observation it annotates;
- provenance/annotation rather than a reason code, disposition, policy, selector, target, ancestry edge, or trust assertion;
- never interpreted by GIWRI to change effect mode, target, selection, disposition, or policy;
- never obtained from ambient workflow state.

Engine-generated diagnostics and structured outcome/reason fields remain separate. A custom message may explain why a principal requested an operation, but it must not substitute for machine-readable facts required to reconstruct what happened.

A declared workflow binding to a message is still ordinary dataflow. The source, availability, and exact immutable value of that binding participate in ordinary input resolution and causal history. What is non-control annotation is the **meaning of the message text**, not the existence of its declared dependency.

## Messages attach to observations, not immutable values

Preserved semantic content does not acquire a message merely because an operation that encountered it had one.

For example:

```text
TreeDigest R17
    <- preserved immutable value

PublishAttempt P9
    source = R17
    message = "publish benchmark winner"
```

The message belongs to `P9`, not to `R17`. Another Capture, Publish, Waking, or storage operation may refer to the same immutable value with a different message or no message at all.

Consequently, message text does not alter:

- immutable file/tree/content identity of unrelated values;
- the operational meaning of a Publish target or mode;
- Bloodline ancestry or Scion selection;
- terminal disposition or effect outcome;
- policy interpretation or trust assertions.

When a Ritual explicitly binds an immutable value into an operation's message slot, that binding is ordinary declared dataflow. It may therefore affect when the operation becomes eligible and appears in the exact resolved input/causal evidence for that operation. GIWRI must not pretend that a declared message dependency is absent merely because the consumed value is annotation.

A copied historical observation carries its recorded message with it because the message is part of that immutable observation's provenance. The observation still reconverges by its ordinary UUID identity, not by message equality.

## Direct invocation messages

A direct CLI/API/host invocation may supply an optional message for the authority-bearing operation it creates.

Conceptually:

```text
Capture C12
    principal = human H7
    invocation = direct CLI
    message = "before dependency upgrade"

BloodlineAdvance A18
    principal = agent A3
    invocation = direct CLI
    message = "promote candidate selected by overnight evaluation"
```

The principal and invocation model remains authoritative for who supplied the message. A configured default principal, session principal, explicit principal override, or authenticated principal is resolved according to [`principal-and-invocation-provenance.md`](principal-and-invocation-provenance.md).

Exact interface spelling is not frozen. A future CLI may use an affordance such as `--message`, but the architecture requires the capability rather than that spelling.

## Messages are local to the operation being annotated

A message supplied to one operation does not ambiently propagate into later causal descendants.

For example, a message on the command that starts a GraphInstance may annotate the GraphInstance-start observation, but it does not automatically become the message on every Waking, Capture, Advance, Publish, or other effect produced downstream.

> **Messages do not cascade through causal history unless a later operation explicitly carries or binds one.**

This prevents explanatory metadata from becoming an invisible ambient channel through the graph.

Composite porcelain commands may create several authoritative records. Their user-facing contract must state which authority observation(s) an invocation message annotates. The underlying primitive authority operations should remain independently message-capable rather than relying on one global command annotation.

## Ritual-declared external-transition messages

A Ritual may supply an optional message to an explicit authority-bearing engine transition such as Publish either as a literal or through an ordinary immutable binding.

A literal form is conceptually:

```text
Publish
    source = selected-workspace
    mode = merge
    message = "publish selected implementation after evaluation"
```

The authoring surface may elaborate that literal into an immutable text value bound to the operation's message input. Exact syntax is not frozen.

A dataflow form is conceptually:

```text
selected-message
    -> Publish.message
```

The message input should accept an immutable text-bearing content value, such as a declared text file/content blob whose bytes satisfy the message text contract. The exact value type, UTF-8 validation boundary, size limit, and whether the attempt stores the bytes inline or references the preserved content identity remain schema/interface details.

When the Publish operation creates a `PublishAttempt`, the attempt records the resolved message value/text together with provenance identifying its source:

- for a literal authored message, the pinned RitualRevision/Publish site;
- for a bound message, the ordinary producer resolution/value binding that supplied it;
- for a direct invocation message, the direct invocation/principal context.

The runtime principal that causes or executes the Publish is not automatically the author of a definition-declared or upstream-generated message. Message source provenance and Publish-operation authority provenance remain distinct.

Conceptually:

```text
PublishAttempt P9
    message value = FileDigest M7
    message source = selector.message resolution
    immediate cause = Waking W17
    principal = principal authorizing the Publish transition, where known
    executor = E8
```

These facts answer different questions and must remain separate.

## Ordinary dataflow is sufficient for generated messages

Generated workflow messages require no string interpolation language, ambient metadata channel, or message-specific computation mechanism.

A node may emit a text file/content blob as an ordinary declared output. That immutable output can be read by consumers, gathered, selected, and ultimately bound into an authority-bearing operation's message slot exactly like any other declared value.

For example, an implementation tournament may produce a distinct implementation and explanation from each competitor:

```text
agent A -> { workspace = WA, message = MA }
agent B -> { workspace = WB, message = MB }
agent C -> { workspace = WC, message = MC }
                    |
                  Gather
                    |
                 Select B
                    |
          +---------+---------+
          |                   |
     workspace = WB       message = MB
          |                   |
          +------> Publish <--+
```

The Gather population preserves each member's declared output values. A selector that chooses one member can expose both that member's workspace and its message as ordinary outputs. Publish then binds the selected workspace to its source input and the selected message value to its message input.

This has useful consequences:

- the winning message is addressable because it is an ordinary immutable output, not hidden metadata;
- selection of the workspace does not require GIWRI to invent a parallel message-selection mechanism;
- the exact message value consumed by Publish is reconstructable from ordinary resolved-input and Gather/selection provenance;
- retries and revenance follow the normal dataflow rules rather than a message-specific state machine;
- no ambient filesystem state, environment variable, scheduler fact, or "latest message" lookup is needed.

> **If a workflow computes an explanation, represent the explanation as data. Binding that data to an operation message is ordinary dataflow into an annotation role.**

## Definition identity and annotation dataflow

A literal message authored inside a Ritual is part of the exact authored document and therefore may change the exact authored document snapshot/RitualRevision observation when edited.

The literal text remains non-control annotation: changing only its words must not change Publish mode, target, selection rules, disposition, or effect policy.

A declared message **binding**, however, is part of the authored graph's causal/dataflow structure. Changing which producer supplies an operation's message may change the normalized authored Ritual because the dependency itself changed, even though the consumed text is not interpreted as effect-control semantics.

This distinction preserves both requirements:

- annotation text is not secretly executable policy;
- explicit dataflow remains real dataflow and is not erased from causal identity merely because its destination is an annotation slot.

## Applicable authority families

The generic capability should be available wherever a durable authority-bearing observation benefits from an operator/author explanation, including as appropriate:

- RitualRevision authoring/record observations;
- Bloodline Advance/reconciliation observations;
- tether-resolution and cross-Grimoire derivation/fork observations;
- GraphInstance-start or other explicit execution-start observations;
- Capture observations;
- Publish attempts and Waking-effect-authority observations;
- project-state Promotion/Advance;
- Interment/Resurrection;
- administrative archive/retention/effect observations where those later become durable authority records.

Not every internal implementation step needs a message. Preserve of a semantic value, ordinary materialization, hashing, storage lookup, and other non-authority mechanics do not acquire messages merely because they occur beneath a message-bearing command.

## Current M1 note fields are transitional

PR #16 already has operation-specific free-text `--note` / `provenance_note` support on some transitional Ritual history paths. That is compatible with this broader concept but is not the final generic surface.

The eventual history/authority migration should reconcile those operation-specific note fields with the generic operation-message model where their semantics are simply explanatory annotation. This decision does not require churning the transitional M1 CLI before the final authority records exist.

## Open implementation details

The following remain deliberately unfrozen:

- exact CLI option spelling and configuration/API transport;
- exact persisted field/type name;
- maximum length, UTF-8/text contract, and multiline handling;
- whether later independent annotations can be attached to an already-recorded observation without rewriting it;
- exact syntax for literal messages and ordinary message bindings in Ritual external transitions;
- display conventions for logs, history inspection, and machine-readable output.

These details must preserve the core boundary: messages are durable explanatory provenance attached to authority-bearing observations; workflow-generated messages are ordinary immutable dataflow into a dedicated annotation role, not hidden effect-control semantics.