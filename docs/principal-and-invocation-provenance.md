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
- a workflow Waking that immediately causes an effect is causal provenance, not proof that the human or agent that originally started the graph personally performed the effect;
- preserved immutable content does not acquire an author merely because one principal happened to preserve it.

## Principal identity

A **principal** is the human or autonomous/software actor whose authority is being exercised for an operation.

The minimum semantic shape is:

```text
PrincipalRef
    kind: human | agent | service | automation | unknown
    stable_id?: opaque scoped identity
    label?: descriptive metadata
```

The exact type and encoding of `stable_id` remain an implementation/schema decision. It must not require a real-world legal identity. Human-readable labels are metadata and may change without changing principal identity.

`tool` is not a principal kind. A CLI binary, API client, shell, SDK, or other tool is normally an invocation mechanism used by a human, agent, service, or automation principal. If autonomous software genuinely acts as the authority-bearing actor, it should be represented by the appropriate software-principal kind rather than by the transport it used.

`unknown` is a valid result. GIWRI must prefer an explicit unknown principal over heuristic attribution.

## Principal profiles and default selection

Local GIWRI use should support configured principal profiles analogous in ergonomics to configured authorship identities in source-control tooling.

A GIWRI installation/user context may have:

```text
default principal: human H7 "alex"

named principals:
    agent A3 "codex"
    automation S2 "nightly-eval"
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

## Invocation and causal context

A principal says **who or what exercised authority**. Invocation/cause says **how and why this operation occurred**.

Conceptually an authority-bearing operation may carry causal context such as:

```text
DirectInvocation
    interface: cli | api | other

WorkflowInvocation
    graph_instance: GraphInstanceId
    activation: ActivationId
    waking: WakingId

ServiceInvocation
    service/request context where represented
```

Exact record shapes and interface vocabulary remain open.

For workflow-caused actions, the Waking is the immediate causal fact. GIWRI should retain that causal chain rather than flattening the event into a claim that the principal which originally started the graph personally performed every downstream action.

For example:

```text
Publish P9
    immediate cause = Waking W17
    executor = E8

GraphInstance G4
    initiating principal = human H3
```

A query can then answer separately:

```text
why did P9 happen?
    -> Waking W17 in GraphInstance G4

who initiated the authority chain, where known?
    -> human H3

where was P9 performed?
    -> ExecutorInstance E8
```

This does not grant a Waking ambient authority over GIWRI administrative/history operations. Existing capability rules remain authoritative: workflow execution may exercise only authority explicitly granted by the workflow/host boundary.

## Preserve, Record, Capture, and Publish

Principal evidence attaches to historical operations where an authority-bearing observation or effect is meaningful. It does not contaminate immutable value identity.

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

The Capture observation should carry the principal that initiated or authorized the observation where known, plus its invocation/cause and executor as applicable. The external source/root/scope being observed is separate source provenance.

Two independent Captures may therefore have different principals and observation identities while referring to the same captured immutable tree.

### Publish

**Publish** applies selected immutable state to external mutable state and is an explicit effect.

A Publish/effect-attempt record should distinguish:

- the principal that authorized/requested the effect, where known;
- the immediate invocation/causal context;
- the `ExecutorInstanceId` that physically performed the attempt;
- the immutable source and captured destination/pre-state evidence required by Publish semantics.

Principal identity does not replace effect causality or executor identity. An optional Publish message is additional explanatory provenance under [`operation-message-semantics.md`](operation-message-semantics.md); its source must remain distinguishable between direct invocation and a message authored in the pinned Ritual definition.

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
selection source = configured default
executor = E17
invocation = direct CLI
```

An agent on the same machine may explicitly select another profile:

```text
principal = agent A3
selection source = invocation override
executor = E17
invocation = direct CLI
```

Both operations may share the same executor because machine identity and principal identity answer different questions.

A CLI/process without principal context records:

```text
principal = unknown
executor = E17
invocation = direct CLI
```

GIWRI must not "improve" that evidence by guessing.

## Workflow execution and delegated causality

When a workflow execution causes later events, GIWRI should retain the causal chain rather than copying one initiating principal onto every descendant as if that principal directly performed each operation.

A GraphInstance may record an initiating principal where known. A later Waking has its own executor identity and may produce ordinary Waking/Activation facts under the GraphInstance's causal authority. A later explicit effect such as Publish additionally records its immediate Waking/Activation/GraphInstance provenance and whichever principal/effect-authorization evidence the final capability model requires.

This preserves useful distinctions such as:

```text
human H3 starts GraphInstance G4
    -> agent/tool Summon executes as Waking W17 on executor E8
        -> W17 causes PublishAttempt P9
```

without reducing the chain to either "H3 personally published this" or "E8 authored this effect."

## Relationship to authorship and history records

The eventual history schema may use the same principal model across multiple authority-event families, including:

- RitualRevision authoring observations;
- Bloodline Advance/reconciliation observations;
- Capture observations;
- Publish/effect attempts;
- project-state Promotion/Interment/Resurrection;
- tether-resolution and cross-Grimoire derivation records;
- explicit administrative retention/archive operations where attribution is useful.

This does not require each record family to duplicate the entire principal record. Exact normalization/reference structure remains open.

## Open implementation details

The following remain deliberately unfrozen:

- exact durable `PrincipalRef` / `PrincipalUse` field names and encodings;
- whether stable principal IDs are installation-scoped, user-profile-scoped, organization-scoped, or support several namespaces;
- exact local configuration file and profile syntax;
- exact CLI flag, environment/session transport, API header, or credential mechanism;
- authentication/signing mechanisms and trust roots;
- which authority records embed principal-use evidence directly versus reference a shared invocation/causal record;
- how principal identity is displayed and queried;
- exact integration with future GraphInstance and effect-attempt records.

These details may evolve behind the frozen semantic laws above.
