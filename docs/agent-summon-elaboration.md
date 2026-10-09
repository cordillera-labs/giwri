# Agent Summon elaboration and harness profiles

**Status:** Proposed architecture — non-normative; not implemented; no authored grammar change accepted by this document  
**Date:** 2026-10-08  
**Scope:** Reusable agent/harness authoring, deterministic elaboration into GIWRI's ordinary graph and execution contracts, explicit state continuity across declared recurrence, provenance, least authority and interoperability  
**Non-goals:** An agent-aware execution kernel; an alternate Activation/Waking lifecycle; a generic in-kernel agent session store; implicit recurrence/dataflow; a new storage ontology for agent checkpoints; hardcoded Hellion integration

> **Rich authoring, boring execution.**
>
> An Agent Summon is an authoring abstraction, **not a fourth kind of kernel-executed Summon**. Every admitted Agent Summon elaborates, before execution, into inspectable ordinary GIWRI executable definitions, bindings, output slots and declared control/dataflow. The executor runs that result exactly as it would an equivalent hand-authored Ritual.

## 1. Motivation

An ordinary command Summon is already capable of launching an agent. That is architecturally correct but ergonomically expensive. A serious agent/evaluator/rework Ritual otherwise repeats the same error-prone mechanics per Summon:

- launching a specific harness and supplying the prompt;
- connecting to a model service and keeping API credentials out of the payload when possible;
- speaking a supported control protocol or invoking a one-shot agent;
- collecting completion/result observations rather than mistaking a final textual claim for a successful process;
- harvesting each harness's session state and the declared working output;
- supplying the right prior state and grading feedback on a new semantic recurrence;
- handling incompatibility, cancellation, partial output, failures, and cleanup;
- respecting the runtime's own authority, capture rules and resource ceilings.

Repetition across dozens or hundreds of nodes is both a usability problem and an invitation to accidentally lose scientific provenance. The goal is to eliminate *authoring boilerplate* while retaining the generic execution substrate. A successful design makes an agent easy to author without making an agent special to the GIWRI kernel.

GIWRI already establishes the necessary direction: [technical-spec.md](technical-spec.md) makes execution semantically opaque to node purpose; [workflow-definition-lineage.md](workflow-definition-lineage.md) distinguishes authored and fully elaborated graph identities; [semantic-value-and-slot-model.md](semantic-value-and-slot-model.md) anticipates producer-specific adapters behind generic slots. The [2026-08-29 plan-review process plan](../agent-plans/2026-08-29-plan-review-process-plan.md) already relies on pinned Runtime-provided reviewer harnesses and agent interchangeability.

This proposal consolidates those commitments into a reusable authoring facility, **without modifying those established semantics**.

## 2. Hard boundary: authoring sugar, no custom execution kernel

An Agent Summon is a source-level construct in the Ritual authoring language. After profile resolution and static elaboration, the resulting runnable graph contains only GIWRI's existing or separately accepted **generic** graph constructs.

The compiled result must not introduce:

1. a special "Agent Activation" or "Agent Waking", new agent-specific scheduler branch, recovery mode, reuse algorithm, CAS record family, or provenance truth;
2. undeclared edges, implicit "last run" or "latest checkpoint" queries, dynamic executable topology, or extra privilege at launch;
3. a secret, network service, Unix socket or capability that the selected Runtime/effective Waking authority did not already authorize;
4. hidden Capture/Publish authority or filesystem visibility beyond declared scopes and outputs;
5. special runtime interpretation of model text, review scores, or "agent completed successfully" as authoritative generic execution evidence.

**Static-elaboration equivalence:** If an author writes the expanded command Summons by hand, GIWRI's execution semantics and resulting authoritative observations must be equivalent. The only permissible difference is non-authoritative authoring/source-map metadata identifying the sugar that generated them.

Agent-specific software may *perform* ACP communication, export native checkpoints or translate harness status into files or exit codes. Those are implementation mechanics of the selected executable/harness adapter. The GIWRI engine sees generic commands, input values, output slots, process statuses and Waking effects.

