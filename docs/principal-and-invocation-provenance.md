# Principal and invocation provenance

**Status:** Accepted architecture semantics as of 2026-08-26. Exact CLI spelling, configuration file layout, authentication mechanism, and physical record decomposition remain unfrozen.

GIWRI needs to answer several provenance questions that are easy to collapse accidentally:

1. **Which principal exercised authority for this operation?**
2. **How did that authority reach GIWRI?**
3. **What execution environment physically performed the operation?**
4. **Who or what originally authored or produced pre-existing content?**

These are different facts and must remain different dimensions.

This document refines the actor/origin requirement in [`persistence-schema-freeze-requirements.md`](persistence-schema-freeze-requirements.md) and composes with the existing `ExecutorInstanceId` model in [`execution-identity-and-environment.md`](execution-identity-and-environment.md). Optional explanatory messages on authority-bearing operations are specified separately in [`operation-message-semantics.md`](operation-message-semantics.md).

## Core law

> **Principal, invocation cause, executor, and content authorship/source provenance are independent dimensions. GIWRI must not infer one from another.**

In particular:

- the machine that executed an operation does not identify the person or agent that requested it;
- the CLI or API used to request an operation is not itself normally the principal;
- the principal that records or imports existing content is not thereby proven to be the author of that content;
- a workflow operation's immediate causal fact — a Waking for payload execution or a boundary Activation for engine-side Capture/Publish — is causal provenance, not proof that the human or agent that originally started the graph personally performed every downstream operation;
- preserved immutable content does not acquire an author merely because one principal happened to preserve it.

## Principal identity

A **principal** is the human or autonomous/software actor whose authority is being exercised for an operation.

The minimum semantic shape is:

```text
PrincipalRef
    kind: human | agent | service | unknown
    stable_id?: opaque scoped identity
    label?: descriptive metadata
```

The exact type and encoding of `stable_id` remain an implementation/schema decision. It must not require a real-world legal identity. Human-readable labels are metadata and may change without changing principal identity.

`tool` and `automation` are not principal kinds. A CLI binary, API client, shell, SDK, or other tool is normally an invocation mechanism used by a human, agent, or service principal. Likewise, "automation" describes an invocation cause (a cron job, a CI trigger, a webhook), not the type of entity exercising authority — the entity behind an automated invocation is still a human, agent, or service. If autonomous software genuinely acts as the authority-bearing actor, it should be represented as `agent` or `service` rather than by the transport or scheduling mechanism it used.

`unknown` is a valid result. GIWRI must prefer an explicit unknown principal over heuristic attribution.

## Principal profiles and default selection

Local GIWRI use should support configured principal profiles analogous in ergonomics to configured authorship identities in source-control tooling.

A GIWRI installation/user context may have:

```text
default principal: human H7 "alex"

named principals:
    agent A3 "codex"
    service S2 "nightly-eval"
```

These profiles belong to machine/user-local GIWRI configuration by default, not cloneable project history. Copying a project must not cause another operator to inherit somebody else's asserted principal identity.

The semantic selection precedence is frozen:

```text
explicit invocation principal
    overrides
session/invocation-context principal
    overrides
configured default principal
    otherwise
unknown
```

Exact command flags, environment variables, API headers, session mechanisms, and configuration keys are deliberately not frozen by this decision.

This lets a human use the configured default with no extra ceremony while an agent using the same CLI and same `ExecutorInstanceId` can explicitly select its own principal profile.

## Attribution strength

A selected principal is provenance evidence, but its strength depends on how the identity was established.

GIWRI must leave room to distinguish ordinary local assertion from stronger authenticated identity. Conceptually:

```text
PrincipalUse
    principal: PrincipalRef | unknown
    selection_source:
        invocation_override
        session_context
        configured_default
        unknown
    assurance:
        asserted
        authenticated
```

The exact enum spelling is not frozen. Authentication is not required for ordinary local V1 operation. A configured or explicitly selected profile is an assertion unless a future authentication mechanism establishes stronger evidence.

Therefore:

> **"Recorded as agent A3" does not mean "cryptographically proven to be agent A3" unless the provenance record says the identity was authenticated.**

## No human-versus-agent heuristics

GIWRI must not infer principal kind from incidental process behavior such as:

- whether stdin/stdout is attached to a TTY or PTY;
- parent-process name;
- shell versus direct process invocation;
- interactive versus scripted use;
- operating-system username;
- environment shape unrelated to an explicit GIWRI principal context;
- process timing or other behavioral guesses.

Humans can invoke scripts and agents can use terminals. These facts describe transport or execution context, not agency.

When no configured, delegated, explicit, or authenticated principal context exists, the principal is `unknown`.

## Executor identity remains separate

`ExecutorInstanceId` already identifies the pseudonymous GIWRI installation or execution environment that physically performs an operation. It is not a principal identity.

Two operations can therefore share one executor while having different principals:

```text
operation 1
    principal = human H7
    executor = E17

operation 2
    principal = agent A3
    executor = E17
```

Conversely, one principal may act through multiple executors.

The existing privacy rules for executor identity remain unchanged: executor identity belongs to executor-local GIWRI state and does not require IP addresses, MAC addresses, usernames, hardware serial numbers, or raw machine identifiers.

