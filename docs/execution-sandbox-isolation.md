# Execution sandbox isolation

**Status:** draft architectural stance — not yet implemented  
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
| **Network** | Denied by default. Enabled only when the Waking's Summon declares explicit external-effect authority, and then only to the extent declared. |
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
| **`nix` crate** | Safe Rust wrappers for `clone(2)` with `CLONE_NEWNS \| CLONE_NEWPID \| CLONE_NEWNET \| CLONE_NEWIPC \| CLONE_NEWUTS`, `pivot_root(2)`, `mount(2)`, `prctl(PR_SET_PDEATHSIG)`. Provides the namespace and mount isolation that defines the sandbox boundary. | >26M downloads, maintained by the `nix-rust` team. Battle-tested foundation. |
| **`landlock` crate** | Official upstream Rust binding for the Landlock LSM (Linux 5.13+). Unprivileged, no-root filesystem access control: restrict which paths the process can read, write, or execute after namespace setup. Defense in depth beyond mount isolation. | Official project from the Landlock kernel maintainers. |
| **Seccomp BPF** | Syscall allowlisting. Either via the `extrasafe` crate (deny-by-default rule sets with Landlock integration) or direct BPF filter construction. Restricts the kernel attack surface available to user code. | `extrasafe`: 264 stars, actively maintained. Seccomp itself is the mechanism behind Chrome, Flatpak, Docker, and every major Linux sandbox. |
| **`setrlimit` / cgroup v2** | Per-Waking resource ceilings (CPU time, memory, disk). `setrlimit` for basic per-process limits; cgroup v2 (via systemd scopes or direct cgroupfs) for tighter accounting when available. | Kernel primitives, universally available. |

### Why this composition over alternatives

| Alternative | Why not |
| --- | --- |
| **bubblewrap (bwrap)** | C binary, requires shelling out. GIWRI needs programmatic control over mount topology (materialized execution views are engine-constructed, not static bind-mount lists), and subprocess orchestration adds unnecessary failure modes. bwrap is a good reference implementation. |
| **kern** | Rust container runtime, but brings OCI machinery, compose files, and SDK patterns that are more than GIWRI needs. GIWRI is not running container images — it is isolating individual process invocations against engine-constructed filesystem views. |
| **hakoniwa** | Closest all-in-one Rust sandbox library. LGPL-3.0 for the library, small community (78 stars). The license constraint and community size are risks for a foundational dependency. |
| **WASM/V8** | Different isolation model (language-level, not OS-level). GIWRI executes arbitrary shell commands and binaries, not language-sandboxed functions. |

The integration layer is estimated at 200–400 lines of Rust: fork with namespace flags, set up mount tree from the engine-constructed execution view, apply Landlock rules, install seccomp filter, set resource limits, `PR_SET_PDEATHSIG`, exec the user command. Each piece is individually testable and replaceable.

### Composition shape

```text
engine constructs ExecutionView
        |
        v
fork child with CLONE_NEW{NS,PID,NET,IPC,UTS}
        |
        v
mount private tmpfs root
bind-mount materialized inputs (read-only)
bind-mount output directories (read-write)
bind-mount declared effect paths if authorized
mount minimal /dev (null, zero, urandom)
pivot_root into new root
        |
        v
apply Landlock ruleset (restrict to mounted paths)
        |
        v
install seccomp BPF filter (deny dangerous syscalls)
        |
        v
set PR_SET_PDEATHSIG(SIGKILL)
drop all capabilities
setrlimit per declared ceilings
        |
        v
exec user command
```

The engine parent monitors the child via the ordinary Waking lifecycle: wait for exit, harvest outputs from writable mounts, record `WakingResult`. If the engine exits first, `PDEATHSIG` ensures cleanup.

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
    |                       clone(CLONE_NEW{NS,PID,NET,IPC,UTS})
    |                       bind-mount inputs (read-only) from shared mount
    |                       bind-mount outputs (read-write)
    |                       landlock + seccomp + PR_SET_PDEATHSIG
    |                       exec user command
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