An ACP client embedded into the existing executor might eventually reduce process overhead. **It is not presumed by this proposal:** requiring agent-only branches inside Waking admission, supervision or terminalization would violate this boundary. An executor-resident controller is acceptable only if it uses a separately justified **general-purpose** process-channel abstraction whose execution semantics are the same for agents and other interactive tools. The first implementation may instead use a Runtime-packaged one-shot adapter process (or Hellion's native one-shot interface). Any additional process/memory cost is an explicit performance trade-off, not a hidden promise of "zero overhead".

## 3. Harness profiles are reusable authoring inputs

A **harness profile** is a versioned, non-secret description of how an agent implementation is invoked and how its state/results are represented *as ordinary GIWRI inputs and outputs*. It is separate from:

- the **Runtime definition**, which owns userspace realization, capabilities, environment, and secret requirements;
- the **Agent Summon**, which names a task-specific invocation, inputs, outputs, and execution contract;
- the **Ritual graph**, which owns control flow, recurrence, and evaluation;
- the **agent runtime**, which owns any native session/checkpoint format;
- the **model API broker**, a proposed typed effect-authority mechanism, not an agent-syntax feature.

A profile may know a harness's command form, mandatory filesystem paths, supported start/resume modes, prompt/feedback delivery, completion/output contract and session-state directory. It **must not** be a vehicle for giving the payload additional Runtime authority or for injecting unpinned binaries/remote code into the Waking.

Profiles may be distributed with GIWRI tooling or by independent packages. Their exact packaging (repository file, versioned built-in descriptor, or immutable referenced package) is **open**. What is not open is the identity rule: a graph must pin an **exact effective profile definition and elaborator/adapter contract version** before execution. A mutable human-friendly profile name alone is insufficient. Runtime image/source/realization identities remain governed by the existing Runtime laws; a pinned profile does not falsely assert that a mutable Runtime realization is immutable.

Profiles advertise only tested features, for example:

| Feature | Meaning |
| --- | --- |
| fresh | Begin a new assignment without prior agent session state |
| transcript | Reconstruct a supported conversation from portable visible messages |
| native-checkpoint | Restore the harness's native local state using an exported artifact |
| workspace-input | Consume a materialized project tree supplied by the Ritual |
| resumable | Continue from an explicit supported checkpoint with declared feedback |
| ACP-control | A supported ACP client/harness conversation contract |
| one-shot | A command-line execution protocol requiring no resident ACP host |

These are descriptive/capability checks, **not** new GIWRI effect grants or resource dimensions. "Portable" must be qualified by harness version, provider/session assumptions, architecture and required artifacts. An adapter unable to resume must refuse a Ritual that requires resumption; it must not silently restart a fresh session.

A profile may define default output *contracts*, but outputs only become harvestable via explicit generated generic slots and eligible capture mechanisms in the effective graph. Private scratch is not magically preserved. **A profile must also distinguish ordinary deliverables from internal continuation artifacts** (session transcripts, checkpoint trees, harness state and optional diagnostic events); the two may be physically stored in the same CAS but must not share a publishable output tree or default publication policy. See §6.1.

## 4. Proposed authored experience (illustrative, NOT accepted TOML)

The current [authored-surface-schema.md](authored-surface-schema.md) recognizes command, Capture and Publish Summons; it has **no** Agent Summon grammar. The following is an **intent sketch only** and deliberately does not prescribe final spelling, nesting, names or schema version:

~~~toml
# NOT VALID IN THE CURRENT GIWRI GRAMMAR.
# Demonstrates desired intent, not a schema proposal to implement verbatim.

[ritual.summon.implement]
agent = { profile = "hellion", mode = "continue-if-provided" }
runtime = "coding-agent"
prompt = { from = "task.instructions" }

input = [
  { from = "source.tree", target = "/workspace/", access = "edit" },
]
outputs = ["workspace", "session", "result"]

# Separately declared recurrence/control and grading wiring must
# identify the precise causal source of feedback and prior session.
~~~

The author should not have to spell Hellion's native checkpoint directory, ACP initialization handshake, stdout protocol, or lifecycle flags on every Summon. The author **does** choose the Runtime and specify semantic input sources and where work may be modified. A convenient default can name a conventional target such as a workspace, but elaboration must show the exact targets and grants.

The desired recurrent *authoring* experience might express "on the next causal visit, restore the previous agent session and revised workspace and inject the review feedback". **This is not currently expressible merely by inventing a profile key.** Section 7 identifies the generic dataflow prerequisite and rejects an implicit runtime lookup as a shortcut.

Parameterization across whole Rituals and reviewer selection are subject to the separate typed Ritual-arguments architecture anticipated in the older review-process plan. Do not smuggle prompts/model selection into Runtime env just because a process eventually receives them.

## 5. Proposed elaboration pipeline

1. **Parse and normalize the authored Ritual.** Preserve the authored Agent Summon as source-level meaning, distinct from any eventual expanded commands.
2. **Resolve the profile exactly.** Validate profile identity/version, selected Runtime reference, capability requirements, output declarations, continuation requirements, reserved paths/names and argument contracts.
3. **Expand deterministically** into ordinary command Summon(s), their input and filesystem bindings, result slots, typed non-secret effective configuration, and predeclared control/dataflow relations. Prefer **one ordinary command Summon per authored agent** in the simple case, without an unnecessary generated mini-graph. A multiple-node lowering is permitted only if it is fully authored/compiled, causally explicit and uses generic semantics.
4. **Validate the ordinary graph as usual.** No bypass of scope conflicts, least-authority validation, fan-in, result routing, bounded recurrence, static graph constraints, resource ceilings, fault targets or effect-reuse restrictions.
5. **Pin both identities and an origin map.** Retain the normalized authored Ritual, exact effective profile/elaborator identity, canonical elaborated graph identity and reproducible source mapping from generated structures back to the authoring declaration. Historical execution facts continue to reference ordinary Activation/Waking identities.
6. **Execute without special cases.** An Agent Summon cannot require a new kernel transition or runtime topology decision. Errors are attributed through the origin map without changing the generic underlying failure classification.

**Profiles are compiler inputs.** A new profile version that changes command argv, required state layout, outputs, or other observable contract must generate a changed effective definition/elaborated identity. No machine-local profile update can silently change the meaning of an already pinned graph instance.

The compiled command may launch Hellion directly in one-shot mode. For an ACP-only agent, a harness adapter may act as an ACP client, drive one controlled session and serialize state/result into agreed files/streams inside the same ordinary Waking. Which processes actually run inside that Waking is an observable performance/mechanism concern, not a new engine node category.

The default output abstraction must remain a **semantic slot**. Native harness checkpoints can be a file/tree stored in the existing CAS; no universal agent-checkpoint slot kind is needed. A future typed JSON result is governed by the generic semantic-value/slot work, not introduced by this proposal.

## 6. Representative fully expanded shape

A profile expansion for the example could produce the conceptual equivalent of the following **generic** command Summon. It is not a promise of a particular Hellion executable interface, and the source/slots below are schematic:

~~~toml
# Conceptual lower-level counterpart, using existing command-Summon ideas.
# Exact source bindings depend on the adopted general input/recurrence grammar.

[ritual.summon.implement]
runtime = "coding-agent"
command = ["/usr/local/bin/hellion", "run",
           "--assignment", "/job/assignment.json",
           "--checkpoint-out", "/out/session/"]
reuse = "never"
input = [
  { from = "source.tree", target = "/workspace/", access = "edit" },
  { from = "task.assignment", target = "/job/assignment.json", access = "read" },
]
binding = [
  { kind = "create", path = "/out/" },
]
slots.workspace = { path = "/workspace/", kind = "tree" }
slots.session = { path = "/out/session/", kind = "tree" }
slots.result = { path = "/out/result.json", kind = "file" }
~~~

This expansion is *conceptual*, not directly pasteable: the execution-view semantics must confirm that the chosen writable workspace target and harvested slot meet the current slot/binding grammar and alias restrictions. In particular, an output cannot be assumed harvestable from any arbitrary input path. If the correct working-tree capture requires a private descendant or output relocation, the profile must generate a **valid generic binding/slot arrangement**, or reject the authoring request.

A profile must not simply run a command and have GIWRI scan all new files afterward. The destinations, output kinds, retention and failure-evidence behavior must be statically inspectable.

**Failure output is not successful output.** A checkpoint or workspace available after an unsuccessful Waking remains subject to GIWRI's existing retained-evidence rules and explicit downstream evidence routing. An adapter cannot turn partial stdout into authoritative success by asserting that it is a valid session.

### 6.1 Internal continuation state is not a publication artifact

**General design owner:** [Artifact exposure, publication eligibility, and deliberate release](artifact-exposure-and-publication.md) specifies the proposed purpose-neutral source-reference classification, guarded sinks and scoped exceptions. This section retains the Agent Summon-specific staging/default requirements; do not implement a second agent-only export policy.

**Default:** Preserve just enough agent state for declared continuation, without publishing it to a mutable project root, Git, a named project-state lineage or any other user-facing release surface. A CAS write, an immutable slot output, a provenance reference and a retention reason are **not** publication, selection or endorsement. Existing [project-state lineage semantics](project-state-lineage-and-selection.md) already distinguish Record, Promotion, Publish and retention; this proposal must not collapse them. Named *Ritual-definition* history (Grimoire/Bloodline) is another separate domain and must not absorb agent transcripts as incidental definition content.

The authored Agent Summon should lower to at least **two disjoint output families**, both inspectable in the expanded graph:

| Family | Example generic slots | Default handling |
| --- | --- | --- |
| **Deliverables** | `workspace: tree`, `result: file` | Routable to graders, declared follow-on work and explicitly authored Publish/selection |
| **Internal continuation/evidence** | `session: tree`, optional bounded `events: file` | Routable only where specifically declared for continuation/diagnosis; excluded from default export, workspace Publish and named-state promotion |

The `session` output remains an ordinary file/tree value in CAS. **Internal** describes *exposure and export intent attached to the output reference*, not a new CAS digest domain, agent-specific kernel object, or guarantee of confidentiality. The same physical CAS bytes may be deduplicated and observed through several references with different provenance; any future generic export restriction must therefore apply to the **effective provenance/slot reference and export action**, not infer sensitivity from a content hash.

The harness must stage checkpoint/transcript files in a dedicated `create` namespace **outside** the deliverable workspace, its editable descendants and any tree slot intended for Publish. Configure agent HOME/XDG/session directories accordingly; provider config, tokens and transient credentials are not automatically checkpoint outputs. Do not rely on `.gitignore` to protect state: Git can force-add ignored files and nested session directories may enter a captured tree. A profile that cannot separate continuation state from the workspace must either perform an explicit, deterministic generic projection into a clean deliverable tree or refuse the ordinary publication-safe profile contract.

**No accidental sinks:** A high-level Agent Summon may generate ordinary dataflow to a subsequent Agent Summon from the internal slot, but must not automatically generate Publish, Git export/commit/push, named project-state Promotion/Advance, or a generic "export every output" command for that slot. An author choosing the normal `workspace` output must never implicitly select `session`. Expanded inspection must show all state destinations, retention, default diagnostic capture and eligibility for external publication.

**Intentional release requires an explicit declassification/export action.** Publishing a transcript for audit or research can be legitimate, but should require the operator to select the exact continuation artifact, destination and explicit override of the internal designation, ideally with a second deliberate export/projection step. A profile must not silently reclassify the source because a consumer happens to want a `tree`. A broadly reusable *generic* sensitivity/export-eligibility policy is an appropriate place for enforcement and could also protect secret-bearing test results or crash dumps. **This generic boundary policy is not present in the current Publish schema**: currently an explicit low-level Publish can consume any otherwise eligible file/tree slot, and an operator with access to a CAS digest can deliberately export its bytes. Therefore an authoring-only prohibition and separate paths provide strong default ergonomics, **not a proven kernel-enforced nonpublication guarantee**. Do not advertise that stronger guarantee until the purpose-neutral Publish/selection/CLI sink policy is designed, implemented and tested.

Defense in depth also requires (a) detecting accidental internal paths in would-be deliverable trees before acceptance/publication, (b) explicit override on any generalized output bundling, (c) no raw ACP event dump as the default, and (d) conscious retention policy for potentially sensitive state. These are design/adapter checks unless/until general enforcement exists. Ordinary execution evidence may still reference internal CAS objects for recovery and provenance; storing them does not provide secrecy, isolation from authorized CAS readers, or automatic erasure after completion. Encryption, replication and retention are independent policies.

**Safety target:** "hard to publish by accident" rather than "impossible for an authorized user to export." Prevent the common failure mode of a session directory riding along with a modified source tree, while making intentional publication available and visible.

## 7. Continuation, retry, revenance and workspace state

This is the principal unresolved semantic issue. **A checkpoint is not automatically a workspace snapshot**, and there is no single universal set of state files across harnesses.

The division of responsibilities is:

- **Harness profile/adapter:** knows which native session/transcript files are needed, how to produce them in declared paths, how to restore them, and how to invoke its agent with fresh or continuation inputs.
- **GIWRI ordinary dataflow:** preserves the resulting immutable file/tree values, routes them to declared consumers, rematerializes those values and retains their causal provenance.
- **Ritual author:** declares intent and recurrence/feedback relationships, without duplicating harness-specific path plumbing.
- **Agent runtime:** correctly reads its own checkpoint and interacts with the supplied filesystem view. Hellion does not need GIWRI identities or a GIWRI session format.

### Retry is not rework

A retry executes the **same Activation** with its already resolved input set under GIWRI's retry/ambiguity laws. It must not "upgrade" to a newly written checkpoint or latest workspace produced by the failed Waking.

A semantic revenance creates a **new Activation**, resolves its declared inputs at that causal position, and may consume a checkpoint/workspace from a prior successful (or explicitly eligible failure-evidence) producer. There is no implicit preference for the most recent wall-clock event, greatest UUID, newest directory, or last agent process that happened to run.

A profile's "resume" operation is meaningful **only after** ordinary dataflow identifies the exact prior state. If the graph has two parallel candidate workspaces, a selected winner/merge must be expressed by ordinary declared workflow computation; the adapter does not silently choose one.

### Required generic-dataflow question

A convenient "resume on recurrence" authoring form would need a precise **prior-visit selection relation**:

- Which unique source Activation supplies the previous state on each revisitation?
- What happens on first entry when no state exists?
- How do divergent branches, nested recurrence, mapped children and conditional paths select a producer, or refuse if ambiguous?
- Which previous result or failure-evidence class authorizes the selected state?
- Can the binding be compiled into the *currently settled* generic input and control relations, or is a separate **generic recurrence-dataflow extension** needed first?

The implementation must prove that the emitted generic graph can represent the intended relation, preserving acyclic *realized artifact causality* even when the control graph cycles. If a generic recurrence-state selector is absent, this proposal **does not authorize** inventing an agent-specific runtime lookup. Initial Agent Summon support may start fresh and consume explicit user-authored ordinary inputs, postponing ergonomic automatic revenance until its generic prerequisite is accepted.

### Required harness outcomes

At minimum distinguish: fresh session, valid compatible restored session, unsupported restore, missing declared state, corrupt/incompatible state, interrupted state with unknown effects, and harness terminated without promised output. Explicitly requested resume must **fail visibly** rather than quietly discard state and start anew.

Continuing an agent's conversation does not imply replaying old tool calls. A native checkpoint may record in-flight uncertain effects. The harness's semantics govern that uncertainty, while GIWRI preserves its own distinct physical-Waking ambiguity and retry authority.

## 8. ACP and direct CLI integration

ACP is an agent/client control protocol, **not** a model-provider wire protocol. Profiles may target ACP-capable runtimes or plain one-shot CLIs. ACP compatibility alone does not guarantee session serialization, checkpoint portability, the ability to restore sessions after process exit, or endpoint/configuration overrides.

The profile should state **tested** ACP features and explicitly selected unsupported behaviors. It should not advertise session restoration because an agent knows how to start a fresh ACP session.

ACP wiring may be performed by a Runtime-packaged adapter executable that uses the ordinary Waking stdin/stdout/process lifecycle and writes final artifacts. An adapter should report terminal protocol outcomes distinctly from process exit and can normalize them into a declared output file. ACP traffic must not corrupt GIWRI's declared stdout/stderr slot contract; framed control traffic, diagnostics and semantic results require a defined separation.

**Process budget:** A one-shot native agent (such as Hellion) should not gain a sidecar solely to satisfy this sugar. Generic ACP integrations may initially need an adapter client process when the agent is itself another executable. Benchmark the incremental process, memory and latency cost. Do not claim the proposed executor-resident HTTP broker eliminates ACP client overhead: model API HTTP and ACP are separate protocols.

An optimized in-executor ACP client may be a future mechanism only if it can use an accepted **purpose-neutral** process-channel interface and does not cause new agent-only execution transitions, privileged access or hidden history. This optimization is not a prerequisite for the authoring abstraction.

## 9. Authority, reproducibility and trust

**Runtime authority is authoritative.** An Agent Summon selects an existing named Runtime. Neither it nor its profile may grant new network access, service channels, secret requirements, writable scopes outside the declared Waking view, or executable userspace. A profile declaring requirements can trigger static validation/refusal; it cannot grant them. If the Runtime is insufficient, the author selects or defines a different Runtime under ordinary rules.

The proposed [brokered-service capability plan](https://github.com/cordillera-labs/giwri/pull/151) is **orthogonal** and currently lives on a separate planning branch/PR, not yet an implemented capability. Agent profiles should be able to use such a typed service *when authorized by a Runtime*, without turning the broker into agent-only infrastructure. Provider routing/secret injection cannot be inferred from an agent profile name.

**Trust the pinned harness, not the workspace under review.** A reviewed project is task data, not the source of a newly executable privileged reviewer adapter. The older [plan-review-process plan](../agent-plans/2026-08-29-plan-review-process-plan.md) requires Runtime-provided, pinned reviewer machinery and immutable repository inputs. Keep that invariant for generic profiles.

**Preserve exact source and effective identity.** Profile version, elaborator version, expanded command, normalized authored input, selected Runtime definition, effective non-secret configuration and mapping from source node to generated node(s) must be inspectable. Host-local mutable profile registries cannot affect admitted graph meaning without new definition identity. Model/provider names reported by payloads remain asserted metadata unless independently verified.

**Effects do not disappear under sugar.** Agent tasks calling model services through an effect-authorized Runtime remain subject to the normal default `ambiguous_retry = unsafe` and prohibition on `reuse = "exact"` with granted effects. The profile cannot quietly mark network/model effects idempotent or declare a higher-level agent result equal to another result merely because their prompts match.

**Credentials and private context:** A profile must never embed resolved secrets. Harness checkpoints and transcripts may contain sensitive task data; they are ordinary data artifacts whose retention must be declared and governed by existing capture/evidence rules. Adapter error handling must not leak upstream auth headers or provider diagnostics into retained files/logs.

## 10. Observability: inspect the expansion

The authoring convenience is incomplete unless users can see what it generated. A proposed inspection mode (exact CLI spelling not frozen):

~~~text
giwri explain --expanded implement

Source: ritual.summon.implement
Profile: hellion (effective profile digest + adapter version)
Runtime: coding-agent (resolved pinned Runtime definition)
Compiled summons: implement
Command: ... actual argv ...
Inputs: ... exact causal source slots / targets / access ...
Output slots: workspace -> tree; session -> tree; result -> file
Bindings: ... effective writable scopes ...
Recurrence: ... selected generic prior-value binding or unsupported ...
Authority: ... inherited from selected Runtime; no profile grants ...
Derived policy: reuse, ambiguous_retry, diagnostic_capture, ceilings ...
~~~

Inspection must distinguish authored intent from effective generated fields; show defaults, profile source/version, generated names, artifact origins, and the static witness for rejected or ambiguous recurrence bindings. Do not present a "nice" abstract view while hiding generated edge connectivity and authority-bearing constraints.

The expanded graph should be available to the **same** structural verifier, fault targeting, graph visualization, definition diffing and historical `--why` projection as an ordinary hand-authored graph. Any new provenance is source mapping, not a second system of execution truth.

## 11. Equivalence and conformance tests

Required before acceptance:

1. **Elaboration determinism:** same authored source, effective profile and versioned elaborator produce byte-identical canonical expanded graph, independent of key order, machine, local profile cache or scheduling.
2. **Hand-authored equivalence:** compile one agent declaration and hand-author its command counterpart; compare normalized effective contracts, dataflow, output values and permitted terminal outcomes. Fault, retry, reuse and effect-authority behavior must match.
3. **Authority refusal:** reject a profile requiring unavailable broker/service/secret authority, illegal writable target or unpinned/untrusted executable; no privilege or host-secret resolution from a profile.
4. **Harness state:** verify Hellion and one independent ACP-capable agent produce the contracted state and result under fake/mock inference; verify continuation refusal when unsupported and when a checkpoint is missing or incompatible.
5. **Recurrence semantics:** first entry, uniquely selected predecessor, branch divergence, nested recurrence, mapped instances, failure-evidence and restart cases. No hidden latest-state selection. Until the generic state-edge law exists, reject profile shorthand requiring it.
6. **Internal artifact nonpublication:** a profile staging HOME/XDG/checkpoint content cannot leak it into a `workspace` slot; normal Publish, Git export and named-history routing select deliverables alone; intentional transcript export must require a distinct, inspectable opt-in. Test direct Publish of the internal slot separately to reveal that current low-level schema does **not** yet enforce a generic sink restriction.
7. **Crash/ambiguity:** kill process before/between tool completion, artifact writing and authoritative WakingResult. Assert generic history does not invent success or enable effect-unsafe replay. Failed output artifacts remain evidence when supported, not resolved slots.
8. **Scale:** measure extra process count, cold startup, RSS, file/FD count, checkpoint bytes and terminal time at 1/16/64/256 workers; compare native one-shot, generic ACP adapter and hand-authored command baseline.
9. **Inspectable graph:** expansion listings/source maps and rejected-input diagnostics name the same canonical graph used for execution, with no post-admission topology variation.

## 12. Staged delivery

**A0 — Design reconciliation (this proposal).** Decide profile identity/source and deterministic lowering contract; map older reviewer-harness precedent; enumerate exact current grammar/runtime limitations and future generic dataflow prerequisites. No normative change until reviewed.

**A1 — First-class authoring for fresh/explicit-state work.** Introduce a versioned authoring-surface addition that elaborates a simple Agent Summon to **one ordinary command Summon**. Support Hellion native one-shot first. Profile outputs are ordinary file/tree/collection slots, using current admissible binding/capture semantics. Provide expanded inspection. **Separate internal continuation state from publishable workspace paths, and never include it in autogenerated release/Promotion edges.** Label this as an authoring safeguard, not a low-level publication restriction.

**A2 — ACP harness adapter and interoperability.** Add one independently tested ACP-capable agent profile. Validate session lifecycle, explicit unsupported capabilities, completion and output capture. Decide process overhead on evidence; don't move agent logic into the execution kernel to win a microbenchmark.

**A3 — Generic recurrence state routing prerequisite.** Reconcile the prior-visit relation with the normative generic bounded-recurrence and input-resolution model. If needed, propose a **purpose-neutral**, statically checkable dataflow extension *separately*; no agent-specific backdoor. Only then implement ergonomic "resume on recurrence" lowering.

**A4 — Broader profiles, usability and audit.** Demonstrate at least two harness implementations under one authoring contract, validate fallback/refusal and deterministic identity, and add graph visualization/diff/diagnostic support. Quantify boilerplate saved versus hand authoring.

**Independent generic export-safety follow-up (not an agent-kernel milestone).** Define how a sensitivity/export-eligibility declaration follows a reference through ordinary routing and how Publish, named project-state selection, direct CLI export and future Git sinks demand explicit acknowledgement/declassification. This must be purpose-neutral and separately reviewed; until it lands, profiles must honestly document the low-level bypass and enforce only their authoring-level defaults.

Separate, not prerequisites for A1: future typed JSON slots/results, generic service broker, typed Ritual parameters, in-executor bidirectional process controllers, richer composition facilities. Integrate them only after their own semantic acceptance.

## 13. Documents to reconcile when the proposal is accepted

| Document | Required change |
| --- | --- |
| [technical-spec.md](technical-spec.md) | Add a short authoring-vs-kernel boundary statement, without weakening purpose opacity |
| [authored-surface-schema.md](authored-surface-schema.md) | Versioned Agent Summon/profile grammar **after** identity and lowering are accepted; no present-tense claim that the sketch is valid |
| [workflow-definition-lineage.md](workflow-definition-lineage.md) | Define pinned effective profile/elaborator identity and reconstruction of authored and expanded graphs |
| [semantic-value-and-slot-model.md](semantic-value-and-slot-model.md) | Clarify opaque native checkpoint as an ordinary file/tree output and producer-specific capture adapter; clarify non-publication is about reference/sink policy, not CAS membership |
| [boundary-summon-semantics.md](boundary-summon-semantics.md) and [project-state-lineage-and-selection.md](project-state-lineage-and-selection.md) | Scope a **separate generic** export-safety policy so ordinary Publish, CLI export/Git and named-state Promotion cannot unintentionally select internal continuation slots; do not claim this restriction is implemented |
| [control-execution-semantics.md](control-execution-semantics.md) | Only amend if a **generic** recurrence-source/input law is separately designed and accepted |
| [roadmap.md](roadmap.md) | Track A1 independently of optional A3; no agent-specific kernel milestone |
| [static-analysis-and-workflow-verification.md](static-analysis-and-workflow-verification.md) | Verify compiled graph and report source-mapped witnesses; no agent-specific tool/node category |
| [2026-08-29 plan-review process plan](../agent-plans/2026-08-29-plan-review-process-plan.md) | **Historical precedent; cite, do not rewrite**. Keep its reviewer Runtime pinning and immutable inputs as tests of the new facility |

The independent [Hellion repository](https://github.com/cordillera-labs/hellion) owns its runtime/checkpoint design. GIWRI should neither prescribe Hellion's internal format nor make it the mandatory model for other ACP agents.

## 14. Reconciliation with existing unmerged branches (2026-10-08)

**The section-by-section resolution is recorded in [ACP Summon architecture reconciliation](acp-summon-reconciliation.md).** This companion document replaces the old proposal's fourth executed-Summon-kind premise with pinned authoring profiles, ordinary command Wakings and a Runtime-contained ACP client adapter. It classifies every older section, retains the four artifact/conversation treatment choices and distinguishes portable checkpoints from mutable remote sessions. This proposal and that reconciliation are the joint successor direction; the old branch is historical, not a second accepted semantics track.

**A separate, older proposal already exists:** [`agent/acp-summon-architecture` / `docs/acp-summon-semantics.md`](https://github.com/cordillera-labs/giwri/blob/agent/acp-summon-architecture/docs/acp-summon-semantics.md), dated 2026-09-13. It explicitly advocates `acp` as a **fourth kernel-recognized Summon kind**, dedicated ACP session observations, and custom session continuation authority. That architecture and the current authoring-only proposal **cannot both be accepted as written**. This document deliberately prefers the user-selected stricter invariant: agent/ACP conveniences are source-level elaboration and harness adapters, **never new agent-specific execution-kernel semantics**. A reconciled plan must resolve the conflict openly, not silently cherry-pick compatible paragraphs.

The older proposal contains important design truths to preserve at the *harness integration* boundary:

- Artifact/workspace inputs and conversational state are independent choices; execution ancestry does not automatically provide either.
- A provider-native remote session may be mutable, unavailable or non-forkable; a retained transcript does not prove native resumability.
- Requested native resume must fail closed when the exact source cannot be established; an explicit prior-state choice is required, never a guessed most-recent session.
- Resuming one previously advanced session frontier in two parallel Wakings is **not** equivalent to copying an immutable checkpoint. A harness must prove fork/snapshot semantics before advertising that ability, and operator-visible ambiguity must survive interruption.
- ACP protocol events, tool operations, credentials and permissions need careful isolation and evidence handling; ACP permission approval cannot widen the Runtime's granted authority.

The following older-proposal commitments are **not** carried forward as kernel requirements: a fourth executed Summon variant; an engine-owned ACP session-observation record family; a mandatory protected native-session storage subsystem in the kernel; ACP-only retry/reuse policy branches; ACP protocol/permission state as a new authoritative Waking lifecycle. Where a harness requires external session authority that cannot be packaged as ordinary declared inputs and effective Runtime/service authority, the authoring sugar should refuse or defer that native-resume feature, rather than relaxing the kernel invariant. An integration may expose non-secret event evidence through ordinary declared outputs and apply generic effect/ambiguity policy.

**Do not confuse two meanings of continuation.** The implemented [`feat/m3-resume-continuation` work / PR #126](https://github.com/cordillera-labs/giwri/pull/126) resumes a *pinned GraphInstance* from an exact `ExecutionContinuation` leaf, preserving its previously resolved immutable inputs and Activation identity. Its implementation is already present on `main`. It does **not** implement Milestone-5 **semantic recurrence/revenance**, which revisits a Summon as a *new Activation* with newly resolved causal inputs. The current `main` roadmap still schedules bounded recurrence under M5. M3's exact-frontier/branch-proof ideas are valuable prior art, but **cannot** be used as a substitute for a generic prior-visit artifact selector.

**Reconciliation gate:** the historical ACP claims have been dispositioned in the [companion decision matrix](acp-summon-reconciliation.md). Before any Agent Summon semantics become normative, review that mapping and demonstrate lowering equivalence, genuine ACP isolation, and explicit checkpoint/artifact routing. An exact generic M5 prior-visit source law remains a separate prerequisite for automatic recurrence handoff; neither a 700-line ACP draft nor M3 pinned-GraphInstance resume supplies it.

---

## 15. Open decisions (must be answered before normative changes)

1. **Profile package and identity:** where exactly do profiles live, how are names pinned to content, and how does their source map enter the canonical normalized/elaborated identity without introducing a new authority oracle?
2. **Adapter process mechanism:** can ordinary Runtime-packaged one-shot/ACP client adapters supply lifecycle integration efficiently, or is a general-purpose supervised bidirectional I/O interface independently justified?
3. **Workspace capture correctness:** which ordinary binding and slot combinations can represent editable input + exported complete modified workspace under the currently landed grammar? The example in §6 is schematic until validated.
4. **Recurrence-state binding:** is there an accepted generic, deterministic prior-visit source relation, including first visit and branching? If not, that is a **blocking dependency only for ergonomic automatic continuation**, not for fresh/explicit-state Agent Summons.
5. **Profile customization:** which parameters may vary per authored agent without duplicating the whole profile? Constraints cannot override Runtime capability/secret/source contracts.
6. **Output contract and completion:** how do agent-native success, timeout, refusal, partial work and protocol failure map to generic process status, declared slots and optional typed result values without inventing an engine agent-status family?
7. **Performance:** is native one-shot sufficient for the high-concurrency Hellion target, and what is the observable cost of generic ACP wrapping? A broker in the executor does not answer that question.
8. **Publication safety:** what is the minimum *generic* source-label/sink-eligibility rule needed to make accidental publication or named-state promotion of internal session artifacts fail closed, including direct low-level Publish and CLI export, without turning the kernel into an agent-aware classifier? Until accepted, do not promise more than default isolation/explicit opt-in at the authoring layer.

**Acceptance thesis:** A ritual author can express an ordinary agent task, state handoff and recurrence intent without reproducing harness plumbing; the compiled, inspectable definition uses only generic GIWRI machinery and is behaviorally indistinguishable from hand-authored lower-level commands. Any capability that cannot satisfy that equivalence must be redesigned as a general semantic facility or deferred.
