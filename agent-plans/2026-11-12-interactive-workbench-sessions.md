# Interactive Workbench: persistent sandboxes as Ritual clients

**Status:** Proposed product architecture and implementation plan (2026-11-12); not a modification to settled GIWRI execution semantics.
**Branch:** `feat/interactive-workbench`, based on `ui/prototype-convergence`.
**Core reference:** A coding agent edits a persistent private project, invokes the ordinary build/test/benchmark/lint Ritual, inspects its measured results, and repeats. That same reusable Ritual is also embedded in a larger agentic bug-fix Ritual.
**Preimplementation designs:** [S0 measured session-sandbox mechanism spike](2026-11-12-workbench-sandbox-mechanism-spike.md); [session-to-Ritual dispatch integration contract](../docs/workbench-session-ritual-dispatch-contract.md). Both are proposed, not implemented or measured.

## Product position

Rituals are best for repeatable, scoped, measurable work. Workbench sessions are for open-ended work, including development, debugging, Ritual design, exploratory experiments, and monitoring. Neither is a substitute for the other.

A Workbench session is a **long-lived, sandboxed development environment** with persistent private project state, an interactive terminal, a human/agent transcript, supervised child processes, development servers, previews, and structured access to GIWRI. A Ritual remains a **revision-pinned graph** with normal GIWRI Activation/Waking provenance, inputs, output contracts, reuse, and resource policy.

The critical integration is **session invokes Ritual**. The Workbench is a client of existing GIWRI authoring, Capture, execution, evidence, and Publish interfaces; it must not implement a second workflow runner.

The inverse, **Ritual reuses Ritual**, has a different execution shape: the existing direction in `docs/git-interoperability-and-lifecycle-hooks.md` §“Recursion and reusable components” is **static definition-level import, flattened at elaboration into one known graph and one GraphInstance**. There is no runtime recursive invocation of GIWRI inside a Waking. `docs/definition-bundling-and-continuation-semantics.md` §4 defers import/module authoring, so this is a future composition capability, not an implemented feature. Do not treat the interactive session as a back door around the graph's static-topology contract.

## The two user journeys share one reusable operation

### A. Difficult feature work, interactive

1. Operator opens a session on a project, selects a Claude Code, Codex, Pi, or plain-terminal environment.
2. The host materializes a private writable descendant of a captured project state, preserving it across turns, disconnects, and process restarts as explicitly defined by session lifecycle.
3. The agent edits code, reads diagnostics, starts a local development server, and optionally shows a web preview.
4. The agent invokes `build-test-benchmark-lint` through a **host-brokered GIWRI tool**. The host captures an immutable snapshot of the session worktree (according to declared Capture policy), selects an exact Ritual revision, supplies explicitly bound inputs, and dispatches an ordinary GraphInstance.
5. The session links to the resulting GraphInstance and receives progress, outcomes, diagnostics, recorded timings, test artifacts, and benchmark outputs. Workbench messages are not authoritative execution results.
6. Agent/human updates the private workspace and invokes the same Ritual again on a **new snapshot**, without silently editing any earlier inputs or graph instance.
7. Operator reviews the candidate and, when appropriate, explicitly Publishes via the normal preimage/reconciliation checks. Nothing publishes merely because tests pass.

### B. Routine bug fix, automated

1. A higher-level `bug-fix` Ritual contains author-declared agent, edit, validation, selection, and review steps.
2. Where reusable definition imports are supported, its authored definition **statically embeds** the same `build-test-benchmark-lint` component; all imported structure and effects are known and pinned before the parent graph executes.
3. Imported Summons retain ordinary GIWRI scheduling, Activation/Waking, reuse, input, effect, and provenance semantics. There is no independent child graph instance created by import.
4. A human can inspect the larger run from a Workbench session, and an authorized Workbench agent can initiate and follow it. An agent running *inside* one of the parent Ritual's Wakings must **not** gain an ambient tool to dispatch arbitrary new GIWRI graphs.
5. Until static imports ship, an author must inline the equivalent definition, use supported authoring-time generation that produces a fully validated pinned graph, or invoke the test Ritual separately from a **Workbench host**. Do not pretend that runtime recursion is already supported.

