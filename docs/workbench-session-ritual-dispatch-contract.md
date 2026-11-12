# Workbench session → Ritual dispatch integration contract

**Status:** proposed application/engine integration contract (2026-11-12), not a change to frozen execution semantics.
**Scope:** one persistent Workbench session invokes an independently revision-pinned GIWRI Ritual, then follows and compares its recorded results; local execution host in milestone 1, remote-capable interfaces.
**Companion:** [Workbench architecture plan](../agent-plans/2026-11-12-interactive-workbench-sessions.md) and [interactive sandbox mechanism spike](../agent-plans/2026-11-12-workbench-sandbox-mechanism-spike.md).

## 1. Existing implementation and binding constraints

Inspect the actual code before implementing this plan:

- `crates/giwri-cli/src/awaken_command.rs`: production execution composition and preflight, currently private to the CLI. It reads `giwri.toml` once through a held `ProjectAnchor`, resolves the exact definition association, performs **one project Capture at GraphInstance admission**, builds a `GraphInstanceRecord` and a root `ExecutionContinuationRecord`, admits both before traversal, and emits machine NDJSON events **after** their facts are recorded.
- `crates/giwri-engine/src/provenance.rs`: `GraphInstanceRecord` is currently identified by `RecordId` of kind `GraphInstance`, not by an independently assumed `GraphInstanceId`. The CLI creates it via `RecordId::generate(RecordKind::GraphInstance)`; a separate `ExecutionContinuationId` identifies the root continuation. Persist and return the actual identities.
- `docs/boundary-summon-semantics.md`: admission Capture is exactly once per graph instance, under the parsed project's `[capture]` grant, before any Activation executes. A result must pin the immutable project tree and exact elaborated Ritual.
- `docs/principal-and-invocation-provenance.md`: principal, invocation cause, executor, project attribution, and content authorship are separate. Existing historical discussion of no production GraphInstance record predates the code described above; never use that older absence as an implementation premise.
- `docs/git-interoperability-and-lifecycle-hooks.md` §§“GIWRI commands inside an execution view” and “Recursion and reusable components”: **no GIWRI CLI/admin access from inside a Waking**, and future reuse between Rituals is **static definition import**, not a runtime child invocation.
- `apps/giwri-desktop/src/lib/host/bridge.ts`: desktop currently offers primarily read-only projections. The Tauri client must not grow its own execution rules.
- `docs/storage-and-execution-view-semantics.md`: immutable state, process-visible materialization, and Publish are different operations. Materialization optimization cannot change semantics.

**Do not use the current CLI `run_anchored_with_association` directly on a live session worktree.** It assumes a held root for configuration, Capture, GIWRI store, and boundary operations. A mutable Workbench tree can change while that admission walk runs, and an unrestricted boundary Publish could target a live project unexpectedly. The first implementation must introduce a narrower **shared Rust application-service seam**, using the existing engine components, not fork the CLI scheduler.

## 2. Actors, lifetime, and authority

```text
Svelte/Tauri client          local Unix socket / future authenticated transport
        |
        v
Workbench Host (long-lived, unprivileged; durable request/event ledger)
  |      session supervisor + isolated mutable workspace
  |      optional typed Linux resource broker (Senashul or predelegated OS)
  |      host-side approval and per-session tool broker
  |      prepared snapshot + Ritual dispatcher
  |
  +-- GIWRI engine libraries: history association, admission Capture,
  |      GraphInstance/root continuation admission, traversal, recovery
  |
  +-- GIWRI canonical project store / CAS / registry (never sandbox mounted)
        |
   ordinary Waking sandboxes (separate from Workbench sandbox)
```

- **Session:** host-local durable `SessionId`, with one mutable private working tree and a machine-local append-only transcript. A session may have zero, one, or many Ritual invocations and can outlive the desktop.
- **Ritual invocation:** independent revision-pinned GIWRI execution with its own authority, resource limits, retries, and provenance. Dispatch from a session does **not** imply execution inside the session's sandbox or under the session's CPU/memory quota.
- **Principal:** resolve authenticated/asserted user or agent identity through host policy; retain the existing GIWRI `PrincipalUse` distinctions. Never infer principal from process name or TTY.
- **Execution host:** validates any request, not just whether the desktop enabled a button. The sandboxed harness has only a **narrow per-session tool proxy**, not the GIWRI admin socket, raw store path, or unrestricted CLI access. The proxy authenticates its caller against the session it serves and authorizes **every action**; session IDs in client JSON alone confer no authority. No proxy is mounted inside a Waking.
- **Effects:** capabilities declared on the selected Ritual still govern its Wakings. The Workbench cannot grant extra authority by dispatching it. Host policy may additionally refuse high-risk Rituals or require approval; an approval is never a mutation of an already-pinned Waking envelope.
- **M1 safety restriction:** execute command-only test/build Rituals (plus normal *admission* Capture). Reject reachable explicit boundary Capture/Publish Summons and other unsupported external mutable crossings until their source/destination routing has been separately reviewed. Do not silently redirect a declared Publish to a live checkout.

