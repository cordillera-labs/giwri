# Operation messages and annotation provenance

**Status:** Accepted architecture semantics as of 2026-08-26. Exact CLI spelling, Ritual surface syntax, field encoding, size limits, and dynamic-message syntax remain unfrozen.

GIWRI authority-bearing operations should be able to carry an optional custom message supplied by a human, agent, service, automation, or authored Ritual. These messages exist to preserve intent and explanation alongside immutable historical observations without becoming hidden execution semantics.

This document composes with [`principal-and-invocation-provenance.md`](principal-and-invocation-provenance.md), [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md), and the durable-record requirements in [`persistence-schema-freeze-requirements.md`](persistence-schema-freeze-requirements.md).

## Core law

> **An operation message explains an authority-bearing observation or effect. It does not change the operation's semantic meaning.**

An operation message is therefore:

- optional;
- free-form authored text;
- immutable once recorded with the historical observation it annotates;
- provenance/annotation rather than control data;
- never interpreted as a reason code, disposition, policy, selector, target, ancestry edge, or trust assertion;
- never an implicit workflow input.

Engine-generated diagnostics and structured outcome/reason fields remain separate. A custom message may explain why a principal requested an operation, but it must not substitute for machine-readable facts required to reconstruct what happened.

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

Consequently, operation messages do not affect:

- immutable file/tree/content identity;
- normalized semantic value identity;
- Ritual dataflow values;
- Activation input resolution;
- reuse/substitution eligibility;
- Bloodline ancestry or Scion selection;
- Publish target/mode/effect semantics;
- terminal disposition or effect outcome.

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

> **Messages do not cascade through causal history unless a later operation explicitly carries one.**

This prevents explanatory metadata from becoming an invisible ambient channel through the graph.

Composite porcelain commands may create several authoritative records. Their user-facing contract must state which authority observation(s) an invocation message annotates. The underlying primitive authority operations should remain independently message-capable rather than relying on one global command annotation.

## Ritual-declared effect messages

A Ritual may declare an optional message on an explicit authority-bearing infrastructure effect such as Publish.

Conceptually:

```text
Publish
    source = selected-workspace
    mode = merge
    message = "publish selected implementation after evaluation"
```

When that effect creates a `PublishAttempt`, the attempt records the message together with provenance identifying the pinned RitualRevision/effect site from which the message came.

The runtime principal that causes or executes the Publish is not automatically the author of a definition-declared message. The message was authored as part of the Ritual definition; its authorship provenance therefore follows the RitualRevision authoring history where known.

Conceptually:

```text
PublishAttempt P9
    message = "publish selected implementation after evaluation"
    message source = pinned RitualRevision / Publish site
    immediate cause = Waking W17
    principal = principal exercising effect authority, where known
    executor = E8
```

These facts answer different questions and must remain separate.

## Definition identity and non-semantic annotation

A message authored inside a Ritual is part of the exact authored document and therefore may change the exact authored document snapshot/RitualRevision observation when edited.

However, an operation message is explicitly **non-execution-semantic annotation**. Changing only a message must not change the operational meaning of a Publish/effect, its dataflow contract, or its reuse/effect policy.

The eventual authoring/schema representation must therefore place operation messages in an annotation/metadata role that can be excluded from execution-semantic identity and reuse envelopes while still remaining preserved in exact authored definition history.

This is the same general separation GIWRI already makes between exact authored bytes and the semantic identities derived from the portions of the document that govern execution.

## Dynamic messages require explicit dataflow

V1 need only support literal authored messages for Ritual-declared effects.

If GIWRI later permits a message to be computed from workflow values, those values must enter through ordinary explicit immutable bindings. Dynamic messages must not gain access to ambient filesystem state, process environment, scheduler state, "latest" values, or hidden string interpolation that bypasses normal dataflow.

Conceptually:

```text
report-title output
    -> explicit message binding
    -> PublishAttempt.message
```

Even then, the message remains annotation rather than effect-control semantics unless a future feature explicitly promotes some structured value into a separately declared semantic role.

## Applicable authority families

The generic capability should be available wherever a durable authority-bearing observation benefits from an operator/author explanation, including as appropriate:

- RitualRevision authoring/record observations;
- Bloodline Advance/reconciliation observations;
- tether-resolution and cross-Grimoire derivation/fork observations;
- GraphInstance-start or other explicit execution-start observations;
- Capture observations;
- Publish/effect attempts;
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
- maximum length and multiline handling;
- whether later independent annotations can be attached to an already-recorded observation without rewriting it;
- exact syntax for literal messages in Ritual effects;
- any future explicit-dataflow dynamic-message mechanism;
- display conventions for logs, history inspection, and machine-readable output.

These details must preserve the core boundary: messages are durable explanatory provenance attached to authority-bearing observations, never hidden execution semantics.