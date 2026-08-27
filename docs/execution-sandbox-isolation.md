# Execution sandbox isolation

**Status:** implemented on Linux in `crates/giwri-sandbox` (M2 slice S12); mechanism validated by the S11 spike  
**Scope:** kernel-level process isolation for Waking execution; mechanism selection, isolation contract, composition strategy, and explicit boundaries  
**Non-goals:** choosing exact seccomp allowlists, designing GPU/accelerator partitioning, macOS-native isolation, remote execution sandboxing, or duplicating the execution-view materialization model frozen in [`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md)

---

## Why sandbox isolation is essential

GIWRI executes user-authored Ritual definitions as shell actions and (eventually) script nodes. The engine must enforce the execution-view contract — private filesystem visibility, no mutable aliasing into CAS, controlled effect authority — at the operating-system level rather than trusting user processes to respect it by convention.

The architecture law is:

> **Every physical Waking runs inside kernel-enforced isolation. The sandbox boundary is the mechanism by which GIWRI's execution-view, effect-authority, and storage-integrity contracts become operating-system truth rather than documentation.**

Without kernel enforcement, a user process can read engine-private storage, mutate authoritative CAS objects, access the network despite having no effect authority, interfere with sibling Wakings, or observe host state that contaminates execution comparability.

---

## Isolation contract per Waking

Each physical Waking sandbox must enforce:

| Concern | Contract |
| --- | --- |
| **Filesystem visibility** | The process sees only its materialized execution view: `read` inputs (read-only), `edit` working copies (read-write), `create`/`scratch` namespaces (read-write), declared `effect` paths. No access to engine-private storage, CAS internals, authority store, sibling Waking state, or arbitrary host filesystem. |
| **Network** | Denied by default. Enabled only when the Waking's Summon declares explicit external-effect authority, and then only to the extent declared. **V1 implements the deny half and a coarse all-or-nothing grant**: denial is an empty network namespace, and a grant keeps the engine's own. The graduated "only to the extent declared" authority is deferred — see `DEFERRED.md`. |
| **Process isolation** | The Waking process cannot see or signal host processes, sibling Wakings, or engine internals. Isolated PID and IPC namespaces. |
| **Die-with-parent** | If the engine process exits, crashes, or abandons the Waking, the sandbox process is killed. No orphaned user processes survive engine termination. |
| **Resource limits** | CPU time, memory, and disk consumption are bounded per Waking according to declared or default ceilings. Runaway processes cannot starve the engine or siblings. |
| **Identity** | The process runs as an unprivileged user inside the sandbox. No capabilities beyond the minimum required for declared work. |

These contracts are not new requirements — they are the kernel-enforced realization of the execution-view semantics already frozen in [`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md) §4–5 and the Waking lifecycle in [`control-execution-semantics.md`](control-execution-semantics.md) §"Minimal Waking lifecycle."

---

## Mechanism: compose from battle-tested Rust primitives

GIWRI will own a lightweight isolation layer composed from individually mature, well-audited components rather than depending on a single all-in-one sandbox crate or shelling out to an external tool.

### Components

| Component | Role | Maturity |
| --- | --- | --- |
| **`nix` crate** | Safe Rust wrappers for `unshare(2)` with `CLONE_NEWUSER \| CLONE_NEWNS \| CLONE_NEWPID \| CLONE_NEWNET \| CLONE_NEWIPC \| CLONE_NEWUTS`, `pivot_root(2)`, `mount(2)`, `umount2(2)`, `prctl(PR_SET_PDEATHSIG)`, `setrlimit(2)`, `waitpid(2)`. Provides the namespace and mount isolation that defines the sandbox boundary. | >26M downloads, maintained by the `nix-rust` team. Battle-tested foundation. |
| **`landlock` crate** | Official upstream Rust binding for the Landlock LSM (Linux 5.13+). Unprivileged, no-root filesystem access control: restrict which paths the process can read, write, or execute after namespace setup. **Load-bearing, not defense in depth** — see below. | Official project from the Landlock kernel maintainers. |
| **Seccomp BPF** | Syscall allowlisting. Either via the `extrasafe` crate (deny-by-default rule sets with Landlock integration) or direct BPF filter construction. Restricts the kernel attack surface available to user code. | `extrasafe`: 264 stars, actively maintained. Seccomp itself is the mechanism behind Chrome, Flatpak, Docker, and every major Linux sandbox. |
| **`setrlimit` / cgroup v2** | Per-Waking resource ceilings (CPU time, memory, disk). `setrlimit` for basic per-process limits; cgroup v2 (via systemd scopes or direct cgroupfs) for tighter accounting when available. | Kernel primitives, universally available. |