The invariant is that **one conceptual reusable operation can be authored once, invoked on its own by a session, or composed into a broader declared workflow**; its version and resolved execution contract remain visible in the evidence. Import identity and longitudinal correspondence need explicit design before coding composition.

## Proposed component boundaries

```text
Desktop (Svelte/Tauri) or future remote UI
  session browser / chat / terminals / preview / graphs / metrics
                       |
              versioned host API
         commands + replayable event stream
                       |
Workbench execution host (local first, remote later)
  durable session metadata + transcript/event log
  private workspace + snapshots + materializer
  sandbox/PTY/process/service supervisor
  harness adapters: Claude Code / Codex / Pi / terminal
  tool/authority broker + approval enforcement
  Ritual dispatch + authoritative evidence reader
                       |
             shared GIWRI Rust APIs
       Capture/CAS  Definition history  Graph engine
```

The existing desktop `HostBridge` transports primarily read-only static-definition facts. Do not couple its presentation components directly to local filesystem paths, PTY handles, desktop-owned process IDs, or in-process engine internals. A local execution-host adapter may call Rust libraries directly in V1; stable request/result/event operations and opaque session/execution identities leave room for remote transport later.

Remote-first **separation of roles** is required; remote execution itself is not V1. The future desktop may run in one place while workspace files, agent harnesses, tool execution, test servers, and Ritual execution live on one or more remote machines. The host advertises supported capabilities and isolation/enforcement profile. Client disconnect does not imply session deletion. A resumable transcript does not prove the underlying processes survived: show these as distinct states.

A remote host must not make browser trust the agent's HTTP origin as GIWRI's application origin. Preview service routing, authentication, WebSockets, origin policy, port ACLs, and process lifetimes need explicit contracts and end-to-end tests.

## Session persistence, snapshots, and provenance

Session transcripts are **machine-persistent** by default, separate from the authoritative GIWRI history and object store. Record append-only events with stable session/event IDs and causal parent/reference fields where known: human messages, agent responses, tool requests and decisions, tool results, terminal excerpts, workspace checkpoints, and links to GIWRI invocations. Reopening the UI replays the durable event stream. Support pagination and output redaction, secure local file permissions, retention/export controls, and recovery after interrupted writes. Do not indiscriminately persist secrets or treat an incomplete stream as a completed result.

The private workspace is a working projection, not the user's project root and not an authoritative CAS object. A session snapshot preserves a selected immutable tree under an explicit Capture boundary. Prefer CoW/reflinks, immutable shared expanded trees, or an overlay with private writable layers; ordinary copy must remain correctness-equivalent. Never give the sandbox a writable alias into GIWRI's CAS, record store, or workflow-definition history.

Record **links, not identity conflation**, between session events, immutable workspace snapshots, exact RitualRevision, GraphInstance, principal, invocation cause, and executor. `docs/principal-and-invocation-provenance.md` already separates principal, invocation, executor, and content authorship; reuse those semantics. A session agent invoking a Ritual is not necessarily the author of all files it captured, and a process running inside a Waking is not automatically authorized as a session principal.

When output artifacts from a Ritual are useful to the ongoing session, offer an explicit review-and-apply into the private session tree. Do not overwrite edits made while the Ritual was running; compare against the captured preimage. Publishing the private session's result to an external project remains a separate privileged transition.

## Sandboxing and resource availability

The sandbox is part of the Workbench's core value, not an optional command wrapper. **The Workbench Host and agent payloads remain unprivileged even when Linux setup needs privilege.** Compare no-runtime-broker operation under administrator-predelegated cgroup/storage resources against an **optional reviewed Senashul native OS adapter** for narrowly typed resource provision/inspect/terminate operations; do not make Senashul a required dependency or pretend its current experimental implementation already supports session orchestration. A minimal GIWRI-specific helper is a fallback to evaluate, not a second daemon to build by default. The spike specifies this comparison. The existing `giwri-sandbox` implementation confines individual Wakings. Its resource contract does **not** demonstrate full session-tree CPU, memory, process-count, or persistent-disk quotas. A long-lived interactive sandbox therefore needs its own measured `SessionEnforcementProfile`, explicitly distinct from `EffectiveResourceCeilings` on each Waking.

