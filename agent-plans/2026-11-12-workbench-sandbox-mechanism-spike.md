# Workbench S0: persistent interactive sandbox mechanism spike

**Status:** proposed, execution not yet performed (2026-11-12).
**Branch:** `feat/interactive-workbench`.
**Consumes:** [interactive Workbench plan](2026-11-12-interactive-workbench-sessions.md), [Waking isolation](../docs/execution-sandbox-isolation.md), [Waking resource ceilings](../docs/waking-resource-ceiling-semantics.md), [execution-view semantics](../docs/storage-and-execution-view-semantics.md), [packaging and host integration](../docs/packaging-and-host-integration.md), and [dispatch contract](../docs/workbench-session-ritual-dispatch-contract.md).
**Deliverable:** a measured GO / CONDITIONAL GO / NO GO decision with runnable fixtures, host-environment evidence, and a smallest-safe-mechanism recommendation. **This is a spike, not authorization to implement a production session daemon.**

## Implementation checkpoint — first probe layer (2026-11-12)

Executable harness: [`tools/workbench-spike/s0.py`](../tools/workbench-spike/s0.py), [collector tests](../tools/workbench-spike/test_s0.py), [run instructions](../tools/workbench-spike/README.md).

- **Implemented as mechanism probes:** passive Linux host inventory; S0-01 util-linux user/mount namespace launch/refusal marker (not the packaged GIWRI helper); S0-02 controlling PTY resize/SIGINT and reaping (not sandboxed); S0-09 single-file CoW/reflink attempt with ordinary-copy fallback and immutable-source checks; S0-16 opt-in unprivileged cgroup-v2 PID-controller test with safe refusal when unavailable.
- **Collector self-tests:** seven hermetic unit tests passed on the available Linux container. Exercise output observed successful user/mount namespace creation, PTY interruption, and correct copy fallback with `FICLONE` unsupported (errno 95); the active cgroup test refused because that container was run as UID 0. These are **container mechanism observations, not target-host validation**.
- **Not implemented / unqualified:** actual GIWRI helper isolation conformance; whole-descendant CPU/memory/storage quotas; verified systemd delegation; Senashul native privileged adapter; concurrent snapshot quiescence and crash tests; real Ritual dispatch S0-15; host A/B/C coverage. **No GO decision.**
- **Next executable slice:** prove process-tree ownership and safe cleanup under a delegated cgroup and real namespace confinement, and compare real host A with clean systemd VM B. Do not turn a `not_available` or `refused` observation into a passed requirement.

## S0 hypothesis and boundaries

A Linux execution host running as a dedicated unprivileged OS identity, **with optional narrowly brokered host preparation where necessary**, can maintain a long-lived, interactive, private development environment with a PTY, arbitrary child processes, native coding-agent harnesses, and a private mutable workspace. It can enforce a declared session-level protection profile, take a consistent project snapshot for a normal GIWRI Ritual, and safely terminate or recover after disconnection and host failure. The UI and session processes are independent: closing Tauri does not kill work; losing the host *may* end processes but cannot erase durable session history or worktree.

Do not extend `Waking` to mean an interactive environment. Reuse isolation **mechanisms** from `giwri-sandbox` if proven suitable, not `Sandbox::launch`'s one-Waking lifecycle. In particular, the current two-stage helper uses `PR_SET_PDEATHSIG`, constructs a fixed-root/private PID namespace, and waits for one payload. It cannot simply be repurposed as a reconnectable session by treating one Waking as immortal. Session termination and enforcement evidence are distinct from `EffectiveResourceCeilings`.

This spike uses a **plain shell + interactive test runner** as the controllable specimen, then smoke-tests **one installed** Claude Code, Codex, or Pi harness if present. Absence of a commercial harness cannot invalidate OS-level results, and the spike must not claim that untested harnesses work. No model credentials or secrets are embedded in fixtures or artifacts.

## Profiles and enforce/refuse model to evaluate

Proposed `SessionEnforcementProfile` contains independent *requested*, *enforced/observed*, and *unavailable* fields. S0 must establish a minimal profile and identify each missing dimension; no invented `secure=true` field.