### Why this composition over alternatives

| Alternative | Why not |
| --- | --- |
| **bubblewrap (bwrap)** | C binary, requires shelling out. GIWRI needs programmatic control over mount topology (materialized execution views are engine-constructed, not static bind-mount lists), and subprocess orchestration adds unnecessary failure modes. bwrap is a good reference implementation. |
| **kern** | Rust container runtime, but brings OCI machinery, compose files, and SDK patterns that are more than GIWRI needs. GIWRI is not running container images — it is isolating individual process invocations against engine-constructed filesystem views. |
| **hakoniwa** | Closest all-in-one Rust sandbox library. LGPL-3.0 for the library, small community (78 stars). The license constraint and community size are risks for a foundational dependency. |
| **WASM/V8** | Different isolation model (language-level, not OS-level). GIWRI executes arbitrary shell commands and binaries, not language-sandboxed functions. |

The integration layer is roughly 400 lines of safe Rust. Each piece is individually testable and replaceable, and the whole of it sits behind one `Sandbox` trait so the mechanism can be replaced without the Waking lifecycle learning anything about namespaces.

### Composition shape: two-stage re-exec

GIWRI does **not** compose the sandbox with `clone(2)` plus `pre_exec`. Both of that approach's load-bearing primitives are `unsafe` in Rust — `nix::unistd::fork` is a `pub unsafe fn`, and `CommandExt::pre_exec` is an `unsafe fn`, correctly so, since it runs arbitrary code in the post-fork window where only async-signal-safe operations are legal while this setup allocates throughout. Neither is necessary.

Instead the engine spawns a dedicated `giwri-sandbox-helper` binary through an ordinary `std::process::Command`, and the helper builds the sandbox entirely in safe code. The key fact is that `unshare(CLONE_NEWPID)` affects the caller's *subsequently created children* rather than the caller, so an ordinary `Command::spawn` after the unshare yields PID 1 of the new PID namespace with no `fork` and no `pre_exec` anywhere. **No per-crate `unsafe` exception is needed; `unsafe_code = "forbid"` stays workspace-wide.**

The composition needs two helper stages, not one:

```text
engine constructs ExecutionView, then a SandboxSpec
        |  Command::spawn, one versioned text request as argv[1]
        v
stage 1  (giwri-sandbox-helper)
        |    PR_SET_PDEATHSIG(SIGKILL)              -> dies with the engine
        |    unshare(NEWUSER|NEWNS|NEWPID|NEWIPC|NEWUTS[|NEWNET])
        |    setgroups=deny, uid_map, gid_map       -> ordinary std::fs writes
        |  Command::spawn(current_exe, stage 2)
        v
stage 2  (the same binary, PID 1 of the new PID namespace)
        |    PR_SET_PDEATHSIG(SIGKILL)     -> its death collapses the namespace
        |    open the routed output files  -> before the pivot, while paths resolve
        |    make the inherited mount tree private
        |    tmpfs over the engine-owned sandbox root
        |    bind each declared scope; remount the read-only ones MS_RDONLY
        |    tmpfs /tmp; minimal /dev (null, zero, full, random, urandom)
        |    mount /proc                   <- BEFORE pivot_root
        |    pivot_root; umount2(MNT_DETACH) the old root
        |    apply the Landlock ruleset; setrlimit; set the host name
        |  Command::spawn(the user command)         -> the payload, PID 2
        v
payload
```

Stage 2 doubles as the namespace's init: it reaps orphans reparented onto it, and it is the process from which the wall-clock ceiling's `kill(-1, SIGKILL)` is issued — a kill that reaches every process in the namespace, including anything the payload double-forked away, and cannot reach anything outside it.

Three constraints in that ordering are not stylistic, and each was established by measurement:

- **Two stages, not one.** After `unshare(CLONE_NEWPID)` the caller is not itself in the new PID namespace, so a single-stage helper can neither mount a procfs reflecting it nor act as the init whose death collapses it.
- **`/proc` before `pivot_root`.** The kernel's `mount_too_revealing()` check refuses a fresh procfs when the mount namespace is owned by a non-initial user namespace and no fully visible procfs is already present. Detaching the old root removes the last one, so mounting afterwards fails with `EPERM`. The same constraint applies to `sysfs`.
- **Read-only binds need an explicit remount.** A bind mount does not inherit read-only from the flags of the original `mount` call: `MS_BIND` first, then a second `MS_BIND | MS_REMOUNT | MS_RDONLY` on the same target. Omitting the second call yields a silently writable "read-only" input, which no test catches unless it specifically tries to write to a read-only scope.

**Landlock is required, not optional.** Mount topology alone leaves the sandbox's own tmpfs root writable: a payload can create files anywhere in the pivoted root that no read-only bind happens to cover. The ruleset — read-only on `/`, read-write only on the declared writable scopes plus `/tmp` and `/dev` — closes that, at no measurable cost. A kernel that will not enforce it is a degraded configuration to be classified, not silently accepted; `landlock`'s best-effort compatibility level degrades gracefully by design, so the returned `RulesetStatus` is checked and `NotEnforced` is treated as unavailability.

`chroot` is not an alternative to `pivot_root`: it leaves the old root reachable through any retained descriptor, whereas `pivot_root` followed by a detaching unmount removes it from the mount namespace entirely.

The engine monitors the sandbox via the ordinary Waking lifecycle: wait for the helper's report, harvest outputs from writable mounts, record `WakingResult`. If the engine exits first, `PDEATHSIG` collapses the whole namespace.

### Availability is established by launching, and unavailability is refusal

Sandbox availability is a property of the host and its configuration, both stable for an engine session, so it is established **once at engine startup and never mid-Waking**. Discovering unavailability part-way through a Waking would mean either a half-created Waking, which the lifecycle forbids, or a silent downgrade, which the law below forbids.

The probe is a real launch of the real helper, never a feature sniff. A sysctl or an LSM listing is a proxy, and on an Ubuntu-family host the observable failure is three steps downstream of the sysctl that causes it: `unshare(CLONE_NEWUSER)` succeeds, AppArmor transitions the caller into the stock `unprivileged_userns` profile which denies every capability, and the identity-map write then fails with `EPERM`. The probe therefore uses a specification with no payload: every setup step runs and only the payload spawn is skipped, because a sandbox with nothing granted contains no executable to run.

Because every setup step is individually named, classification is a match on the reported locus:

| Reported step | Classification |
| --- | --- |
| `unshare`, `setgroups-deny`, `uid-map`, `gid-map` | `userns_denied` |
| any mount, bind, remount, `pivot-root`, `detach-old-root` | `mount_denied` |
| `landlock` | `landlock_unavailable` |
| `protocol-decode` | `helper_protocol_mismatch` |
| the helper binary is missing or not executable | `helper_missing` |

> **Sandbox unavailability is refusal, not degradation.** An engine that cannot establish kernel-enforced isolation must refuse to run Wakings by default, and must never silently fall back to unsandboxed execution.

Unsandboxed execution stays reachable only through a separate, explicitly constructed implementation — never a default, never inferred from a failed probe. Every Waking records the sandbox kind it ran under, because comparing a sandboxed run against an unsandboxed one is comparing different execution envelopes and the recorded evidence has to say so.

### Host configuration on AppArmor-family Linux

Ubuntu 24.04 and later ship `kernel.apparmor_restrict_unprivileged_userns=1`. Two remedies:

- **Development and CI only:** `kernel.apparmor_restrict_unprivileged_userns=0`. Simple, and appropriate for a runner image. It is a host-wide relaxation affecting every process on the machine, so it is the wrong default for a workstation or shared build host.
- **Distribution:** ship an AppArmor profile attached to the installed helper path, granting `userns`, `capability`, `mount`, `umount`, and `pivot_root`. Two consequences follow from how AppArmor works. The helper must be installed at a **fixed, non-user-writable path**, since profiles attach by executable path — a helper resolved out of a build directory cannot be confined this way. And the profile must grant `ix` on the helper's own path: stage 1 re-executes the same binary, so a `bwrap`-style rule stacking children into a capability-stripped subprofile would break stage 2 at its first `mount`. See `DEFERRED.md`.

---

## Platform scope

Kernel namespace isolation is Linux-only. This is an intentional boundary.