Requirements:
- Confine the whole session's agent and descendant processes, including servers, terminals, and test-runner children; preserve isolation of engine-private paths and other sessions.
- Offer configurable per-session ceilings where the execution host can enforce them (CPU, memory, process count, disk bytes/inodes, and lifetime/idle limits are useful candidates); distinguish configured limits, observed usage, and verified enforcement.
- Refuse a required enforcement level rather than silently weakening it. A host lacking an optional quota may offer a clearly labeled reduced profile only when that is explicitly permitted by policy.
- Benchmark Linux cgroup v2 and mount/filesystem quota options as **candidates**, not as accepted mechanisms. Account for processes that fork, exec, detach, and serve traffic after the initiating terminal has exited. Keep session-machine concurrency/admission distinct from per-session quotas and from per-Waking ceilings.
- Bound exposed network authority, filesystem imports, external effects, credentials, and service-preview ingress. Existing Waking network capability is coarse; it is not an adequate fine-grained Workbench firewall.
- Preserve the existing GIWRI prohibition on granting a Waking ambient access to GIWRI administration or a nested project instance. The Workbench host broker operates outside sandboxed user-code authority.

A full coding session must support normal editors, build systems, full test suites, interactive TTY, debuggers where the host allows them, and at least one test HTTP server previewed through an authenticated, session-scoped relay. These are required acceptance scenarios, not polish.

## Harness and tool adapters

Support Claude Code, Codex, and Pi through separately versioned adapters over supervised installed harness processes. Preserve native interaction where useful (terminal protocols, session resume, structured events, approvals, tool calls). Do not assume the providers share one common protocol or that each supports resumability. Provide a plain interactive shell fallback and capability discovery, rather than faking missing provider features.

A **host-brokered tool catalog** should expose:
- project/session snapshot, diff, checkpoint, artifact browsing, and private workspace apply;
- Ritual catalog, exact revision, parameters, schema and validation;
- Ritual dispatch on an explicitly captured session snapshot;
- graph instance observation, `why`/provenance, outputs, evidence, and measurements;
- draft Ritual authoring, semantic diff, lineage recording, and explicit selection;
- preview-server management and explicit publication operations.

The host authorizes every sensitive tool request independently of what an LLM or a process prints in a transcript. Agent tooling never receives a direct GIWRI administrative socket or credentials merely because it runs in a Workbench sandbox. Explicit approvals are host operations, not an invented escape hatch from a pinned Waking.

## Learning from real work: extraction and measurement

Persistent sessions create a valuable **research corpus of real engineering practice**. A proposal engine can inspect session activity and suggest reusable Rituals or improvements to existing ones. This is a **proposal/analysis capability**, never an automatic conversion from tool logs to executable authority.

Candidate extraction pipeline:
1. Select a bounded set of real sessions and their linked GIWRI invocations.
2. Identify repeated procedures: commands, filesystem effects, prerequisites, inputs/outputs, test selection, checks, decision points, and success/failure evidence.
3. Distinguish incidental interactive exploration from stable reusable procedure. Detect hidden environmental dependencies and unsafe external effects.
4. Propose a draft Ritual with explicit binding and Runtime requirements, conservative `reuse = never` until determinism is established, and explicit authority review.
5. Validate, compare against existing Ritual versions, record intended lineage, and use empirical study to judge whether the new Ritual actually helps.

Do not treat a transcript as ground truth for resource cost, tests passing, causality, or correctness. Prefer recorded GIWRI evidence whenever available.

**Metrics** come primarily from repeatable operations executed as Rituals, even when invoked by a session. A test Ritual can emit a machine-readable result artifact (for example parsed test-case statuses), a benchmark Ritual can emit structured measurements, and both retain pinned inputs and versioned result schema. Test-pass rate, flakiness, latency distributions, failure category, build duration, memory use, regression rates, and iteration count are **derived analytics**, not magic fields the kernel pretends to infer from arbitrary output.