- **Always required for M1:** process and mount isolation from engine-private state and other sessions; one restricted payload identity; no writable aliases into CAS/record store; private writable worktree; whole descendant-process lifecycle management; terminal transport; explicit, testable network stance; host-enforced wall-clock/session shutdown; positive indication of isolation enforcement. Failure to establish any required dimension => refuse session creation.
- **Resource candidates requiring measurement:** total CPU bandwidth (cgroup v2 `cpu.max`), total memory (`memory.max` plus OOM evidence), task/process count (`pids.max`), session disk bytes/inodes (filesystem/project quota or a proven bounded writable layer), and optionally I/O. Do **not** reinterpret per-process `RLIMIT_CPU`, `RLIMIT_AS`, or `RLIMIT_FSIZE` as whole-session ceilings. Unsupported optional dimensions must be plainly reported; when a policy *requires* them, refuse.
- **Separate host admission:** the execution machine limits the number of active sessions and aggregate load. A session limit is not a Waking ceiling or a reservation for its independently dispatched Rituals.
- **Network profiles:** at minimum `none` and `development`. Define exactly which connectivity a profile actually grants; current Waking network authority is coarse/all-or-nothing, so do not label a host-reachable network namespace as fine-grained filtering. Investigate a host-brokered preview relay as a **separate ingress capability**, not as broad host-network access.
- **Persistence:** the private worktree and machine-local transcript survive desktop termination. Host death is allowed to kill running processes in M1; the recovered session must then explicitly report `processes_stopped`, not `running`. Do not promise arbitrary PTY reattachment after SIGKILL.

No kernel version, filesystem, AppArmor profile, or cgroup controller availability is assumed. Host capabilities must be detected and measured at admission.

## Linux privilege boundary: evaluate direct, delegated, and Senashul-backed modes

**Open decision, not a commitment to root:** GIWRI must not assume its unprivileged Workbench host can acquire kernel controllers, quotas, or systemd delegated units on every Linux installation. Equally, a missing controller does not justify running the agent or the Workbench host as root. S0 must compare three supported-host hypotheses on the **same realistic fixture and same requested enforcement profile**:

1. **Direct unprivileged:** GIWRI's root-owned, packaged sandbox helper with its existing AppArmor confinement where needed, an unprivileged Workbench host, kernel user namespaces, and cgroup/file quota facilities already delegated by administrator setup. No standing elevated GIWRI daemon.
2. **Preprovisioned systemd delegation:** a root-owned installer or systemd unit establishes a fixed, owner-controlled cgroup slice/delegation and storage substrate once; at runtime the unprivileged host manages only resources inside its delegate. Setup privilege does not become runtime privilege.
3. **Optional Senashul broker:** GIWRI calls a reviewed Senashul native OS adapter over its Unix-domain-socket API for **typed, session-scoped resource preparation and control** that genuinely needs system authority. Senashul's `docs/privileged-operation-boundary.md` rules apply: no root shell, executable template, generic privileged process launch, arbitrary PID/cgroup control, or general filesystem writer. Its current `docs/architecture.md` explicitly does **not** offer sandbox construction or workload supervision; new host-resource operations would need design and implementation there. Senashul's README calls its current v0 experimental and not a hardened production security boundary. It is a candidate, **not** an available dependency.

A small GIWRI-owned minimal privileged helper is a **fallback design hypothesis** only if neither systemd delegation nor Senashul can provide the required safety/lifecycle without becoming an OS-wide generic manager. Compare its privileged code size, attack surface, packaging and auditing against Senashul; do not build both. The selected implementation must leave the client/agent host API unchanged, keep GIWRI usable without Senashul where preprovisioned permissions suffice, and preserve the ability to execute on other machines later.