| Platform | Strategy |
| --- | --- |
| **Linux (native)** | Full sandbox isolation as described above. Required for production and CI. |
| **WSL2** | Full isolation — WSL2 runs a real Linux kernel with namespace support. |
| **macOS** | Managed Linux VM with native sandboxing inside it (see below). |
| **Containers (Docker/Podman)** | GIWRI running inside a container can still create nested user namespaces if the outer container permits it (`--privileged` or `--security-opt seccomp=unconfined` or configured user-namespace support). Document the required outer-container configuration. |

### macOS: managed Linux VM with native sandboxing

macOS has no kernel namespace equivalent. Rather than writing a platform-specific partial sandbox using Apple's Seatbelt/App Sandbox (which provides filesystem/network restriction but no mount, PID, or IPC namespace isolation), GIWRI runs a single long-lived Linux VM via Apple's Virtualization.framework and performs the same namespace-based sandboxing inside it.

**Architecture:**

```text
macOS host
    |
    +-- GIWRI engine process
    |       |
    |       +-- Virtualization.framework Linux VM (boots once per session)
    |               |
    |               +-- virtio-fs shared mount (host materialization → VM)
    |               |
    |               +-- per-Waking namespace sandbox (identical to native Linux)
    |                       the same two-stage giwri-sandbox-helper re-exec
    |                       bind-mount inputs (read-only) from shared mount
    |                       bind-mount outputs (read-write)
    |                       landlock + PR_SET_PDEATHSIG
```

**Cost profile:**

- VM boot is amortized: once per engine session, seconds, then reused across all Wakings.
- Per-Waking sandbox creation inside the VM is the same millisecond-overhead namespace operation as native Linux.
- Filesystem handoff uses virtio-fs: the engine materializes execution views on the host and exposes them to the VM via a shared mount. Waking workloads are not meaningfully I/O-bound, so virtio-fs overhead is negligible.

**The key benefit is one sandbox implementation.** The engine's isolation layer targets Linux namespaces unconditionally. On Linux it runs natively; on macOS it runs inside a managed VM. No platform-conditional sandbox code, no weaker-on-macOS caveats in execution records, no Seatbelt profile maintenance.

> **Sandbox-less execution is a development convenience, not a supported deployment mode.** The engine must clearly distinguish sandboxed from unsandboxed Wakings in execution records so analysis can account for the difference.

---

## Relationship to existing architecture

This document specifies the **mechanism** for contracts established elsewhere:

- **Execution views** ([`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md) §4–5): materialization produces ordinary files in a private directory. This document says that directory is inside a mount namespace, not merely a temporary directory on the host filesystem.
- **Waking lifecycle** ([`control-execution-semantics.md`](control-execution-semantics.md)): the sandbox is prepared after input materialization and before user-process spawn. Sandbox preparation failure is an infrastructure failure, not a half-created Waking.
- **Effect authority** ([`effect-ambiguity-and-retry-semantics.md`](effect-ambiguity-and-retry-semantics.md)): network and external-filesystem access are denied by default and enabled only when declared effect authority exists. The sandbox is the enforcement point.
- **Fault locus** ([`control-execution-semantics.md`](control-execution-semantics.md) §"Effective Waking fault locus"): the sandbox contract is part of the effective execution envelope. Filesystem bindings, network permissions, and resource ceilings participate in the fault locus.
- **Storage integrity** ([`storage-validation-and-verification.md`](storage-validation-and-verification.md)): user processes cannot reach engine-private CAS, authority store, or definition-history namespaces. The sandbox is the enforcement boundary that makes storage-integrity assumptions hold without trusting user code.

---

## Explicit non-goals

- **GPU/accelerator isolation.** Device partitioning requires hardware-specific mechanisms beyond namespace isolation. A GPU-capable node type would bind-mount specific device nodes into the sandbox, but fine-grained GPU scheduling is out of scope.
- **Remote execution.** Sandboxing a process on a remote host requires a deployment and orchestration layer that does not yet exist.
- **Language-level sandboxing.** GIWRI runs arbitrary shell commands and binaries. The isolation boundary is the OS process, not a language VM.
- **macOS-native isolation.** No current macOS API provides equivalent namespace isolation. The managed-VM strategy avoids platform-specific sandbox code; Seatbelt/App Sandbox profiles are not maintained.
- **Exact seccomp allowlists.** The specific syscall set will be determined empirically when implementation begins. The document establishes the mechanism (seccomp BPF with deny-by-default posture), not the policy.
- **Container image management.** GIWRI does not run OCI container images. The sandbox isolates a single process invocation against an engine-constructed execution view, not a packaged application.