## 2a. Optional Linux privileged-resource broker (Senashul candidate)

The **Workbench Host remains unprivileged**. Some Linux installations may require elevated authority to establish persistent cgroup delegation, storage quotas, or restricted operating-system resources; that authority is external to the host. These options are interchangeable **at the session-resource provisioning boundary**, not at the Ritual engine boundary:

1. OS resources are predelegated during installation via root-owned systemd configuration; the unprivileged host uses them without runtime privilege.
2. A reviewed, narrowly typed **Senashul native OS adapter** supplies only the missing privileged resource-preparation, inspection, and termination effects (subject to Senashul's per-operation allow/propose/deny rules).
3. If necessary and justified by S0, a minimal GIWRI-specific privileged helper provides a fixed subset that neither systemd delegation nor Senashul can safely supply. Do not implement competing privileged daemons prematurely.

`cordillera-labs/senashul` currently **does not implement** GIWRI resource/sandbox operations. Its `docs/architecture.md` disclaims sandbox construction and supervision; `docs/privileged-operation-boundary.md` forbids arbitrary root process execution in hardened mode. The potential Senashul integration therefore requires **new reviewed typed operations**, not broadening its local-exec pilot into an interactive privileged agent environment. It remains optional, and its current experimental security posture must not be represented as a hardened isolation guarantee.

This privileged backend may act on **registered, root-controlled resource handles**, never on caller-selected PIDs, arbitrary cgroup paths, systemd units, UID identities, mount destinations, executable paths, environment, or command strings. Bind the handle to the kernel-authenticated host caller and adapter-owned allocation record. The host owns agent launch, PTY, lifecycle, project data, transcript, and Ritual dispatch; Senashul does not supervise the session and does not receive raw CAS, source code, agent prompts, or Ritual arguments.

**No transitive authorization:** a Senashul approval for `resource.provision` does not grant the sandbox permission to call GIWRI, does not authorize Ritual side effects, and does not grant arbitrary subsequent `resource.terminate`. Conversely, approval of a GIWRI test Ritual is not permission to change OS quotas. Keep the two policy decisions and audit IDs separately correlated in the machine-local session ledger.

**Failure and recovery:** provisioning is an asynchronous, potentially approvable host operation. Before approval the session must not be called `running`, and the host must not freeze a live worktree while waiting for approval. After an interrupted broker action, query broker receipts and observed kernel state before retry or cleanup; mark it `needs_reconciliation` if actual effect is unknown. If the broker is absent or denies required enforcement, refuse the session or new operation rather than weakening resource limits. A predelegated host is not required to install Senashul.

**Execution separation is unchanged:** each dispatched Ritual still runs under its own `EffectiveResourceCeilings` and authoritative GIWRI execution path. It does not inherit Workbench quotas just because the session obtained its resources through Senashul. Remote hosts can report the same effective `SessionEnforcementProfile` while choosing different local provisioning backends.

## 3. Public API shape (proposed; names/types not yet implemented)

The versioned Workbench-host API is transport-neutral. Initial transport: local Unix socket; remote authentication and stream transport remain independent future adapters. Public requests carry opaque identities and logical references; never process IDs, arbitrary engine store paths, or UI-owned file descriptors.

- `DispatchRitual { session_id, request_id, selector, entries, arguments, snapshot_policy, observed_session_revision?, approval_reference? }`
  - `request_id`: caller-generated UUID unique within one session; **idempotency key**, not GIWRI run identity.
  - `selector`: exact `RitualRevision` **or** exact pinned authored-definition identity with explicit unbound/history-association choice. Named Bloodline/alias may be a convenience input only if the host resolves it to **one exact revision during preflight**; conflicting/rival selection refuses. Never interpret `latest` at replay.
  - `entries` and typed `arguments` are explicit, validated against the selected definition. Values affecting execution belong to the effective configuration, not descriptive metadata.
  - `snapshot_policy` identifies the approved project Capture boundary and session snapshot method, not an arbitrary host path.
  - `observed_session_revision` optionally enforces compare-and-set against the mutable session generation; stale requests refuse before Capture.
- `GetDispatch { session_id, request_id }`: stable state, snapshot reference, admitted GraphInstance `RecordId`, root/current `ExecutionContinuationId`, outcomes, errors, and durable event cursor. Fields not yet known are explicitly absent; never fabricated.
- `SubscribeSession { session_id, after_sequence }`: replay durable session events followed by live updates, with gap detection/requery. Connection loss does **not** cancel a dispatch.
- `ListDispatches { session_id, cursor }`: paginated canonical invocation links.
- `GetRunEvidence { dispatch_id, scope, cursor }`: read only **authoritative** GIWRI evidence and CAS-backed artifacts with ordinary access checks. A UI summary is a projection, never a new outcome record.
- Later `RequestCancel` and `ReviewApplyArtifact` require their own explicit authority and engine capabilities. Do not ship a decorative cancel control that only hides a running Waking.

A response includes stable `dispatch_id` (host's request identity), `session_id`, normalized request digest, snapshot digest/reference when committed, `graph_instance_record_id` and `root_continuation_id` when admitted, current status, and `last_event_sequence`. Engine record IDs are rendered in their existing canonical spelling.

**No naked `git diff`, arbitrary shell command, `giwri awaken` command line, or host pathname is accepted as a dispatch payload.** A shell/PTY tool is a distinct Workbench capability; it does not inherit the authority of Ritual dispatch.

## 4. Snapshot cut: from mutable session workspace to pinned project Capture

The workspace remains mutable and belongs to the session. The Ritual must not read it while it is changing.

1. **Authorize first:** verify session/host ownership, tool permission, chosen revision, entries/arguments, resource and effect policy, `[capture]` scope, and whether every reachable Summon fits M1 constraints. Read the project configuration **once** from a held trusted source; do not derive a new wider grant from user-supplied snapshot metadata.
2. **Establish a consistent cut:** the session supervisor prevents new sandbox writes and quiesces all existing writers. S0 evaluates `cgroup.freeze` + observed `frozen` state and proves all writers are in that cgroup. If quiescence or snapshot atomicity cannot be established, **refuse**, not “best effort”.
3. **Clone or copy under host control:** construct a private staging tree whose bytes and membership are frozen once the cut ends; no agent process can write into it. Reflink/overlay/ordinary-copy are interchangeable only when the proven observed tree is the same. Unfreeze the session promptly even if copying, hashing, or admission fails; use a cleanup guard.
4. **Apply project Capture law:** a new shared engine admission adapter reads the immutable staged tree through a held source root, under the **original project** parsed `[capture]` include/exclude/unmapped restrictions and reserved-path rejection. It performs the normal authoritative admission Capture, pins the exact tree and definition, and never treats the staged tree as an implicit `Publish`. No direct digest injection that skips Capture provenance.
5. **Compare the tree digest:** the admitted `project.capture` tree must match the expected frozen snapshot under the same capture scope. If it differs, the run is refused before Waking launch and the mismatch is recorded as an infrastructure/preflight problem, not a test failure.
6. **Retain independent work:** after the cut, edits in the ongoing session cannot modify the recorded input. A Ritual's output is an immutable descendant. Applying it back to the session requires a separate optimistic-concurrency review against the captured preimage; it never silently overwrites later edits.

**Implementation seam required:** the current `ProjectAnchor` couples the source of project bytes with the engine's authoritative store and with engine-side mutable crossings. Add an internally typed `PreparedProjectInvocation` (name provisional) that separates:
- held, validated **source** of the admission tree;
- the authoritative **project/registry** context for recording and reading GIWRI history;
- the exact, once-read parsed Capture policy and effective local policy;
- the immutable selected definition and elaborated graph;
- engine-side **boundary target policy** (M1: explicit Capture/Publish refused, not pointed at the original live root).

Re-use the existing admission Capture walker, RecordRegistry, Record/ContentStore, `GraphInstanceRecord`, root-continuation transaction, `traverse`, `Executor`, and recovery implementation. Never create a second CAS, run database, or ad hoc historical identity. The session worktree is **not** a nested GIWRI project inside a Waking; these operations execute at the authorized host outside that sandbox.

The prepared snapshot is merely a **staging cut** until GIWRI's normal Capture becomes authoritative. A Workbench checkpoint can also be preserved separately, but it is not a second GraphInstance admission Capture.

## 5. Durable dispatch state and exactly-once *admission attempt* semantics

Client delivery is at-least-once. The host guarantees **one durable dispatch intent per `(session_id, request_id)` and at most one admitted GraphInstance root for that intent**. It does not promise exactly-once physical side effects for arbitrary Wakings; GIWRI's existing ambiguous retry policy still applies.

Persist a small host-owned, machine-local dispatch ledger (separate from GIWRI's authoritative record store), transactionally with the associated session-event sequence:

| State | Host durable claim | May engine user payload exist? |
|---|---|---|
| `requested` | Canonical request digest, caller, policy decision pending | No |
| `snapshotting` | Stable request and snapshot intent; freeze/clone may be incomplete | No |
| `prepared` | Validated immutable source cut, exact selected definition/config, approval outcome | No |
| `admitting` | **Preallocated** GraphInstance `RecordId` and root `ExecutionContinuationId`, persisted **before** calling engine admission | Admission may be in progress; no Waking before root authority |
| `admitted` | Both engine root records verified in registry; bound source Capture ID/tree and run ID association | Yes, if execution proceeded |
| `running` | Authoritative run continues; events are projections | Yes |
| `settled` | Terminal/recoverable frontier read from authoritative GIWRI records | No active admitted work, unless terminal status specifically says ambiguous/recoverable |
| `refused` | Pre-admission permanent refusal with explanation; no root | No |
| `needs_reconciliation` | Crash/host ambiguity; no safe assumption that relaunch is permissible | Unknown; inspect records/process ownership |

A second request with the **same key and identical canonical request digest** returns the first dispatch state and existing run identity. Same key but **different request body** is a located `idempotency_conflict` refusal. A new key is a new intent even when selector and tree content are identical; content equality is not authority or historical identity.

**Required engine seam for recoverable dispatch:** allow the host application service to supply **preallocated** graph-root identities, without allowing the frontend to mint arbitrary authority. The current CLI creates them internally in `run_observed_with_local_config`; move identity allocation to the shared admission boundary. The engine must verify the pair belongs to the intended attempt and admit the same canonical bodies once. Do not generate new random IDs on replay and do not “retry” an existing `GraphInstanceRecord` by constructing different timestamps/body under its ID.

After crash at `admitting`, re-open the **canonical engine store**, look up the preallocated graph-root `RecordId` and continuation record, validate their association, and continue from the facts. The root and continuation admission are already one registry transaction in the current implementation; preserve that atomicity. **If absent**, a restart may enter a new admission attempt under the same reserved IDs only after proving no engine process is still acting for that dispatch, no authoritative root exists, and no Waking could have launched; otherwise remain in `needs_reconciliation`. An orphan pre-admission Capture observation is not a run and must not be mistaken for one; normal retention/reclamation policies apply.

The `admitted` → `running` distinction is a host projection, not a new GIWRI lifecycle fact. After host restart, reconstruct progress from root/current continuations, Activation/Waking/resolution records and any in-flight executor status; a missing terminal does not prove no process ran. Resume creates GIWRI continuation history under the **same pinned** graph instance according to existing recovery semantics. It may encounter `ambiguous_retry=unsafe`; never auto-relaunch an ambiguous effectful Waking because a desktop client reconnected.

## 6. Crash windows and replay rules

| Fault boundary | Recovery expectation |
|---|---|
| Before `requested` commit | Client may retry same key; no side effects |
| During freeze/copy | Remove partial staging; unfreeze or terminate session processes safely; request remains recoverable/refused; no GIWRI run |
| After `prepared`, before `admitting` | Reuse verified frozen source and selected revision; no new mutable-tree read; approve decision still valid or revalidate if policy requires |
| After `admitting` commit, before engine admission | Probe reserved IDs; after proving absence and no actor running, safely admit or refuse |
| After engine root admission, before host learns result | Probe reserved IDs and attach existing root/continuation; **never launch a second GraphInstance** |
| After first Waking launches, before a terminal fact | Existing GIWRI Waking ambiguity/recovery rules, not a fresh top-level dispatch |
| After terminal fact, before session event append | Rebuild a transcript projection from engine records and append link/result once; never rewrite engine evidence |
| Client disconnect, duplicated event, or delayed response | Replay events after cursor or return authoritative state; do not restart work |
| Host crash and restart | Recover session transcript/worktree; identify process state explicitly; recover/reconcile each dispatch by pinned IDs |

**Stream contract:** existing `--events` NDJSON is useful but not itself the durable run history. Never feed a transient UI socket directly into an engine event writer in a way that makes a disconnected client fail a running workflow. The execution host owns a bounded event spool; it may replay authoritative facts when reconnecting. Session events are locally append-only and monotone by per-session sequence, but UI progress is only as complete as the authoritative records actually support. A gap is disclosed and repaired via requery, not filled with invented events.

## 7. Source, tool, and output authority

- A request may select a tracked Ritual revision or explicit unbound revision whose exact bytes are preserved; it cannot mutate an executing graph. Selection of an ambiguous Bloodline fails closed.
- Operation source is the **session's frozen private project**, not the original live checkout. The initial snapshot obeys the project's Capture grant. There is no ambient host filesystem read or widened include scope.
- The engine runtime and Waking sandbox still resolve inputs, execution identity, environment, secrets and effects according to the pinned definition. The Workbench host may **deny** a request beyond its policy, never silently expand execution authority.
- Reject admission when session file symlinks, mounts, unresolved grants, configuration/definition mismatches or unrecognized files cannot be safely captured under existing path rules.
- Privileged tool approvals are recorded as session/host facts, with expiry and target request identity; no prompt text or model response can serve as authorization. Never put raw secret values in `DispatchRitual` or the transcript.
- The output of `GetRunEvidence` includes the exact source snapshot identity and Ritual revision, real recorded terminal status, and artifact references. Test-pass rate and benchmarks are **derived** from typed Ritual result artifacts and comparable execution cohorts, not inferred by scraping a chat.
- Results produced by the Ritual do **not** mutate the session worktree or project root. Application/Publish occurs through its own authorized, concurrency-checked boundary.

## 8. Milestone-1 conformance cases

| ID | Case | Assertion |
|---|---|---|
| D-01 | Shell edits project, invokes simple test Ritual | One authoritative admission Capture, GraphInstance `RecordId`, root continuation; exact captured bytes fed to test |
| D-02 | Edit again while D-01 test runs, re-invoke with new request key | Two separate captured trees, run roots and results; first run cannot read later bytes |
| D-03 | Same client request replayed 10 times, including concurrent clients | One session dispatch intent and **one** GIWRI graph root; identical response identity |
| D-04 | Same key, different entries/revision/args | `idempotency_conflict`, no second run |
| D-05 | Kill process just before and after root transaction, restart host | Reserved ID lookup and reconnection; no orphan duplicate graph admission |
| D-06 | Crash during Waking or with external-effect authority | Recovery follows `ambiguous_retry` and continuation rules; UI reconnect never auto-replays effects |
| D-07 | Capture policy excludes source, mismatched definition text, moving project anchor, symlink escape | Refuse without launching a Waking; no widened authority |
| D-08 | Denied tool, unauthorized agent, reused/expired approval token | No snapshot/dispatch side effect; machine-locatable refusal |
| D-09 | Attempt to dispatch Ritual with reachable Publish/Capture Summon | M1 explicit `unsupported_boundary_operation`, never touches original project |
| D-10 | Stop and reopen desktop while dispatch runs | Host continues; replay/lookup returns same run IDs and recorded result |
| D-11 | Kill host mid-run and restart | Worktree/transcript survive; recover or mark execution ambiguous truthfully, no invented success |
| D-12 | Agent attempts `giwri` or admin socket inside Waking | No engine store/authority present; no nested GIWRI instance or accidental command success |
| D-13 | CoW unavailable, copy fallback | Identical tree input identity and execution semantics |
| D-14 | Real test Ritual reports structured failures and timings | GUI displays only evidence actually recorded; two invocations remain independently inspectable |

Use the same real engine library paths and a small Rust fixture project for D-01/D-02/D-14. Do **not** replace GIWRI execution with mocks to satisfy acceptance. Inject process death at durable boundaries using test hooks analogous to the existing durability-observation seams.

## 9. Extraction into implementation slices

1. **Reusable application service:** lift CLI-owned orchestration into a library-facing operation with typed held project/source contexts and observation/event callbacks; CLI and Workbench become sibling clients. Preserve existing engine tests, preflight and Waking semantics. No CLI subprocess behind Tauri.
2. **Prepared admission and fixed IDs:** implement a host-owned frozen project source + Capture policy adapter, preallocated run identities, one root admission transaction, recoverable lookup, and M1 boundary restrictions.
3. **Local dispatch ledger and tool broker:** machine-persistent request/digest/events/approval with idempotent retry and principle of least authority; do not store these fields as GIWRI graph facts.
4. **Desktop integration and conformance:** add a typed HostBridge request/result/event surface, follow canonical evidence, and pass D-01–D-14 with a sandboxed shell and real GIWRI; validate the chosen S0 resource-provisioning backend independently.
5. **Later:** explicit boundary operation routing in Workbench, remote transport/authentication, harness-specific UI, previews, application of result artifacts, static Ritual imports, and cross-run derived analytics.

**Implementation may not begin the production dispatch path until** S0 proves a consistent snapshot method and the application-service ownership and fixed-identity admission seams are reviewed. Remote execution, automatic Ritual extraction, and nested dynamic Ritual invocation are not M1 dependencies.