**Candidate Senashul operation family** (names are examples for review, **not implemented Senashul APIs**):
- `sandbox.resource.provision {session_id, approved_profile_id, requested_limits}`: allocate an exclusively owned resource handle and enforce exact maxima using a root-controlled template/namespace; bind to kernel-authenticated GIWRI service identity and configured roots; never accept an arbitrary target UID, cgroup path, unit name, mount destination, script or executable.
- `sandbox.resource.freeze | thaw | terminate | release {handle, expected_generation}`: operate **only** on resources this adapter provisioned for that caller, with explicit retry/idempotency and terminal-state semantics. Never accept a raw PID or a caller-derived path.
- `sandbox.resource.inspect {handle}`: return observed cgroup/controller/quota enforcement and process counts, distinct from assertions. Root-owned receipts/audit and generation checks allow reconciling an interrupted request. The Workbench supervisor remains responsible for actual PTYs, the agent, namespace-contained workloads and snapshots.

Do not route the ordinary session `exec`, child-process launch, mount-tree materialization, network preview, GIWRI History/CAS, or Ritual dispatch through Senashul. If the chosen kernel mechanism **requires privileged namespace construction**, explicitly evaluate whether its narrowly reviewed fixed helper fits Senashul's operation model; otherwise isolate that mechanism behind a GIWRI-specific installed helper. Do not smuggle a container engine or privileged `systemd-run` arbitrary-unit launcher through a purportedly typed Senashul operation.

**Privileges and caller identity:** Senashul authenticates peer UID through the kernel, but an agent that somehow reaches the socket with the same effective UID may appear indistinguishable. Prove that payloads lack access to the broker socket and GIWRI host credentials, and evaluate distinct host/payload identities or explicit verified workload binding. Any broker adapter must verify resource ownership in its own durable registry, prevent caller-chosen unit/path/PID rebinding, and compare expected generation before mutation. An opaque `session_id` is a correlator, not an authentication credential.

**Outcome contract:** an approved broker operation may be interrupted after an actual OS effect. Before retry, query broker-owned receipts plus kernel/systemd state. Treat unknown effects as `needs_reconciliation`, not as `safe_to_retry`; do not create second resources or thaw/kill the wrong target. A policy rejection or unavailable Senashul is a truthful host capability/refusal, not an invitation to relax the requested profile.

## Candidate mechanisms (experiment, not decision)

1. **User/mount/PID/IPC/UTS/network namespaces, pivot-root, Landlock, fixed payload identity** using the existing helper's proven setup primitives; add a session-specific supervisor that owns PTYs and persistent process lifetimes. Compare `PR_SET_PDEATHSIG` behavior and a surviving local host process. Respect the existing requirement that engine authority stays outside payload namespaces.
2. **cgroup v2 subtree per session** for process-wide CPU/memory/PID accounting, freeze and kill. Probe controller delegation through systemd-managed unprivileged user services/scopes (including `Delegate=`), controller enablement, `cgroup.events` and resource event counters. Do not presume an unprivileged account can set any `*.max`. Verify `cgroup.freeze` reaches `frozen 1` before reading the workspace; verify `cgroup.kill` ends descendants. A host-controlled hierarchy, not a process-visible writable cgroup filesystem, must own controls.
3. **Private writable project:** baseline CoW `FICLONE`/reflink where supported, fallback ordinary copy; evaluate overlayfs upper/lower and a filesystem snapshot as alternatives. These differ in mount privileges, crash repair, copy-up behavior, and disk accounting. A logical tree digest is independent of the chosen mechanism. Do not use mutable hardlinks into authoritative CAS.
4. **Persistent-disk enforcement:** test quota-enabled project directory (e.g. filesystem project quotas or a bounded dedicated filesystem) versus overlay upper limits. A per-file limit is not sufficient. A tmpfs may be a bounded scratch surface but cannot substitute for persistent project storage. Record the physical backend and enforcement truthfully.
5. **PTY and service I/O:** supervisor-owned PTY master, child shell with controlling TTY, resize/signals/exit propagation, bounded ring buffers and durable transcript events; run a server bound inside the session and route one preview through a host-owned authenticated relay. No host administrative file or socket is mounted as a shortcut to let an agent call Ritual tools.

For mechanism background only: Linux kernel cgroup-v2 guide https://docs.kernel.org/admin-guide/cgroup-v2.html ; Linux OverlayFS guide https://docs.kernel.org/filesystems/overlayfs.html ; systemd cgroup-delegation guidance https://systemd.io/CONTROL_GROUP_INTERFACE/ . These are not evidence that any particular target host supports the mechanisms.