Compare results by appropriate dimensions: Ritual revision/component lineage, input snapshot, Runtime realization, platform/cohort, toolchain and test definition, execution environment, and whether results were reused. A pass-rate claim must specify denominator, time window, and cohort; a runtime comparison must not silently mix differently scoped measurements or reuse-substituted results.

Link session-level outcomes to Ritual results to investigate questions such as “Did adding this test Ritual reduce failed bug-fix attempts?” and “Which interactive debug paths commonly become successful automated fixes?” Avoid promoting observational correlations to causal claims without controlled comparisons.

## Milestone-1 proof boundary

The first **product acceptance milestone** spans the minimal necessary portions of slices 1–3 below. It is not complete when a sandboxed terminal merely opens. An unprivileged, persistent session must edit a real small Rust project, invoke the **real GIWRI engine** against immutable snapshot A, change source and invoke the same pinned test Ritual against snapshot B, observe and compare the two authoritative results, then close and reopen the desktop without losing its session, workspace, transcript, or run links. Duplicate request/recovery cases must not produce duplicate graph instances. See D-01–D-14 in the dispatch contract.

Before production implementation, S0 must demonstrate the required host isolation and truthful resource enforcement on a specified Linux host; the dispatch library seam must separate project authority storage from the frozen session Capture source, and preallocate stable run identity before admission. Do not consider a passed simulated command or an unsandboxed test a substitute for these gates.

## Implementation slices

1. **Contract and proof harness:** versioned Workbench host commands/events; persisted session/transcript; one sandboxed terminal with measured isolation capabilities; explicit detach/recovery behavior. Test process death, restart, and unavailable enforcement.
2. **Real interactive development:** CoW-backed persistent workspace, snapshot/diff/review, Claude Code/Codex/Pi adapters, multi-process and dev-server lifecycle, authenticated HTTP/WebSocket preview. Exercise full build/test loops inside an isolated project.
3. **Ritual bridge:** invoke a selected, exact revision against a captured session snapshot; link GraphInstance/evidence into transcript; compare two invocations; review/apply produced artifacts. This is the core vertical slice and should be prioritized with slice 2, not deferred until after UI polish.
4. **Ritual authoring and observability:** edit/validate/record a draft through shared GIWRI history APIs; show graph and measurements alongside session. No parallel document-history implementation.
5. **Analysis and reusable components:** mine real session history for Ritual proposals, expose derived test/benchmark analytics, and implement future static definition imports under a separately reviewed authoring/elaboration plan. Preserve one-graph semantics.
6. **Remote execution host:** use the already factored host protocol for authenticated remote session attach, materialization, event replay, access-controlled previews, and execution placement. Avoid requiring remote infrastructure for local V1.

## Open questions to settle before implementation

- Which concrete host lifetime model makes persistent terminals survive desktop exit, and which states are recoverable after host restart?
- What are the exact machine-local transcript retention, export, privacy, redaction, and integrity guarantees?
- Which Linux mechanisms can enforce a **whole interactive session** resource profile under realistic agent/build/server process trees?
- What is the narrowest authenticated session preview relay that supports dynamic ports and WebSockets?
- Which harnesses offer structured tool/event transports, and which need a PTY-first adapter?
- How are session snapshots admitted/captured without accidental inclusion of credentials or mutable external paths?
- What correlation is needed beyond current principal/invocation metadata to navigate session→GraphInstance and provenance→session?
- How does future static Ritual import pin dependency versions, avoid namespace collision, expose input/output bindings, and preserve component lineage and analytics?
- What denominators and extraction contracts are needed for meaningful cross-run test/performance analytics?

**Non-goals for the first slice:** remote execution itself; spawning arbitrary nested GIWRI instances from inside Wakings; general autonomous Ritual discovery in the engine; making session transcripts authoritative graph facts; replacing existing Waking sandbox or rewrite of frozen execution semantics.