## Project attribution is a fifth, independent dimension

`ProjectId` — the project's own durable identity, minted by `giwri init` and declared in `giwri.toml` — answers a question none of principal, invocation cause, executor, or authorship answer: **which project was this authority exercised for?** It is a required member of `AuthorityContext`, the shared provenance envelope, so it rides beside `principal`, `invocation`, the optional `executor`, and the optional `message` on every authority-bearing observation rather than being inferred from any of them. Schema mechanics belong to [`persistence-schema-freeze-requirements.md`](persistence-schema-freeze-requirements.md) §3; this section states what the dimension means and where it reaches.

**It reaches every authority-bearing observation and nothing else.** All six history families (`Grimoire`, `RitualRevision`, `TetherResolution`, `Bloodline`, `BloodlineAdvance`, `GrimoireDerivation`) carry the envelope, and so do Capture, Publish, and boundary-failure in the engine — nine families in total, each reached through the one canonicalization rather than nine independent encoders. A `RitualRevision` recorded into a Grimoire consumed by three projects says which of them recorded it.

The execution families — `Waking`, `WakingResult`, `ActivationResolution`, `ReuseDecision`, `TerminalDisposition` — carry no provenance envelope and are not given one by this dimension. That is a deliberate boundary, not an oversight: **the project is attributed where authority is exercised, and everything downstream is caused by that.** An operator exercises authority by running `giwri`; the admission Capture that follows is authority-bearing and names the project. A Waking is not itself an exercise of authority, it is a consequence of one already recorded. Repeating the same fact on every consequence is exactly what treating durable history as an immutable causal fact graph rather than a record-per-fact ledger exists to avoid — see [`causal-history-and-convergence-semantics.md`](causal-history-and-convergence-semantics.md).

**Recovering a run's project is therefore a join, not a member read, and the join is honestly incomplete.** As of 2026-09-09, no `GraphInstance` record body exists, no `GraphInstanceId` is minted in production, and the admission Capture a run performs is durably indistinguishable from a hand-typed `giwri capture` — its cause is `direct`, carrying no execution identity at all. The strongest durable run correlator that exists is `ExecutionContinuationId`, shared by every boundary-caused record and every `Waking` body within one run. A run that performs at least one boundary Capture or Publish is attributable through that correlator, because each boundary crossing carries the attribution directly. A run that performs none is not attributable at all once the process exits. Closing that gap — a durable run-identity edge from an execution back to the authority that admitted it — is a separate decision with its own cost, and this dimension does not take it.

## Invocation and causal context

A principal says **who or what exercised authority**. Invocation/cause says **how and why this operation occurred**.

Conceptually an authority-bearing operation may carry causal context such as:

```text
DirectInvocation
    interface: cli | api | other

WorkflowInvocation
    graph_instance: GraphInstanceId
    activation: ActivationId
    waking: WakingId     # the Waking that caused a payload-mediated operation

BoundaryInvocation
    continuation: ExecutionContinuationId
    activation: ActivationId
                         # no Waking: an engine-side crossing creates none

ServiceInvocation
    service/request context where represented
```

Exact record shapes and interface vocabulary remain open.

The two workflow causes are separate shapes rather than one shape with an
optional `waking`, because they differ in more than that member. An engine-side
boundary Activation has no Waking *by law* — absence there is a fact about the
operation, not a gap in what was recorded — and it names the run by the
`ExecutionContinuationId` the engine actually mints. `GraphInstanceId` is the
graph-instance identity of the wider model; where an implementation has not
minted one, a boundary cause names the continuation rather than inventing a
graph-instance identity that nothing else in the run refers to. As implemented,
the two causes encode as `"cause": "workflow"` and `"cause": "boundary"`, and
the boundary cause is what `CaptureRecord` and `PublishAttempt` carry when an
Activation performed the crossing.

For workflow-caused actions, the immediate causal fact is the closest authoritative execution obligation that actually caused the operation. For payload-mediated activity that is a Waking; for an engine-side boundary Summon there is no Waking, so the boundary Activation is the immediate cause. GIWRI should retain that causal chain rather than flattening the event into a claim that the principal which originally started the graph personally performed every downstream action.

For example:

```text
Publish P9
    immediate cause = Activation A17 (Publish boundary Summon)
    executor = E8

GraphInstance G4
    initiating principal = human H3
```

A query can then answer separately:

```text
why did P9 happen?
    -> Publish Activation A17 in GraphInstance G4

who initiated the authority chain, where known?
    -> human H3

where was P9 performed?
    -> ExecutorInstance E8
```

This does not grant a Waking or boundary Activation ambient authority over GIWRI administrative/history operations. Existing capability and boundary-operation rules remain authoritative: workflow execution may exercise only authority explicitly granted by the workflow/host boundary.

## Preserve, Record, Capture, and Publish

Principal evidence attaches to historical operations where an authority-bearing observation or external transition is meaningful. It does not contaminate immutable value identity.

### Preserve

**Preserve** establishes that immutable semantic content exists durably under its content identity.