## Required test hosts and reproducibility

**Host A:** actual target Linux development machine as configured, including AppArmor/userns policy, preexisting delegation, and whether Senashul is installed. **Host B:** clean VM of a stated supported Linux release with a documented least-privilege service/account, testing both preprovisioned delegation and an isolated prototype of typed brokered operations (only after security review). **Host C (negative):** VM/container with user namespace, broker connection, policy approval, and/or cgroup controller access denied. Where possible, compare direct, preprovisioned and broker-assisted variants on the **same host/configuration**. No test may casually loosen the developer workstation's system-wide security controls. Do not mutate the developer's host security policy to force a pass; record policy and use the test VM for privileged experiments.

Every trial emits: kernel/release, distro, userns restrictions, LSM/landlock status, mount/filesystem, cgroup mount and available/delegated controllers, active identity, isolation backend, requested limits, observed enforcement, exit/refusal code, stdout/stderr fragment (redacted), and test assertion. Keep trial scripts/rust test fixtures in a dedicated spike directory, not production paths. Record privileged-only runs as mechanism evidence, **not unprivileged product success**.

## S0 test matrix

| ID | Specimen / fault | Required observation |
|---|---|---|
| S0-01 | Host without userns/AppArmor exemption | Strict profile refuses **before** payload; no unsandboxed fallback, no orphan process |
| S0-02 | Launch shell, PTY resize, Ctrl-C, exit, non-UTF8 output, large output | Correct TTY behavior, bounded transcript capture, no hangs; inspectable process state |
| S0-03 | Agent/shell forks grandchildren, double-forks, launches background test server, then exits | Session supervisor still owns and accounts for all descendants; stop/kill terminates them |
| S0-04 | Attempt to read/write live checkout, `.giwri`, CAS, other session, host credentials, host socket | Explicit confinement failure; no authority path through a filesystem alias |
| S0-05 | CPU burners, many allocator children, fork storm | Measured **whole tree** CPU, memory and PID limits when required; OOM/limit attribution not inferred from stderr |
| S0-06 | Create many small files and one large file in persistent worktree | Project-size and inode ceiling, if offered, stops aggregate footprint; report `ENOSPC` or exact backend refusal |
| S0-07 | Allowed/denied network, outbound DNS/TLS, loopback test server and preview relay | Actual permissions match declared profile; preview usable without exposing arbitrary host ports |
| S0-08 | Edit working tree; request snapshot while a child writes/renames files | Snapshot is a **consistent cut**, or snapshot refuses; no mixed version, no writable alias to immutable output |
| S0-09 | Snapshot twice, change one file, compare CoW/reflink/copy; delete materialization cache | Correct identical digests across implementations, unchanged prior snapshot, ability to rematerialize from preserved state |
| S0-10 | Close UI, reconnect to live host/session, then kill host and restart | Detach keeps live process; host crash either preserves attachable processes **with proof** or records `processes_stopped`; durable workspace/transcript recover |
| S0-11 | Crash during overlay copy-up, journal append, freeze, session teardown | No false successful checkpoint, no permanently frozen cgroup, recoverable state or explicit refusal; no uncontrolled orphan |
| S0-12 | Two sessions simultaneously; concurrent snapshot and slow test runs | Isolation between sessions, separate quotas and immutable snapshots; independent run resources accounted in **their own** envelopes |
| S0-13 | Wrong UID, expired permission, malicious tool request, symlink escape, bind-mount trick | Host broker rejects; sandbox payload cannot impersonate host authority; paths/FDs remain anchored |
| S0-14 | Restart with stale cgroup/mount/PTY/socket; repeat cleanup | Deterministic adoption/termination policy; no leaked mount, cgroup, listener, or credentials |
| S0-15 | Invoke real GIWRI test Ritual on frozen session snapshot (integration specimen) | Stable snapshot, authoritative run IDs, unchanged session tree, result visible after reconnection; detailed contract belongs to dispatch document |
| S0-16 | Direct unprivileged vs predelegated systemd vs broker-assisted host with identical resource profile | Explicit mechanism/privilege inventory, same isolation and resource assertions, or located refusal; no preferred outcome assumed |
| S0-17 | Agent tries broker socket/privileged endpoint; forged session ID, cross-session handle, raw PID, path, unit or UID | Request rejected or operation shape unrepresentable; peer identity and adapter ownership independently checked |
| S0-18 | Deny/propose/allow policy, broker unavailable, config generation changes, concurrent identical provision requests | No unauthorized resource, no privilege fallback; one resource per authorized request; clear approval/denial receipts |
| S0-19 | Kill broker after OS effect but before response, then restart; release/terminate racing a new session | Inspect and reconcile real kernel resources; no duplicate allocation, stale-handle kill, orphaned controller or false success |
| S0-20 | Remove Senashul from host using predelegated mode; install Senashul with no new approved operations | GIWRI remains functional under predelegation; cannot assume broker capabilities merely from its presence |

