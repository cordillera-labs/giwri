# ACP Summon architecture reconciliation

**Status:** Proposed reconciliation, 2026-10-08; design decisions for review, not a landed grammar or execution implementation.
**Successor proposal:** [Agent Summon elaboration and harness profiles](agent-summon-elaboration.md).
**Historical source:** [ACP Summon semantics (2026-09-13), unmerged branch `agent/acp-summon-architecture`](https://github.com/cordillera-labs/giwri/blob/agent/acp-summon-architecture/docs/acp-summon-semantics.md).

> **ACP is an integration protocol, not an additional GIWRI execution ontology.**
>
> We retain first-class *authoring* of agent invocations, ACP protocol interoperability, state-handoff ergonomics and source-level inspection. We reject a distinct kernel-executed `acp` Summon variant and agent-specific lifecycle, storage, effect-authority and provenance records.

## Decision and provenance

This is a deliberately **breaking change in architectural direction**, not a reinterpretation of the older proposal as already compatible. The older document said that ACP's bidirectional/sessionful character required a fourth executed Summon kind. Our later decision is stricter: if a mechanism cannot lower into generic command execution and ordinary declared effects, slots, recurrence and provenance, it is a candidate for a *purpose-neutral* lower-level extension—or it is deferred. We must not claim execution equivalence by hiding ACP-specific kernel paths behind a generic-sounding name.

The old proposal never landed as a kernel/grammar change. The current authored schema's executed forms remain command, Capture and Publish. Its reusable profile and session lessons should survive without proliferating a second engine.

We distinguish four objects that earlier discussions partially conflated:

1. **Agent Summon authoring form**: syntax sugar resolving a pinned harness profile and task-specific parameters.
2. **Harness adapter**: real user-space software (inside a normal Waking) speaking ACP or the native one-shot agent protocol, mapping events and session artifacts into declared outputs.
3. **Generic execution kernel**: existing command Waking, Runtime authority, ordinary CAS and result/evidence slots, retry, reuse, graph control and causal history.
4. **Provider-native remote session**: possibly mutable external authority, which may not be exportable, clonable, or safely replayable. Neither an ACP session ID nor an opaque remote session token automatically becomes a GIWRI immutable value.

## Complete disposition of the older document

The numbered sections here refer to the [historical ACP proposal](https://github.com/cordillera-labs/giwri/blob/agent/acp-summon-architecture/docs/acp-summon-semantics.md).

| Old section | Decision | Reconciled owner / mechanism |
| --- | --- | --- |
| 0. Fourth executed Summon kind | **Reject** | Agent/ACP are authored sugar; expand to ordinary command Summon(s). No kernel `acp` variant. |
| 1. ACP differs from one-shot execution | **Retain the problem, replace the solution** | ACP client adapter implements bidirectional interactions inside one ordinary bounded Waking. Avoid stdout scraping and unstructured guesswork; do not change the Waking kernel. |
| 2. Runtime/harness/profile realizations | **Translate** | Runtime definition/realization remains authoritative; exact profile and adapter contract pinned at elaboration, executable implementation supplied by Runtime. Physical/negotiated ACP identity may be emitted as non-secret evidence, not invented as a new mandatory Waking identity. |
| 3. Same bounded Waking authority | **Retain** | Agent child process and adapter run inside ordinary Waking filesystem/effect/resource/secret envelope. No bypass channel to mutable host, GIWRI CAS or registry. |
| 4. Provider session versus observation | **Retain distinction; reject mandatory kernel records** | Portable exported checkpoints are ordinary opaque file/tree artifacts, provenance via existing generic edges/slots. Mutable remote session handles require separate general authority/capability design and cannot be assumed reproducible. |
| 5. Explicit fresh/continue source | **Retain** | Profile validates mode and exact declared state input. No latest-session lookup. Continuation from an unexportable mutable session is deferred unless a separately accepted generic effect/authority model makes it honest. |
| 5.3. Session not an ordinary slot | **Narrow** | A *remote mutable session* is not CAS; an *exported immutable checkpoint* is an ordinary file/tree slot. Do not identify the two or add a universal session-slot kind. |
| 5.4. Session frontier linear unless fork proven | **Retain as adapter safety condition** | Each harness must prove exportable immutable snapshot/fork semantics for concurrent consumers. Otherwise forbid/fail requested fanout; do not invent kernel-owned single-successor session bookkeeping. |
| 6. Artifact versus conversational context | **Retain entirely** | Orthogonal authored inputs/treatments; choose workspace and conversation checkpoint separately. Neither inherits from execution ancestry automatically. |
| 7. Retry versus revenance and exact starting state | **Retain** | Retry keeps one Activation's resolved immutable inputs; revenance creates a new Activation and resolves inputs at that visit. Adapter cannot resume from failed attempt's newest mutable session under a retry. |
| 8. Substitution versus continuation | **Retain distinction; generic mechanism** | Profile defaults to `reuse = "never"`; effects granted by Runtime already preclude exact reuse. No ACP-only reuse rule or silent transcript substitution. |
| 9. ACP permissions and effects | **Retain envelope rule; reject new ACP kernel effect** | All tool/terminal/filesystem activity occurs inside ordinary Waking; ACP approval cannot grant outside authority. Provider interaction needs an existing declared Runtime effect (network or separately accepted typed broker). |
| 10. Profiles and credentials | **Translate** | Profile names non-secret prerequisites; Runtime alone declares secret requirements/effect authority. Credential or account state is supplied via ordinary authorized secret/service facilities—not by capturing `~/.claude` or `~/.codex`. |
| 11. Prompts, files and outputs | **Retain with a publication guard** | Prompt/feedback/workspace from declared immutable sources, ordinary output files/trees through generic slots. Session/transcript output is a distinct internal continuation value: harvested for intentional continuation, **not** automatically exposed as release/project-state output. Direct publication requires explicit opt-in through a future purpose-neutral export-eligibility policy. |
| 12. Structured ACP evidence | **Retain as optional adapter outputs** | Allowlisted, bounded non-secret JSONL/file/collection evidence, with a versioned schema pinned by profile; ordinary artifact provenance. No new universal ACP event record family. |
| 13. Failure, ambiguity, recovery | **Retain safety laws; generic terminalization** | Adapter emits truthful exit status and declared status/error evidence. GIWRI records ordinary WakingResult, including ambiguity without fabricated completion. External session mutation cannot be declared safe to replay by the adapter's optimism. |
| 14. Servitor placement and locality | **Translate/defer** | Compatible Runtime+profile is required; portable checkpoint must materialize under normal dataflow. Host-bound remote session authority may need generic placement constraints in future; no ACP scheduler branch. |
| 15. Context inheritance EAGE treatment axis | **Retain** | Compare four workspace/session treatments by varying declared graph inputs and profiles. Store measured treatment facts as ordinary artifacts/provenance, not kernel hypotheses. |
| 16. New `acp` authored/typed execution fields | **Replace** | New versioned high-level Agent Summon authoring form, statically compiled to current generic grammar. No `acp` executed variant. |
| 17. Twenty ACP-kernel conformance requirements | **Replace test location** | Apply portable tests to elaborator, harness adapter, ordinary generic execution and independent ACP clients; see matrix below. |
| 18. Deferred questions | **Retain or re-scope** | Provider-native session portability, permissions, protected remote authority, fork semantics, typed evidence, UI and performance remain explicit decisions/spikes—not hidden engine commitments. |

**Do not cherry-pick the old conformance list unchanged**: several items explicitly demand the fourth executed kind and ACP session record families that the new boundary rejects.

## Lowering and concrete interaction model

### Native one-shot harness

A straightforward profile (Hellion is the reference specimen) emits one ordinary command Summon with explicit Runtime selection, ordinary input bindings and explicit output slots:

```text
authored Agent Summon
  + pinned native-one-shot profile
        |
        | deterministic elaboration
        v
ordinary command Summon
   argv = hellion run ...
   inputs = task + optional prior checkpoint + optional workspace + feedback
   outputs = result file + checkpoint tree + workspace tree
   Runtime = declared userspace/effects/secrets
        |
        v
ordinary Waking / generic CAS / ordinary recurrence
```

No wrapper process or agent-specific kernel behavior is required when a native one-shot CLI meets the profile contract. Actual output binding shapes must pass existing alias/capture validation.

### ACP harness that lacks a one-shot interface

A pinned **ACP client adapter executable** in the Runtime can speak protocol over stdio to the agent child and translate one bounded task/session exchange to machine-readable artifacts. Both processes run *inside the same ordinary Waking*. The adapter is not a privileged host-side client bypassing the sandbox. It owns ACP initialization, `session/new`/`session/load` negotiation as supported, prompt/stream/cancel handling, and ordinary child-process cleanup.

```text
GIWRI command Waking (sandbox and Runtime authority)
    adapter (ACP client)  <-->  ACP agent process
       |                          |
       +-- result/status file     +-- tool processes inside same Waking
       +-- filtered event file
       +-- declared portable checkpoint (if supported)
```

The adapter must distinguish **ACP turn completion**, **agent process exit**, **result/output validity**, and **Waking completion**. It must not claim model success from text or protocol progress alone. ACP protocol traffic stays on its private child pipes, not GIWRI's outer stdout slot. Correctly handle ACP `cwd`, one active session per worker, feature negotiation, cancellation and bounded stdout/stderr. An agent whose ACP support cannot satisfy the requested contract refuses explicitly.

This has a measurable cost of an additional controller process for ACP-only harnesses. We **do not** promise zero process overhead or demand a new kernel to optimize it away. Native one-shot and ACP adapter paths should be compared empirically. A later *general-purpose* supervised bidirectional process interface might optimize non-agent tools as well, but is not part of initial Agent Summon scope.

### Permissions, broker and trust

ACP tool/permission requests are **protocol-level decisions within the already-authorized Waking**. The adapter may implement a static non-interactive policy such as permit operations that fit the declared sandbox or deny requests; it does not turn ACP's UI approval into an authority-escalation channel. Operations outside the effective Waking authority remain impossible. Interactive mid-Waking human grants cannot be assumed to be a Vigil or retroactive Runtime change and are deferred until a purpose-neutral, explicitly authorized interaction facility exists.

Model API communication is independent of ACP: network/service authority remains on Runtime. A future broker may inject provider credentials outside the sandbox, but neither the profile nor ACP magically grants broker access. An ACP wrapper must not use its own unsandboxed host credentials to defeat this arrangement. Pinned adapter code must come from the selected Runtime, not from untrusted files in the project under review.

## Session classes and the exact honesty rule

There are **three physically different continuation mechanisms**, not one boolean "resumable" feature:

| Mechanism | Can become ordinary declared GIWRI dataflow? | Initial policy |
| --- | --- | --- |
| **Portable transcript reconstruction** | Yes, when enough visible context exists and provider supports reconstruction | Explicit input artifact; label as *reconstruction*, not native identical session |
| **Exported immutable native snapshot/checkpoint** | Yes, when adapter exports complete versioned state and can restore from copied bytes | Explicit file/tree input/output; validate version, provider, workspace assumptions, and snapshot/fork properties |
| **Live mutable remote/provider-native session** | Not solely by storing a token or session ID as CAS bytes | **Defer** automatic native continuation until protected authority, exact-frontier reproduction and exclusive-advance/fork behavior are supported by a separately reviewed generic effect mechanism |

A provider session identifier is potentially a secret, or at least a reference into mutable external state. Its inclusion in a file does not turn its referent into an immutable snapshot. No profile may claim deterministic replay or simultaneous independent children by merely cloning the bytes of such a handle.

A profile may advertise `fresh`, `reconstruct`, `restore-exported` separately; it must not advertise `native-resume` when only a transcript exists. Session compatibility includes adapter identity/version, provider, current model features, checkpoint schema, and necessary workspace identity when the harness requires it. The exact compatibility set is harness-dependent.

**Handoff across recurrence:** the graph must select *both* the previous workspace artifact (if requested) and the previous conversation artifact (if requested) via explicit causal predecessor bindings. A profile generates the path plumbing; it cannot select a predecessor at Waking runtime. Until a generic recurrence-state source law is implemented and verified, authoring can use explicit predecessor binding where supported or fail closed for the automatic `resume-on-recurrence` shorthand. M3 GraphInstance **execution resume** does not solve M5 semantic **revenance** input resolution.

### Treatment matrix preserved from the old design

| | Session fresh/reconstructed independently | Explicit supported session restore |
| --- | --- | --- |
| Fresh workspace | Neither prior state; independent sample | Session context only |
| Selected prior workspace | Artifact context only | Both artifact and conversation context |

In the right-hand column, "session restore" means a reproducible exported state or separately supported authority contract—not "hope the provider remembers."

## Crash, retry and observed results

The two persistence layers do not certify each other:

- **GIWRI WakingResult** certifies what the generic executor observed about process completion and declared outputs, subject to the normal durability contract. It cannot certify a native provider session's hidden state.
- **Harness checkpoint** is an ordinary retained value whose contents/validity are asserted and checked by the adapter. The kernel does not decode it or treat its existence as process success.
- **ACP events** may be retained by explicit bounded output/evidence policy; partial events prove neither completion nor safe replay.

An effectful Waking lost after an external provider operation has the same generic ambiguity default as other effectful work. A retry uses the **same Activation's resolved inputs**; the adapter must never substitute newer remote session state left by the failed Waking. For mutable native remote sessions, inability to return to the exact selected frontier can block retry even if ordinary filesystem inputs were preserved. Treat that as unsupported in initial adapters, not as an agent-specific kernel retry algorithm.

A completed checkpoint written but not admitted as a resolved output under an authoritative result cannot be consumed as though it were successful state. When GIWRI explicitly routes supported failure evidence, the author may use it without converting it into a successful resolution. These are general result/evidence rules.

## Compilation, reproducibility and evidence

The elaborator resolves a **specific profile content identity and elaborator version** before running. Its expansion pins all execution-relevant artifacts: command/argv; Runtime reference; declared input/binding/output contract; any non-secret adapter arguments (including prompt, model and continuation choice); and static dataflow. Runtime secrets *values* and mutable physical realization identities remain governed by established laws, not folded into the profile hash.

The expansion must survive normalized/elaborated identity checks and provide a source map: author `agent` declaration -> compiled command(s)/slots/edges. A fixed definition+profile produces the same executable graph on a second machine; if a profile changes, admission cannot silently rebind the old meaning. `giwri explain --expanded` (illustrative) shows the actual command, bindings, source selection, effects and policy before any Waking.

**Structured event output is valuable but not kernel truth.** The ACP adapter may export bounded/versioned, allowlisted events with tool-call categories, timestamps, turn progress and provider-reported usage; the graph captures it as a normal file/collection. A separate analysis layer calculates statistics and compares the four context treatments. Credentials, raw auth headers and arbitrary vendor event streams must not be retained by default.

### Internal session artifacts are not ordinary release outputs

**General design owner:** [Artifact exposure, publication eligibility, and deliberate release](artifact-exposure-and-publication.md) defines proposed sink guards and intentional publication of internal references. These are purpose-neutral requirements, not ACP-specific kernel records or new CAS identity.

**Capture for continuation is not Publish or Promotion.** The profile must put checkpoint/transcript and other private harness session material in **declared, disjoint internal output paths**, outside the deliverable workspace tree and the project-root Git worktree. These output slots are still ordinary immutable CAS file/tree values for explicit recurrence routing, and must remain visible in the expanded graph and historical provenance. They should not be picked up by automatic workspace packaging, default Git operations, project-root Publish, or named project-state lineage advancement.

The normal user-facing output set consists of deliverables; an internal `session` or `events` slot requires explicit selection even to expose it as a deliberate archive/export. It should be hard to accidentally publish a session directory while publishing a candidate source tree. Ignoring it via `.gitignore` alone does not suffice because forced Git adds, nested session state and broad captured trees can defeat that convention. Keep the harness's HOME/XDG/session directories and checkpoint export distinct from workspace and avoid indiscriminate ACP raw-event retention.

A digest alone does **not** carry private/public meaning: the same CAS content may be reached through distinct reference/provenance paths. Initial Agent Summon *elaboration* can avoid auto-generated dangerous edges and reject direct publication of generated internal slots at static authoring time, but this does not prohibit a separately authored ordinary low-level Publish operation or explicit CLI export of the underlying immutable value. Stronger end-to-end default-deny handling therefore requires a separately specified **purpose-neutral export eligibility/declassification rule** checked by generic Publish, Git/export and project-state Promotion sinks. It must not create an ACP-specific engine exception; the [Agent Summon proposal §6.1](agent-summon-elaboration.md) records the scope and current gap.

Existing named Ritual history (Grimoire/Bloodline) is not a directory where harness transcripts are implicitly saved; named project-state lineage and project-root projection are different operations, both requiring that internal state not ride along as an accidental part of a selected deliverable tree. The ordinary execution provenance can still name an internal state digest and CAS retention may preserve the bytes. That is not a confidentiality guarantee: authorized CAS access, backup/replication, sensitive retention and deliberate explicit export remain separate concerns.

## Conformance gate and unresolved dependencies

The reconciled design should be tested at the boundary it actually uses:

| Specimen | Must prove |
| --- | --- |
| Hand-authored versus expanded | Same ordinary Waking execution contract, authorization, results, retry/ambiguity, output binding and historical evidence |
| ACP independent client interoperability | Session init, correct `cwd`, negotiated features, turn completion, cancellation, EOF/child exit, malformed streams |
| Safe sandbox | No ACP terminal/file/permission request exceeds ordinary Waking authority; no host-side adapter escape |
| Snapshot correctness | Native checkpoint export/import across new processes; incompatible/missing state refuses; transcript reconstruction is labeled differently |
| Mutable session honesty | Two independent continuations cannot accidentally share a mutable provider frontier; unexportable state is not claimed as CAS reproducibility |
| Causal recurrence | First visit, exact prior source, divergent branches, mapped children and failure evidence; no implicit latest state |
| Replay ambiguity | Crash windows between provider/tool effects, checkpoint output, process completion and durable WakingResult; no fabricated success |
| Profile identity | Mutated profile without a new pinned definition refuses or produces a distinct graph identity; no dynamic profile lookup |
| Nonpublication by default | Profile stages session/HOME/checkpoint output outside deliverable trees; generated Publish/Git/Promotion never selects internal slots; direct generic Publish remains a visible limitation until generic export eligibility lands |
| Intentional state export | Explicitly select one internal artifact and destination; require a separate acknowledgement/declassification boundary when a generic policy is available, without silently making all checkpoints release artifacts |
| Performance | 1/16/64/256 workers, startup/RSS/FDs, with ACP adapter vs native one-shot vs hand-authored command |

**Blocking design decisions before implementing automatic continuation:**

1. Establish a purpose-neutral, deterministic prior-visit value-selection mechanism for M5 bounded semantic recurrence. This must not confuse M3 continuation with a new Activation.
2. Prove the current output slot/binding law can capture an edited workspace and checkpoint as declared file/tree values; otherwise correct the *generic* slot/export model before promising the syntax.
3. Pin the effective profile, adapter and elaborator with a canonical identity under the existing authored/elaborated graph model.
4. Decide an ACP adapter's process confinement and cancellation fixture using real Linux sandbox behavior, not a mock that proves only JSON parsing.
5. If live remote sessions are demanded, design a separate **purpose-neutral** protected external session/capability interface, including mutable frontier semantics and recovery; do not reopen the old ACP-specific kernel change by stealth.
6. Design a **purpose-neutral** protected-export/source-label rule if a hard refusal is required for ordinary low-level Publish, named project-state Promotion and direct Git/export paths. Until then claim only separate paths and safe Agent Summon authoring defaults, not universal nonpublication.

**Recommended implementation order:** native Hellion one-shot fresh and explicit checkpoint -> independent ACP adapter fresh -> exported snapshot restore with explicit inputs -> generic recurrence source law and automatic handoff -> optional mutable remote sessions through separately accepted generic authority.

## Documents / branches

- [Agent Summon elaboration](agent-summon-elaboration.md) is the successor, proposed architecture.
- [Older ACP Summon architecture](https://github.com/cordillera-labs/giwri/blob/agent/acp-summon-architecture/docs/acp-summon-semantics.md) remains historical evidence. Do **not** merge its fourth-executed-kind clauses into the current normative specifications.
- [M3 execution continuation semantics](definition-bundling-and-continuation-semantics.md) have a different purpose; PR #126 was merged. M5 semantic recurrence remains planned in [roadmap.md](roadmap.md).
- [State-transition and dataflow](state-transition-and-dataflow-semantics.md) already mandates unchanged retry inputs and explicit routing of prior evidence.
- [Effect authority](effect-authority-semantics.md) and [Runtime secrets](runtime-environment-and-secret-semantics.md) remain normative for sandbox and credentials.
- [Brokered service capabilities plan, PR #151](https://github.com/cordillera-labs/giwri/pull/151) is orthogonal: provider HTTP API access, not the ACP control protocol.

**Acceptance rule:** If an apparently convenient Agent/ACP feature requires an extra kernel-executed Summon kind, new engine-private ACP session database, hidden causal selection, or a special retry/provenance path, then the feature has **not** been reconciled. Either express the missing facility as a purpose-neutral generic primitive with its own independent justification and conformance, or defer that feature.
