# ACP Summon semantics

> **Historical / superseded proposal (2026-10-08).** This document is retained as design evidence, **not** an active normative direction. Its proposal for a fourth kernel-executed `acp` Summon kind, engine-owned ACP session observations, and ACP-specific lifecycle semantics has been superseded by the authoring-only Agent Summon direction. The successor documents are [Agent Summon elaboration](https://github.com/cordillera-labs/giwri/blob/docs/agent-summon-elaboration-proposal/docs/agent-summon-elaboration.md) and its [ACP reconciliation matrix](https://github.com/cordillera-labs/giwri/blob/docs/agent-summon-elaboration-proposal/docs/acp-summon-reconciliation.md). Their disposition of this document's sections is deliberate: preserve session/frontier/authority safety insights, move protocol handling to Runtime-contained harness adapters, reject agent-specific execution kernel paths.

**Do not merge or implement the fourth-Summon-kind design in this file unchanged.**

**Status:** architecture decision draft, 2026-09-13; not implemented  
**Scope:** a first-class ACP Summon kind; ACP Waking lifecycle; session continuation; the separation of artifact context from conversational context; Runtime, effect-authority, resource, secret/profile, permission, evidence, retry/revenance, and remote-executor consequences  
**Non-goals:** defining an agent-role ontology; choosing one ACP provider or adapter implementation; freezing an ACP protocol version globally; reimplementing Claude Code, Codex, or another agent harness; defining hosted-provider agent APIs that do not speak ACP; freezing exact TOML spelling; defining ACP session fork semantics before the external protocol and adapters can support them honestly; turning model tokens, provider credits, or dollar cost into generic GIWRI resources

The central architecture laws are:

> **ACP is an execution protocol, not a workflow role. GIWRI gains an `acp` Summon because ACP has a materially different execution contract from a one-shot command, not because agents are privileged graph nodes.**

> **Artifact context and conversational session context are independent. Execution ancestry does not imply inheritance of either. A Ritual must select each explicitly.**

> **An ACP session is mutable external execution state. GIWRI records immutable observations of that state and explicit continuation causality; it does not pretend a provider session is an immutable CAS value.**

> **ACP never widens a Waking's authority. Filesystem, Runtime, effect, resource, and secret authority remain GIWRI authority even when an ACP client, adapter, or agent asks to use them.**

> **Credentials, provider profile state, refresh material, and provider-native session handles are engine/executor authority, not workflow paths. A Ritual never mounts a harness home directory merely to authenticate or resume an agent.**

> **A requested continuation that cannot be established fails closed. GIWRI never silently converts “continue this session” into “start fresh.”**

---

## 0. Reconciliation and precedence

This document deliberately extends the currently implemented Summon algebra. The current `0.3.1` Ritual-domain surface accepts exactly three mutually exclusive Summon kinds — `command`, `capture`, and `publish` — and existing validation/tests state that fact explicitly. This architecture adds a fourth kind:

```text
Summon
  command   one-shot process execution
  acp       stateful typed agent-protocol execution
  capture   mutable -> immutable engine-side boundary observation
  publish   immutable -> mutable engine-side boundary application
```

The extension does **not** create an `agent` Summon. GIWRI remains semantically opaque to workflow purpose. A coder, planner, reviewer, evaluator, optimizer, compiler-driving agent, or natural-language interface may all use ACP, and none becomes an engine ontology category merely because ACP is involved.

Where existing documents call Runtime selection, inputs, bindings, timeout, retry, `ambiguous_retry`, reuse, or related fields “command-only,” interpret that wording as describing the current implemented surface, not as a permanent semantic law that only argv execution may have a Waking envelope. Capture and Publish remain engine-side boundary Summons with no Waking. ACP joins command execution as a **Waking-producing** Summon kind and therefore composes with the ordinary Waking execution envelope where the semantics apply.

This document does not alter the established meanings of:

- Summon, Activation, Waking, retry, and revenance;
- immutable input/dataflow resolution;
- `read` / `edit` / `create` / `scratch` filesystem bindings;
- Runtime definition and Runtime realization;
- Waking effect authority;
- secret requirements and engine-private secret resolution;
- finite `EffectiveResourceCeilings`;
- Capture/Publish boundary semantics;
- exact substitution versus fresh execution with selected prior evidence;
- the immutable causal fact history.

It adds the minimum typed execution semantics required to drive a sessionful ACP harness without collapsing those existing boundaries.

---

## 1. Why ACP is a first-class Summon kind

A command Waking has a fundamentally one-shot process contract:

```text
resolve inputs and Runtime
materialize private execution view
construct argv/environment
launch process
observe termination
preserve declared outputs/evidence
record terminal facts
```

An ACP Waking is bidirectional and sessionful:

```text
resolve inputs and Runtime
resolve ACP harness realization
resolve selected session source
materialize private execution view
authorize Waking
resolve profile/secrets
establish fresh or continued ACP session
submit prompt/content
stream structured session events
service permitted terminal/filesystem/tool requests
answer permission requests under GIWRI policy
observe turn/session outcome
preserve ordinary outputs and filtered evidence
record a new session observation/frontier
record terminal facts
```

Reducing that lifecycle to `command = ["claude", ...]`, `command = ["codex", ...]`, or a similar CLI invocation would throw away exactly the semantics GIWRI needs to control and measure:

- stable session creation and continuation;
- structured streaming events rather than stdout scraping;
- explicit permission requests;
- structured terminal and filesystem requests;
- cancellation and turn lifecycle;
- model/harness capability discovery;
- provider-neutral session identity and continuation evidence;
- provider-neutral instrumentation of agent behavior;
- separation between a logical harness/profile and whatever credential/configuration files a vendor happens to use today.

ACP therefore belongs at the same architectural level as the typed interfaces anticipated by `technical-spec.md` and `effect-authority-semantics.md`: the kernel remains generic, while one concrete typed interface exposes semantics that arbitrary shell execution cannot honestly provide.

---

## 2. ACP is an external protocol dependency, not GIWRI's internal ontology

ACP is versioned outside GIWRI. GIWRI must therefore depend on it through an adapter boundary rather than copying the ACP schema wholesale into durable engine semantics.

Three identities are conceptually separate:

```text
Runtime realization
    executable userspace and ambient Waking authority

ACP harness realization
    concrete ACP adapter/client implementation, protocol version,
    negotiated capabilities, and provider-facing bridge

ACP profile realization
    executor-local account/authentication/configuration needed
    to use that harness for this Waking
```

They may be packaged together physically, but GIWRI must not assume they are one thing.

A Claude ACP adapter may internally use the Claude Agent SDK; a Codex ACP adapter may internally use Codex AppServer; another adapter may translate ACP into another native API. Those implementation choices are adapter concerns. GIWRI records enough non-secret identity to explain which harness realization actually executed without making Claude/Codex-specific session, tool, or credential structures part of the generic Waking record model.

Protocol extensions follow the same rule. An adapter may negotiate optional or provider-specific ACP capabilities, but unsupported or unknown extensions do not acquire GIWRI authority merely because the remote peer advertises them. A capability that changes behavior or authority must have an explicit GIWRI mapping before the engine relies on it.

No graph instance globally pins one ACP protocol version for all future time. Each ACP Waking records the harness/protocol realization it actually used, analogous to the established per-Waking Runtime realization law.

---

## 3. ACP Summons produce ordinary bounded Wakings

An ACP Summon is an executable Summon. It therefore participates in the existing Waking model rather than creating a parallel “agent run” ontology.

An ACP Waking:

- resolves an ordinary Runtime and records the Runtime realization actually used;
- receives an ordinary immutable resolved input set;
- receives the ordinary private filesystem view built from `read`, `edit`, `create`, and `scratch` bindings;
- receives only the Waking effect authority declared by its effective execution contract;
- receives finite `EffectiveResourceCeilings`;
- receives secrets only through engine-private secret/profile resolution after durable Waking authority exists;
- has ordinary retry/revenance coordinates;
- preserves ordinary file/tree/collection outputs through the existing semantic slot model;
- records terminal Waking and Activation facts through the existing causal history.

ACP-specific semantics layer on top of that envelope. They do not replace it.

In particular:

> **An ACP agent operates on the Waking's private execution view, not on the mutable project root and not on engine-authoritative storage.**

If an ACP client exposes filesystem or terminal services to the agent, those services must resolve against the same Waking view and authority the payload would have received through ordinary execution. ACP is not a second route to the host filesystem, CAS, RecordRegistry, project root, device set, or network.

Likewise, ACP does not weaken the bounded-work law. A model or harness that wants to continue indefinitely is still executing one bounded Waking. Failure to enforce a required finite ceiling is a pre-launch refusal, not permission to run an unbounded agent because the protocol is interactive.

---

## 4. Session state is external mutable authority; observations are immutable history

A provider-native ACP session is not a CAS value. It may live in a provider service, a local harness process, an adapter-managed database, a vendor CLI state directory, or some combination. It may also contain opaque state not reproducible from the visible transcript.

GIWRI therefore distinguishes:

```text
ACP provider session
    mutable external state used by the harness

ACP session observation
    immutable GIWRI historical fact describing a known session frontier

provider resume material
    opaque authority/state required to reach that provider session again
```

The durable GIWRI observation has its own historical identity. It may record safe non-secret facts such as:

- the ACP harness realization;
- provider/harness class;
- the GIWRI Waking that established the observation;
- whether the session was fresh or continued;
- the prior GIWRI session observation, when continued;
- negotiated protocol/capability facts;
- model/configuration identity where the adapter can expose it safely;
- the known turn/session terminal state;
- whether a resumable provider session remains available, where that can be established honestly.

The provider-native session ID, resume token, local state path, refresh token, or equivalent material is **not assumed safe to persist in a normal record body**. Adapters classify and protect the concrete resume material. GIWRI's durable session observation refers to that protected continuation authority rather than treating an arbitrary vendor identifier as public provenance.

A retained transcript is also not equivalent to resumable session state. GIWRI may possess the complete visible conversation while the provider has discarded hidden/session state; conversely, the provider may be able to resume a session even when GIWRI deliberately retained only filtered event evidence.

> **Transcript retention answers “what evidence did GIWRI keep?” Session continuation answers “which mutable conversational state will the next ACP Waking begin from?” They are separate questions.**

---

## 5. Session continuation is explicit Summon authoring

Every ACP Summon has an explicit session-start policy with two V1 semantic modes:

```text
fresh
continue <declared session source>
```

Exact TOML spelling remains open, but the semantic choice does not.

### 5.1 Fresh

`fresh` means each physical ACP Waking establishes a new provider session with no conversational continuation from a previous ACP Waking.

Fresh does **not** mean the Waking has no artifacts, no workflow inputs, or an empty filesystem. Those are ordinary GIWRI dataflow questions. It means only that no earlier ACP conversational session is continued.

### 5.2 Continue

`continue` means the Activation selects an exact, causally available prior **ACP session observation** as its starting conversational state.

The source is declared. GIWRI never searches for:

- the “latest” session;
- the most recently modified provider state directory;
- the newest session ID by wall-clock time;
- an arbitrary session associated with the same Summon name;
- whichever session happens to exist on the chosen executor.

The declared continuation relation becomes part of the causal execution history. A reader must be able to explain which earlier session observation this Waking continued and why that observation was the one selected.

If the declared source is absent, ambiguous, unavailable, incompatible with the selected harness/profile, or no longer resumable, the requested continuation fails closed. The engine does not silently start a fresh session and call the result equivalent.

### 5.3 Session continuation is not an ordinary semantic slot

A session observation is typed execution-continuation state, not a `file`, `tree`, or `collection` value. It therefore does not become a fourth ordinary CAS slot kind merely to make graph syntax convenient.

The authoring surface may eventually use a source-reference spelling analogous to ordinary inputs, but the resolved relationship is a **session-continuation dependency**, not immutable artifact dataflow.

This distinction matters because the provider state behind the observation is mutable authority and may not be clonable.

### 5.4 V1 session frontiers are linear unless an adapter proves fork semantics

A resumed provider session normally advances in place. Reusing one recorded frontier as though it were an immutable branch point would let two Wakings claim to have started from the same conversational state while the second may actually observe mutations created by the first.

V1 therefore treats a resumable session frontier as **single-successor continuation authority** unless the ACP adapter can provide an explicit fork/snapshot operation with semantics strong enough for GIWRI to record honestly.

Consequences:

- one session observation may be advanced by at most one ordinary continuation path;
- fan-out from one transcript is not implemented by racing two resumptions of one provider session;
- a workflow that needs independent branches may start fresh and expose selected transcript/evidence explicitly, or later use a separately specified session-fork mechanism;
- support for an external ACP `fork` feature does not automatically create GIWRI fork semantics; the identity, authority, and evidence model must be frozen first.

---

## 6. Artifact context and session context are orthogonal

GIWRI already has the correct artifact-context mechanism: explicit immutable graph inputs/evidence plus filesystem bindings. ACP does **not** introduce a second “agent workspace reuse” system.

An author independently decides:

1. which prior immutable artifacts/evidence the new Activation receives through ordinary GIWRI dataflow; and
2. whether the ACP Waking starts fresh or continues a selected conversational session.

That gives four meaningful treatments:

| Prior artifact state | Prior ACP session | Meaning |
| --- | --- | --- |
| no | no | independent fresh attempt |
| yes | no | new agent context operating on prior work |
| no | yes | retain conversational knowledge while abandoning prior artifact state |
| yes | yes | continue both work product and conversation |

These combinations are intentionally first-class rather than inferred from one another.

### Artifact yes, session no

This is the natural minor-repair pattern. The new Waking receives the current candidate tree or other retained artifacts, plus whatever evaluator complaint is explicitly routed to it, but starts with a fresh agent transcript. Long exploratory conversation from the previous attempt does not consume context merely because the artifact survived.

### Artifact no, session yes

This is the natural “the implementation was wrong, but the lesson was useful” pattern. The provider session continues with knowledge of the failed approach while the Waking receives a fresh artifact namespace or different immutable inputs.

The agent may of course remember textual descriptions or snippets from the earlier conversation. That is exactly what session continuation means. It does not grant filesystem access to the discarded artifact.

### Both

This is full continuation: the Waking sees the prior artifact state and continues the prior transcript.

### Neither

This is an independent replicate or intentionally clean restart.

The resulting law is:

> **Execution ancestry does not imply context inheritance. Historical artifacts and conversational session state are independently selected inputs to a new ACP Waking.**

This applies equally to retries, revenances, ordinary forward edges, and future mapped/fan-out execution.

---

## 7. Retry and revenance do not imply session resume

The existing distinctions remain authoritative:

- retry = another Waking for the same Activation;
- revenance = a new Activation created when declared control revisits the Summon.

Neither relation silently chooses conversational context.

### 7.1 Fresh-session retry

For an ACP Activation whose session policy is `fresh`, a retry starts another fresh provider session. It receives the Activation's same resolved immutable input set and the same effective execution contract, but it does not inherit the failed Waking's transcript merely because it is a retry.

### 7.2 Continued-session retry

For an ACP Activation whose session policy selects an existing session observation, that starting session observation is part of the Activation's resolved execution context. A retry does **not** silently change the source to “whatever session state the failed Waking left behind.”

If the first Waking advanced or may have advanced the provider session such that the exact selected starting frontier cannot be re-established, an automatic retry cannot honestly claim to be the same Activation attempt contract. V1 therefore refuses such replay unless the adapter can prove that the exact starting conversational frontier is recoverable through a supported fork/snapshot/replay mechanism.

This is the session analogue of preserving the exact immutable resolved input set across retries: a retry may be another physical attempt, but it does not get to start from a different hidden conversational state.

### 7.3 Revenance

A revenant Activation resolves its ordinary inputs anew from its new causal position and resolves its authored session source anew under the same declared continuation rule.

A workflow may deliberately author a recurrence in which each visit continues the immediately prior session frontier; it may also deliberately author a recurrence in which every visit starts fresh. The graph topology does not choose between them on the author's behalf.

---

## 8. ACP session continuation is separate from GIWRI reuse/substitution

The existing reuse architecture distinguishes:

1. physical/content deduplication of immutable values;
2. exact substitution of a prior compatible Activation resolution for current physical execution;
3. explicit exposure of selected prior evidence to a new physical execution.

ACP adds a fourth independent question:

4. should the new physical execution continue a prior conversational session?

These must not collapse into one “reuse agent” switch.

An ACP Waking can therefore execute physically while receiving old artifacts, old evidence, a prior session, any combination, or none.

### 8.1 V1 ACP Summons do not support exact substitution

V1 ACP Summons execute physically. Declaring `reuse = "exact"` on an ACP Summon is invalid.

There are two reasons:

- the ordinary reason: agent execution is normally stochastic and provider-mediated, so an assertion that output is an exact function of the declared process-visible contract is generally false;
- the deeper session reason: executing an ACP Summon may create or advance session state. Substitution would skip that session transition while pretending the Activation's execution semantics had been satisfied.

Artifact deduplication remains fully available. Prior evidence remains explicitly bindable. Session continuation remains explicitly selectable. What V1 refuses is only the claim that an ACP Activation can be resolved by declining to execute the ACP interaction at all.

A later architecture could define a narrower substitutable ACP mode if it can state exactly what happens to session identity/continuation and external effects. It is not inferred from provider determinism or cached text.

---

## 9. ACP has typed effect authority but may not widen the Waking envelope

Establishing or advancing an ACP session is externally observable mutable state even when no ordinary output file changes. ACP therefore behaves like a typed effect interface for ambiguity and recovery purposes.

The adapter must state which ACP operations it can service and how each maps to GIWRI authority. Examples include:

- reading/writing the Waking's private filesystem view;
- creating terminal commands inside that view;
- using network authority already granted by the selected Runtime;
- requesting permission for a tool action;
- interacting with a provider-owned session service.

The ACP layer may **exercise** declared authority. It may not manufacture authority.

A permission request therefore asks whether an action already inside the Waking's effective authority should proceed. Approval does not expand the effective Waking envelope.

If an ACP agent asks to:

- write outside an authorized private scope;
- reach a network destination not granted by the effective network authority;
- access a device/socket/service interface not declared for this Waking;
- inspect engine-private CAS/registry state;
- mutate the mutable project root directly;
- obtain a secret/profile not selected for this Waking;

then the request is refused even if the ACP protocol has a generic “approve” response. A human approval mechanism may adjudicate policy **within** the pinned envelope; widening authority requires a different declared Waking/Activation contract, not mutation of a live one.

This keeps the existing effect-authority law intact:

> **ACP permission is not GIWRI authority.**

---

## 10. Profiles and credentials are engine/executor authority

Agent harnesses frequently encode authentication and configuration in provider-specific state such as home-directory trees, OAuth caches, setup tokens, API keys, account metadata, or CLI-specific configuration files.

GIWRI must not make those paths the workflow API.

A Ritual instead selects a logical ACP harness/profile requirement. Exact declaration and operator configuration syntax remain open, but the semantic layering is:

```text
ACP Summon
    logical harness/profile requirement
        |
        v
engine/executor profile resolver
        |
        +-- credentials / refresh material
        +-- provider account/configuration
        +-- protected provider-native session resume material
        |
        v
ACP harness realization for this Waking
```

The profile resolver follows the same authority-before-action principle as ordinary secret resolution:

- no provider credential is resolved merely because a graph contains an ACP Summon;
- concrete credentials are obtained only for an authoritative Waking that is actually going to use them;
- workflow code receives only the minimum delivered authority required by the adapter;
- unrelated Wakings cannot query arbitrary profiles or credentials;
- raw credential bytes, refresh tokens, bearer tokens, or secret-bearing config dumps are not retained in normal provenance;
- the Waking may record safe non-secret profile identity/class information when useful for empirical comparison.

An implementation may reuse the existing secret-provider machinery beneath this boundary, but an ACP profile is not required to masquerade as a bag of environment variables. Some adapters may need engine-owned files, pipes, RPC credentials, or provider-native setup tokens. Those are delivery mechanisms, not graph semantics.

> **A workflow should never need `read = "~/.claude"`, `read = "~/.codex"`, or an equivalent host binding merely to run an authenticated ACP agent.**

---

## 11. Prompt/content and ordinary artifacts remain explicit inputs and outputs

An ACP prompt or structured content supplied to the agent affects behavior and therefore belongs to the effective ACP Waking contract and provenance at whatever identity strength GIWRI can honestly retain.

The exact authoring surface is not frozen here. It may eventually support authored text, immutable upstream text/content, images, resources, or other ACP content forms. The architecture requirements are:

- content that comes from workflow state is routed explicitly from immutable values;
- the engine does not implicitly scrape project files into a prompt;
- secret values are not turned into retained prompt/transcript provenance merely because an adapter received them;
- provider-specific content extensions remain adapter features until mapped deliberately.

Ordinary outputs remain ordinary GIWRI outputs.

If an ACP agent edits `/workspace` and a declared path slot exposes that tree, the resulting immutable tree is a normal semantic value. If it writes a report file, that file is a normal semantic value. Collections remain collections.

The ACP transcript/event stream is **not** automatically a semantic output slot. It is execution evidence unless the Ritual explicitly chooses a future adapter that promotes some structured result into ordinary graph dataflow.

Likewise, a provider session observation is not a file/tree/collection output merely because downstream ACP execution may refer to it.

---

## 12. Permission requests and ACP tool activity are evidence-bearing execution

ACP exposes structured events that arbitrary command execution hides. GIWRI should retain that advantage without indiscriminately preserving every raw provider payload.

Useful non-secret durable evidence may include:

- ACP protocol version and negotiated capability set;
- adapter/harness identity and version;
- safe model/configuration identifiers supplied by the adapter;
- fresh versus continued session policy;
- exact prior GIWRI session observation when continued;
- session lineage/frontier observations;
- prompt/content identities or retained content where policy permits;
- tool-call class and timing;
- terminal command requests and observed completion facts where practical;
- permission requests and decisions;
- cancellation and turn lifecycle;
- structured planning/progress updates where stable enough to normalize;
- provider-reported token/usage observations where available;
- ACP/session failure class;
- ordinary Waking timing/resource observations.

The kernel records facts, not interpretations. “The agent made 14 tool calls” may be a retained fact; “14 tool calls was inefficient” remains downstream analysis.

Provider-reported token usage is evidence, not a generic resource ceiling or billing truth. A provider may omit, revise, aggregate, or define it differently. GIWRI must not turn one adapter's accounting vocabulary into universal scheduler semantics.

### 12.1 Raw event retention is not the default architecture

ACP/provider event payloads may contain:

- secrets echoed by tools;
- source code or private project text;
- vendor-specific identifiers;
- opaque reasoning/state the provider does not promise as stable API;
- large repetitive deltas.

GIWRI therefore should normalize and retain an allowlisted evidence vocabulary rather than dump the complete protocol stream blindly into the CAS. Explicit diagnostic retention may widen what is kept, subject to the same deliberate secret-leak considerations already applied to command STDIO.

The session may remain resumable even if only filtered evidence is retained. Conversely, retaining all visible text does not make a session resumable.

---

## 13. Failure, ambiguity, and recovery

ACP introduces additional execution stages, but it does not weaken the existing authority-before-action and truthfulness laws.

Conceptually:

```text
Waking authorized
    |
resolve profile / harness prerequisites
    |
resolve requested session source
    |
establish fresh/continued ACP session
    |
submit prompt
    |
agent/provider may act and session may advance
    |
observe terminal ACP outcome
```

Failures before provider/session action begins are known pre-action failures and must not be reported as though an agent turn ran.

Once GIWRI has submitted a prompt or otherwise authorized an operation that may advance provider session state, the ACP Waking is effectful. If the engine loses observation before it can establish the outcome, it cannot infer completion from partial transcript, tool output, or files that happen to exist.

> **Partial ACP events do not prove a completed turn any more than partial stdout proves a completed command.**

The conservative V1 ambiguity law is:

- an ACP Waking whose provider/session operation may have begun and lacks an authoritative terminal result is unsafe to replay automatically;
- GIWRI does not automatically resume the possibly-mutated session and does not automatically start fresh;
- retained partial ACP evidence may assist diagnosis but is never a completion cursor;
- recovery may route to explicit diagnosis, human review, a fresh-session Activation, an authored continuation from a known frontier, or another declared path.

A known failure after the provider session has advanced also does not authorize a retry from a different conversational state under the same Activation. Section 7's exact-starting-frontier rule still applies.

Session unavailability is not permission to degrade semantics. If an authored continuation cannot be established, that is a typed refusal/failure to continue, not a fresh agent attempt under a misleading identity.

The exact terminal/detail-code additions required by implementation remain open until the execution plan can fit them into the frozen persistence vocabulary without overloading command-specific failure names.

---

## 14. Remote Servitors and session locality

ACP Summons fit the existing future Servitor direction: the coordinator schedules one ordinary bounded Waking onto a compatible executor, while the executor realizes the concrete Runtime, harness, profile, session authority, and private execution view.

A future scheduling contract needs to distinguish at least:

```text
Runtime capability
    can this executor realize the requested userspace/authority?

ACP harness capability
    can this executor run a compatible ACP adapter/protocol realization?

profile capability
    can this executor resolve the selected logical account/profile?

session capability
    can this executor continue the selected ACP session observation?
```

Session locality is not assumed.

A provider-hosted session identified by protected remote resume material may be portable across Servitors that have the same profile authority. A local adapter session backed by executor-local state may be host-local. Another adapter may be portable only if an explicit session state package is transferred.

The ACP session observation must therefore retain enough non-secret provenance to say what continuation locality/requirements were established without recording unsafe local paths as semantic identity.

The scheduler may place a continued ACP Waking only where its exact continuation requirement can be satisfied. It must not copy `~/.claude`, `~/.codex`, or another arbitrary home subtree to manufacture apparent portability.

Remote worker transport remains independent. SSH, a resident Servitor protocol, CAS replication, or another transport carries the GIWRI Waking contract; ACP remains the typed harness protocol inside that execution boundary.

---

## 15. Empirical consequence: context inheritance becomes an explicit treatment axis

Separating artifacts from sessions is not only operationally cleaner. It creates a useful EAGE treatment dimension.

For one repair/revenance site, a workflow can compare:

```text
                    session context
                 fresh        continue
              +------------+------------+
prior         |            |            |
artifact yes  | artifact   | both       |
              | only       |            |
              +------------+------------+
prior         |            |            |
artifact no   | neither    | session    |
              |            | only       |
              +------------+------------+
```

That allows empirical questions such as:

- whether transcript continuation improves repair success;
- whether old transcripts anchor agents to failed approaches;
- whether artifact-only continuation is more token-efficient for minor repairs;
- whether session-only continuation performs better after architectural rejection;
- how continuation choice changes tool use, latency, token consumption, resource use, and success across revenant visits.

The kernel need not answer any of those questions. It only needs to record the exact artifact inputs, session policy/source, harness realization, Waking evidence, and outcome so higher-level EAGE analysis can answer them later.

---

## 16. Authored-surface consequences

The final syntax belongs in `authored-surface-schema.md` when implementation is authorized. This document freezes only semantic requirements.

An illustrative shape is:

```toml
[ritual.summon.repair]
acp = { harness = "claude", profile = "engineering" }
session = "fresh"
runtime = "agent"
timeout = "20m"

input = [
    { from = "candidate.workspace", target = "/workspace" },
    { from = "review.findings", target = "/review/findings.json" },
]

binding = [
    { kind = "edit", path = "/workspace" },
    { kind = "read", path = "/review" },
]

slots.workspace = { path = "/workspace", kind = "tree" }
```

A full continuation might instead say, illustratively:

```toml
[ritual.summon.continue-repair]
acp = { harness = "claude", profile = "engineering" }
session = { continue = "repair" }
```

The exact source-reference grammar is deliberately unfrozen because recurrence, fan-out, and multiple causal predecessors need the same precision as ordinary input resolution. Whatever spelling lands must resolve to an exact causally available session observation and must never mean “latest by time.”

Implementation must also repartition the current validation vocabulary:

- `command`, `acp`, `capture`, and `publish` become four mutually exclusive Summon kinds;
- Capture/Publish continue to reject all Waking-producing execution fields;
- Runtime, timeout, retry, `ambiguous_retry`, inputs, bindings, resource ceilings, and other ordinary Waking-envelope fields become valid for the Waking-producing kinds where their semantics apply;
- argv/stdin/stdout-specific command adapters remain command-specific;
- ACP session/profile/prompt/permission fields remain ACP-specific;
- path output slots may be shared by command and ACP execution; ACP transcript/session state does not masquerade as stdout or an ordinary path slot.

Because adding an ACP Summon kind and ACP-only fields expands the accepted authored language without changing the meaning of existing valid Rituals, the eventual Ritual-domain schema change should be additive under the repository's current pre-1.0 versioning policy. The exact published `giwri_schema` row should be chosen when the implementation plan lands rather than reserved here ahead of unrelated schema work.

---

## 17. Conformance requirements

An implementation satisfies this architecture only if all of the following hold:

1. `acp` is a first-class Summon kind and is not represented as an `agent` workflow-role category.
2. Existing command, Capture, and Publish semantics remain intact.
3. ACP execution produces ordinary bounded Wakings with the same immutable-input, private-filesystem, Runtime, effect-authority, resource, retry/revenance, and provenance laws that apply generically.
4. Every ACP Waking has an explicit fresh-versus-continue session policy.
5. Continued execution names an exact causally available GIWRI session observation; no latest-session lookup exists.
6. Artifact/evidence inputs and ACP session continuation are independent authoring dimensions.
7. Continuing a session does not implicitly restore artifacts, and routing prior artifacts does not implicitly continue a session.
8. Session observations are immutable historical records; provider session state is treated as mutable external authority rather than a CAS value.
9. Provider-native resume material and credentials are protected engine/executor state, not ordinary workflow inputs or path bindings.
10. Failure to resume never falls back silently to a fresh session.
11. A session frontier is single-successor in V1 unless an adapter supplies separately specified fork/snapshot semantics.
12. Retry never silently changes the selected starting conversational frontier.
13. V1 ACP Summons cannot declare exact substitution.
14. ACP filesystem/terminal/tool operations cannot escape the Waking's private filesystem and effect-authority envelope.
15. ACP permission approval cannot widen live Waking authority.
16. Raw provider event streams are not indiscriminately persisted as provenance; durable evidence follows an explicit safe vocabulary/retention policy.
17. Transcript retention and session resumability remain separate recorded concepts.
18. Remote scheduling checks Runtime, harness, profile, and session-continuation compatibility independently.
19. Provider-specific Claude/Codex/etc. semantics remain behind ACP adapter boundaries rather than entering the GIWRI graph ontology.
20. Inspection can explain, for any ACP Waking, which artifacts it saw, which session frontier it began from, which harness/profile realization it used, what authority it had, what structured agent events were retained, and which session frontier resulted.

---

## 18. Deferred implementation questions

The architecture intentionally leaves the following to a dedicated implementation plan or later semantic decision:

- exact Ritual TOML spelling for ACP harness/profile declarations, prompt/content sources, and session-source references;
- whether reusable ACP harness definitions live beside Runtime definitions or in a separate declaration table;
- physical protected storage for provider-native session resume material;
- encryption/replication rules for portable session authority;
- the normalized durable ACP event vocabulary and its record-family layout;
- the exact failure/detail-code additions required by ACP setup/session/turn failures;
- the UI and persistence model for an ACP permission request that pauses awaiting a living operator;
- whether such operator interaction composes with existing Vigil terminology or needs a narrower mid-Waking mechanism;
- provider/model configuration authoring and which fields participate in execution comparability;
- model-token or provider-cost ceilings as a future typed ACP policy, if mechanism evidence is strong enough to enforce them honestly;
- session fork/clone semantics after ACP adapters expose a sufficiently stable operation;
- adapters for hosted-agent APIs that do not speak ACP;
- exact Servitor capability advertisement and session-locality protocol.

None of those questions requires GIWRI to build a custom agent framework. The architecture boundary is intentionally narrower:

> **GIWRI owns bounded graph execution, authority, state selection, provenance, and empirical observability. ACP owns the provider-neutral agent interaction protocol. Provider adapters own the translation to Claude, Codex, and other harnesses.**