For S0-08, `cgroup.freeze` plus observed `frozen=1` is only a candidate: verify **all** writers are members of the controlled subtree, including background services, and that the session cannot create a writable alias outside it. A torn copy after concurrent edits is an immediate failure. If quiescence is not provable, M1 dispatch refuses rather than invoking a Ritual against a fiction. Resume/unfreeze must happen in a cleanup guard even when snapshotting fails.

## Measurement procedure and acceptance gate

1. Build minimal fixtures independently of the production Tauri app. Document all commands and actual host configurations. Run all positive cases on A and B; run relevant negative cases on C.
2. For each resource dimension, run a control (no limit), an enforced limit, and a forced mechanism-unavailable case. Report actual cgroup files/counters, process census, bytes/inodes, error codes, and repeatability (minimum 3 repetitions per case; report all results, not just best run).
3. Run fault injection at **before admission**, **during launch**, **after process spawn**, **while frozen**, **while writing a snapshot**, **while detached**, and **during cleanup**. Audit for surviving workers and owned artifacts.
4. Compare baseline ordinary-copy and fast-path CoW correctness using the same source tree and post-edit digests; report physical space and elapsed time as observations, not requirements for a correctness pass.
5. Record a matrix per host: `enforced`, `refused`, `not available`, or `not tested` per dimension. `not available` never becomes `passed`.

**GO:** all mandatory isolation, ownership, terminal, persistence and consistent-snapshot cases pass with a **documented unprivileged session host**, using either preprovisioned OS delegation or a reviewed typed privileged-resource broker on the explicitly supported target host configuration. Resource limits advertised as required must be enforced for a process tree; adversarial escape attempts fail; cleanup has no unaccounted descendants; the S0-15 GIWRI invocation preserves its authority boundaries. Record separately whether host preparation needed privileged assistance. A plain-shell-only S0 GO does *not* establish harness compatibility or remote transport.

**CONDITIONAL GO:** the strict profile passes only with a documented OS administrator install, predelegation or broker service; or only in a clean VM, while a narrower transparently labeled profile is safe and useful elsewhere. Specify installation/packaging requirements and exactly which limits are unavailable. No silent degradation. Product M1 must require an environment meeting its declared minimum profile.

**NO GO:** isolation/cleanup cannot be established, snapshot consistency is unprovable, a quota claims control but fails a descendant test, or completing the path would require granting untrusted payload direct engine/history authority.

## Expected spike artifacts and exit decision

- Reproducible fixtures and test invocation scripts with no persistent system-policy changes.
- Host capability / enforcement matrix and crash/fault evidence.
- Comparison of unprivileged, systemd-predelegated, optional Senashul native-adapter, and minimal privileged-helper hypotheses with measured failure modes, privilege inventories, and service-dependency costs.
- Chosen `SessionSandbox` / `SessionSupervisor` interface, or documented blocker; no divergence in existing Waking semantics.
- A short decision record covering supported Linux target, mandatory versus optional limits, materialization backend/correctness fallback, snapshot-quiescence method, process ownership and cleanup, and feasibility of remote-capable host separation.

Do not start the production daemon, redesign Waking persistence, implement static Ritual imports, or claim Linux/macOS portability based on a privileged or container-only spike.
