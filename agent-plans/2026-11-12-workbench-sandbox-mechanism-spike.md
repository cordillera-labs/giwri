# Workbench S0: persistent interactive sandbox mechanism spike

**Status:** proposed, execution not yet performed (2026-11-12).
**Branch:** `feat/interactive-workbench`.
**Consumes:** [interactive Workbench plan](2026-11-12-interactive-workbench-sessions.md), [Waking isolation](../docs/execution-sandbox-isolation.md), [Waking resource ceilings](../docs/waking-resource-ceiling-semantics.md), [execution-view semantics](../docs/storage-and-execution-view-semantics.md), [packaging and host integration](../docs/packaging-and-host-integration.md), and [dispatch contract](../docs/workbench-session-ritual-dispatch-contract.md).
**Deliverable:** a measured GO / CONDITIONAL GO / NO GO decision with runnable fixtures, host-environment evidence, and a smallest-safe-mechanism recommendation. **This is a spike, not authorization to implement a production session daemon.**

## S0 hypothesis and boundaries

A Linux execution host running as a dedicated unprivileged OS identity can maintain a long-lived, interactive, private development environment with a PTY, arbitrary child processes, native coding-agent harnesses, and a private mutable workspace. It can enforce a declared session-level protection profile, take a consistent project snapshot for a normal GIWRI Ritual, and safely terminate or recover after disconnection and host failure. The UI and session processes are independent: closing Tauri does not kill work; losing the host *may* end processes but cannot erase durable session history or worktree.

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

## Candidate mechanisms (experiment, not decision)

1. **User/mount/PID/IPC/UTS/network namespaces, pivot-root, Landlock, fixed payload identity** using the existing helper's proven setup primitives; add a session-specific supervisor that owns PTYs and persistent process lifetimes. Compare `PR_SET_PDEATHSIG` behavior and a surviving local host process. Respect the existing requirement that engine authority stays outside payload namespaces.
2. **cgroup v2 subtree per session** for process-wide CPU/memory/PID accounting, freeze and kill. Probe controller delegation through systemd-managed unprivileged user services/scopes (including `Delegate=`), controller enablement, `cgroup.events` and resource event counters. Do not presume an unprivileged account can set any `*.max`. Verify `cgroup.freeze` reaches `frozen 1` before reading the workspace; verify `cgroup.kill` ends descendants. A host-controlled hierarchy, not a process-visible writable cgroup filesystem, must own controls.
3. **Private writable project:** baseline CoW `FICLONE`/reflink where supported, fallback ordinary copy; evaluate overlayfs upper/lower and a filesystem snapshot as alternatives. These differ in mount privileges, crash repair, copy-up behavior, and disk accounting. A logical tree digest is independent of the chosen mechanism. Do not use mutable hardlinks into authoritative CAS.
4. **Persistent-disk enforcement:** test quota-enabled project directory (e.g. filesystem project quotas or a bounded dedicated filesystem) versus overlay upper limits. A per-file limit is not sufficient. A tmpfs may be a bounded scratch surface but cannot substitute for persistent project storage. Record the physical backend and enforcement truthfully.
5. **PTY and service I/O:** supervisor-owned PTY master, child shell with controlling TTY, resize/signals/exit propagation, bounded ring buffers and durable transcript events; run a server bound inside the session and route one preview through a host-owned authenticated relay. No host administrative file or socket is mounted as a shortcut to let an agent call Ritual tools.

For mechanism background only: Linux kernel cgroup-v2 guide https://docs.kernel.org/admin-guide/cgroup-v2.html ; Linux OverlayFS guide https://docs.kernel.org/filesystems/overlayfs.html ; systemd cgroup-delegation guidance https://systemd.io/CONTROL_GROUP_INTERFACE/ . These are not evidence that any particular target host supports the mechanisms.

## Required test hosts and reproducibility

**Host A:** actual target unprivileged Linux development machine as configured, including AppArmor/userns policy and cgroup delegation. **Host B:** clean VM of a stated supported Linux release with an intentionally documented service/account and controlled permissions. **Host C (negative):** VM/container with user namespace and/or cgroup controller access denied. Do not mutate the developer's host security policy to force a pass; record policy and use the test VM for privileged experiments.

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

For S0-08, `cgroup.freeze` plus observed `frozen=1` is only a candidate: verify **all** writers are members of the controlled subtree, including background services, and that the session cannot create a writable alias outside it. A torn copy after concurrent edits is an immediate failure. If quiescence is not provable, M1 dispatch refuses rather than invoking a Ritual against a fiction. Resume/unfreeze must happen in a cleanup guard even when snapshotting fails.

## Measurement procedure and acceptance gate

1. Build minimal fixtures independently of the production Tauri app. Document all commands and actual host configurations. Run all positive cases on A and B; run relevant negative cases on C.
2. For each resource dimension, run a control (no limit), an enforced limit, and a forced mechanism-unavailable case. Report actual cgroup files/counters, process census, bytes/inodes, error codes, and repeatability (minimum 3 repetitions per case; report all results, not just best run).
3. Run fault injection at **before admission**, **during launch**, **after process spawn**, **while frozen**, **while writing a snapshot**, **while detached**, and **during cleanup**. Audit for surviving workers and owned artifacts.
4. Compare baseline ordinary-copy and fast-path CoW correctness using the same source tree and post-edit digests; report physical space and elapsed time as observations, not requirements for a correctness pass.
5. Record a matrix per host: `enforced`, `refused`, `not available`, or `not tested` per dimension. `not available` never becomes `passed`.

**GO:** all mandatory isolation, ownership, terminal, persistence and consistent-snapshot cases pass unprivileged on the explicitly supported target host configuration; resource limits advertised as required are actually enforced for a process tree; adversarial escape attempts fail; cleanup has no unaccounted descendants; the S0-15 GIWRI invocation preserves its authority boundaries. A plain-shell-only S0 GO does *not* establish harness compatibility or remote transport.

**CONDITIONAL GO:** the strict profile passes on a documented clean VM but not on typical hosts; a narrower, transparently labeled profile is safe and useful. Specify installation/packaging requirements and exactly which limits are unavailable. No silent degradation. Product M1 must require an environment meeting its declared minimum profile.

**NO GO:** isolation/cleanup cannot be established, snapshot consistency is unprovable, a quota claims control but fails a descendant test, or completing the path would require granting untrusted payload direct engine/history authority.

## Expected spike artifacts and exit decision

- Reproducible fixtures and test invocation scripts with no persistent system-policy changes.
- Host capability / enforcement matrix and crash/fault evidence.
- Comparison of session isolation designs with measured failure modes.
- Chosen `SessionSandbox` / `SessionSupervisor` interface, or documented blocker; no divergence in existing Waking semantics.
- A short decision record covering supported Linux target, mandatory versus optional limits, materialization backend/correctness fallback, snapshot-quiescence method, process ownership and cleanup, and feasibility of remote-capable host separation.

Do not start the production daemon, redesign Waking persistence, implement static Ritual imports, or claim Linux/macOS portability based on a privileged or container-only spike.