The preserved value itself has no principal or author merely because a particular process stored it. Alice, an agent, and a cluster worker preserving identical content still refer to one immutable content value.

If GIWRI later records physical storage attempts, replication attempts, administrative retention actions, or similar observations, those operation records may carry principal/executor provenance. The semantic content identity does not.

### Record

**Record** establishes an authoritative historical fact or reference.

Where a Record operation represents an authority-bearing human/agent/service decision, its principal is the principal that exercised **recording authority for that fact**. That does not automatically establish authorship of pre-existing content named by the fact.

For example, a human may record an imported RitualRevision whose source author remains unknown.

### Capture

**Capture** observes external mutable state, preserves the resulting immutable content, and records the observation.

The Capture observation should carry the principal that initiated or authorized the observation where known, plus its invocation/cause and executor as applicable. The GraphInstance-admission Capture is caused by instance admission; an explicit Capture Summon is caused by its boundary Activation. The external source/root/scope being observed is separate source provenance.

Two independent Captures may therefore have different principals and observation identities while referring to the same captured immutable tree.

### Publish

**Publish** applies selected immutable state to external mutable state as an engine-side external transition. It is not Waking effect authority.

A Publish-attempt record should distinguish:

- the principal that authorized/requested the transition, where known;
- the immediate invocation/causal context, including the boundary Activation for a Publish Summon;
- the `ExecutorInstanceId` that physically performed the attempt;
- the immutable source and captured destination/pre-state evidence required by the active Publish mode;
- the confirmed, failed, or `publish_ambiguous` outcome and any established progress evidence required by [`boundary-summon-semantics.md`](boundary-summon-semantics.md).

Principal identity does not replace Publish causality or executor identity. An optional Publish message is additional explanatory provenance under [`operation-message-semantics.md`](operation-message-semantics.md); its source must remain distinguishable between direct invocation and a message authored in the pinned Ritual definition.

## Authorship and imported content

Authorship/source provenance is not the same as the principal that happens to Record, Capture, or import content.

If a principal authors a Ritual through a GIWRI-mediated authoring operation, that operation may establish authoring provenance for the resulting RitualRevision because GIWRI observed the authoring act under that principal context.

If GIWRI merely encounters or imports pre-existing bytes, the recording/importing principal does not prove who authored them:

```text
agent authors through GIWRI authoring API
    -> authoring principal may be agent A3

human imports an existing file
    -> recording/import principal may be human H7
    -> content author remains unknown unless separate evidence establishes it
```

This follows the broader provenance law:

> **Observation of content or possession of content does not establish its prior causal history.**

Exact-content equality likewise remains correspondence rather than provenance.

## Direct CLI and agent use

The CLI is intentionally neutral about whether its caller is human or agentic.

A typical local human invocation may resolve through the configured default:

```text
principal = human H7
selection_source = configured_default
invocation = direct CLI
executor = E17
```

An agent using the same CLI on the same machine can explicitly select its own configured profile:

```text
principal = agent A3
selection_source = invocation_override or session_context
invocation = direct CLI
executor = E17
```

If neither has an explicit/configured principal context:

```text
principal = unknown
invocation = direct CLI
executor = E17
```

GIWRI does not guess.

## Schema consequences

The durable schema must leave room to preserve independently:

- principal identity/profile reference where known;
- how that principal was selected/asserted and, where applicable, authenticated;
- immediate invocation/causal context;
- `ExecutorInstanceId` where an executor physically performs the operation;
- operation-specific source/origin evidence;
- separate content authorship/provenance where genuinely known;
- UTC chronology and monotonic duration according to the timing model.

These fields need not appear on every semantic value or every record family. They belong where the operation's provenance is meaningful and must not contaminate content-derived identity.

## Unfrozen implementation details

The following remain deliberately open:

- exact `PrincipalId` encoding and scope;
- exact configuration file and profile syntax;
- exact CLI flag or environment/session spelling;
- API/authentication transport;
- whether principal profiles support aliases, organizations, or delegation chains in V1;
- exact physical record decomposition and normalization of principal-use evidence;
- how authentication/attestation is extended beyond ordinary local assertion;
- which low-level storage-administration events deserve independently recorded principal provenance.

These are implementation/schema details around a settled semantic model, not reasons to infer principal identity heuristically.

## Accepted laws

> **Principal, invocation cause, executor, and authorship/source provenance are separate facts.**

> **Principal selection precedence is explicit invocation context, then session context, then configured default, then unknown.**

> **Configured or explicitly selected principal identity is asserted provenance unless stronger authentication evidence says otherwise.**

> **GIWRI never infers human-versus-agent identity from incidental process behavior.**

> **Preserving content does not assign authorship; recording or importing content does not prove its prior author.**

> **A project is attributed where authority is exercised, and everything downstream is caused by that.**

> **Attribution is not authorization.** A `ProjectId` is a claim in an authored file that whoever holds the project may edit. That is sound evidence for statistics — attribution occasionally wrong degrades an average, and the party editing it is the party whose data it is — and it is never a basis for an access decision. Enforcement, if ever built, belongs to whatever serves a shared store, and it must treat the identity as a label to verify rather than a credential to trust.
