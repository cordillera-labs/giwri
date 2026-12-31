# Execution sandbox isolation

**Status:** **normative.** The isolation contract below is frozen. The Linux mechanism is implemented in `crates/giwri-sandbox` (M2 slice S12); it was selected by the bounded S11 spike, whose measured evidence is recorded in [`../agent-plans/2026-08-27-m2-sandbox-spike-report.md`](../agent-plans/2026-08-27-m2-sandbox-spike-report.md). Milestone 2.1 added the ephemeral secret facility and moved the helper protocol to version 2; Milestone 2.2 added Runtime-realization projection as a version-2 request field and measured the network model against a real hermetic realization; Milestone 2.3 measured the same projection field carrying a package-store closure, member by member, and added no mechanism to do it. None of the three reopened the frozen behaviour. The payload-identity boundary separates construction identity from payload identity. By default a nested user namespace gives the payload non-root `1000:1000` with every capability set cleared. A command Summon may explicitly request namespace-local `0:0`; this identity and its capabilities are confined to that nested user namespace and are never host root. This additive option leaves the ten frozen behaviours as they stood.
**Scope:** kernel-level process isolation for Waking execution; the frozen behaviour, the selected mechanism, and the boundary between them  
**Non-goals:** choosing exact seccomp allowlists, designing GPU/accelerator partitioning, macOS-native isolation, remote execution sandboxing, or duplicating the execution-view materialization model frozen in [`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md)

This document has two halves, and the separation is load-bearing. **Implementation reconciliation note (2026-08-29).** The accepted effect-authority remodel removes generic `BindingKind::Effect` from the filesystem algebra. The current pre-alpha sandbox path still converts that legacy variant through generic `ScopeGrant` plumbing; this is now explicit implementation debt and must be removed before the reserved `0.3.0` authored surface is implemented. The measured network capability path remains valid and is the first real Waking-effect mechanism. See [`effect-authority-semantics.md`](effect-authority-semantics.md).

The **frozen behaviour** must hold regardless of mechanism, and replacing the mechanism does not reopen it. The **selected V1 mechanism** is one way to satisfy it on Linux, chosen on measured evidence and replaceable behind the `Sandbox` trait without the Waking lifecycle learning what a namespace is.

---

## Why sandbox isolation is essential

GIWRI executes user-authored Ritual definitions as shell actions and (eventually) script nodes. The engine must enforce the execution-view contract — private filesystem visibility, no mutable aliasing into CAS, controlled effect authority — at the operating-system level rather than trusting user processes to respect it by convention.

The architecture law is:

> **Every physical Waking runs inside kernel-enforced isolation. The sandbox boundary is the mechanism by which GIWRI's execution-view, effect-authority, and storage-integrity contracts become operating-system truth rather than documentation.**

Without kernel enforcement, a user process can read engine-private storage, mutate authoritative CAS objects, access the network despite having no effect authority, interfere with sibling Wakings, or observe host state that contaminates execution comparability.

---

## Frozen behaviour

These ten behaviours must hold regardless of mechanism. They are not new requirements — they are the kernel-enforced realization of the execution-view semantics already frozen in [`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md) §4–5 and the Waking lifecycle in [`control-execution-semantics.md`](control-execution-semantics.md) §"Minimal Waking lifecycle." The S11 spike and the S12 tests are organized around them one for one, so each is a measured claim rather than an intention.

| # | Behaviour | V1 state |
| --- | --- | --- |
| 1 | Engine-private `.giwri`, CAS, and registry state are **invisible** to the Waking. Enforcement is absence from the view, not refusal of a request to reach it. | Enforced |
| 2 | Process-visible filesystem scopes honour the declared read-only / private-writable split: `read` inputs read-only, `edit` working copies and `create`/`scratch` namespaces read-write. Waking external-effect authority is a separate dimension and may add only the typed process surface its adapter defines. | Filesystem half enforced; legacy generic-effect `ScopeGrant` plumbing pending removal. This row was corrected on 2026-08-29 on the evidence of `effect-authority-semantics.md` §1 and §5: the earlier "declared `effect` paths as declared" clause described a scope V1 never materialized. |
| 3 | Sibling Wakings cannot observe, signal, or interfere with each other. | Enforced |
| 4 | No ambient host filesystem access beyond the declared private view. | Enforced |
| 5 | Network is denied absent declared authority, and reachable when granted. | Deny half enforced exactly; the grant is coarse — see below |
| 6 | No orphaned Waking survives engine death. | Enforced |
| 7 | The `EffectiveResourceCeilings` sub-component of the effective Waking execution envelope is enforced to the extent this backend claims support; unsupported required ceilings refuse before payload launch; an engine-policy dimension on the explicitly unsandboxed backend is recorded as not established rather than claimed (`waking-resource-ceiling-semantics.md` §9). | Wall clock, engine-owned STDIO capture and the zero core-file ceiling are enforced here, and the writable-scratch footprint is monitored by the engine's watchdog and recorded as such (since 2026-12-03); five of the six mechanism-level `setrlimit` slots are measured, not Waking-scoped, and deliberately unpopulated — see [Measured per-Waking ceiling mechanisms](#measured-per-waking-ceiling-mechanisms) |
| 8 | Scratch and private execution state are cleaned up, with the outcome recorded. | Enforced by the Waking lifecycle, not by the sandbox |
| 9 | Sandbox, spawn, and infrastructure failures are deterministically classified and distinguishable from user-code failure. | Enforced at the boundary; partly flattened on the record — see below |
| 10 | Sandboxed versus unsandboxed execution is recorded on the Waking. | Enforced |

Behaviour 1 is stated as absence rather than refusal deliberately. A denied request is a signal, and a Waking that can distinguish "this path exists and I may not have it" from "this path does not exist" can probe the engine's private state through the shape of its own failures.

Four of the ten hold with a caveat that this document states rather than rounds off:

- **Scope-source path binding still has a check/use race (1–4).** The current `bind_scope` path inspects a source pathname and later asks the kernel to resolve that pathname again for the bind mount. The frozen execution-view contract forbids that second resolution from selecting a different object than the one authorized. An exploit-first real-kernel spike now tests whether the current topology can be raced into such a substitution, followed by a deterministic forced-race regression and descriptor-anchored hardening. Until that work lands, this is a known implementation gap in how the frozen isolation contract is realized, not a weakening of the contract itself. See `DEFERRED.md` and `agent-plans/2026-09-03-sandbox-scope-toctou-exploit-and-hardening-plan.md`.

- **The network grant is coarse (5).** Denial is exact: an empty network namespace in which even loopback is unreachable and the failure is an immediate `ENETUNREACH` rather than a timeout. A grant, however, keeps the engine's own network namespace, which is all-or-nothing and does **not** meet "only to the extent declared". The graduated grant is deferred with its candidate mechanisms in `DEFERRED.md`. The exact model, and where a granted Waking's DNS and TLS facilities come from, is "The network model, and where DNS and TLS come from" below.
- **Every admitted ceiling is enforced here, and five measured mechanisms do not mean what their names suggest (7).** The normative resource model is owned by [`waking-resource-ceiling-semantics.md`](waking-resource-ceiling-semantics.md), not by Linux mechanism names. Wall clock is enforced by the supervisor. Enabled engine-owned stdout/stderr capture had the same obligation and discharged it on 2026-09-05: the engine creates each stream's endpoint, holds the read end, and drains it with a reader bounded at `limit + 1` bytes, so the ceiling is enforced by the transport rather than measured after the payload has written whatever it liked. The helper's part is unchanged in kind — it opens the write end before the pivot, at the same place and for the same reason it already opened a routed output file — so the payload inherits a descriptor onto something it cannot name, and no inherited-descriptor channel out of the sandbox is created. One of the specification's six `setrlimit` slots is supplied by the executor — `RLIMIT_CORE` at zero — and R0 measured why the other five must not be fixed by simply populating them: `RLIMIT_CPU`, `RLIMIT_AS`, `RLIMIT_FSIZE`, `RLIMIT_NOFILE` and `RLIMIT_NPROC` each bound *one process* — or, for `RLIMIT_NPROC`, one account — rather than one Waking, so none of the five can carry a Waking-scoped public meaning. `RLIMIT_FSIZE` in particular is a per-file mechanism and does not bound aggregate writable filesystem growth; the engine-provided writable-scratch surface is bounded instead by `size=` and `nr_inodes=` on the mount the helper makes for it, which holds across every process of the Waking and needs no rlimit slot. Growth of a host-backed writable scope remains open and has no mechanism in this vocabulary. An effective semantic ceiling that this backend cannot enforce must cause pre-launch refusal rather than silent weakening.

- **Infrastructure failure is classified precisely and recorded coarsely (9).** The boundary distinguishes unavailability, refusal, per-step setup failure, and spawn failure, and every setup step is individually named. The `WakingResult` flattens all of them to one detail code with the boundary's rendered message as prose. A reader can see *that* the process never ran and read why; it cannot branch on the reason structurally.

**Identity inside the sandbox.** Construction runs as uid 0 of its first user namespace, mapped to the invoking host uid/gid, because mount construction and `pivot_root` require that namespace-local authority. It is engine-private mechanism unless a command Summon expressly requests `identity = "root"`. After the private root, Runtime projection, scopes, `/dev`, secrets, `/proc`, `pivot_root`, the resource ceilings, and the sandbox host name are complete, stage 2 enters a nested user namespace. The default maps inner uid/gid **1000:1000** through construction uid/gid 0 and clears every process-visible capability set, the bounding ceiling included. With the explicit `root` identity, it maps only **0:0** through construction uid/gid 0 and retains capabilities only in this nested user namespace. This does not grant host root or authority over the parent mount namespace. Landlock and the working directory follow in either case; Landlock remains enforced for both identities. The Waking records the effective uid/gid. Writes to writable host-backed scopes remain owned by the invoking host uid/gid.

No host supplementary group is mapped into either payload identity: `setgroups` is denied before the single gid map. Residual unmapped groups may render as the overflow gid, and are designed and asserted to be permission-inert. Scopes, the Runtime projection, and secret facilities are owned by the mapped payload uid, so owner bits govern them; the supplied `/dev` nodes and `/proc` use group-independent other-class access. The secret facility remains `0700` and its files `0600`, owned by the payload identity. Ordinary payloads have every capability set cleared; an explicit namespace-root payload retains only capabilities of its nested user namespace. Publish remains an engine-side host-filesystem transition under the invoker's real credentials and is outside this payload-identity contract.

---

## Selected V1 mechanism: compose from battle-tested Rust primitives

GIWRI owns a lightweight isolation layer composed from individually mature, well-audited components rather than depending on a single all-in-one sandbox crate or shelling out to an external tool.

### Components

Everything in this table is implemented and exercised. Components considered for the composition but **not** part of it are in [Optional hardening](#optional-hardening-not-part-of-the-v1-contract) below; nothing in the frozen behaviour depends on them.

| Component | Role |
| --- | --- |
| **`nix` crate** | Safe Rust wrappers for `unshare(2)` with `CLONE_NEWUSER \| CLONE_NEWNS \| CLONE_NEWPID \| CLONE_NEWIPC \| CLONE_NEWUTS` (plus `CLONE_NEWNET` when network authority is denied), `pivot_root(2)`, `mount(2)`, `umount2(2)`, `prctl(PR_SET_PDEATHSIG)`, `setrlimit(2)`, `sethostname(2)`, `kill(2)`, `waitpid(2)`. Provides the namespace and mount isolation that defines the sandbox boundary. Maintained by the `nix-rust` team; the S11 spike verified that every wrapper the composition needs is a safe `fn`. |
| **`landlock` crate** | Official upstream Rust binding for the Landlock LSM (Linux 5.13+), used at ABI V5. Unprivileged, no-root filesystem access control applied after the root is constructed: read-only on `/`, read-write on `/tmp`, the home, `/dev/shm`, each device node in `/dev`, and each materialized writable filesystem scope, plus write-only on the payload's own output streams and read-only on its input. Waking effects are not generic filesystem scopes; a typed effect adapter that needs a device/socket mount must add only that selected facility. **Load-bearing, not defense in depth** — see below. Official project from the Landlock kernel maintainers. |
| **`setrlimit`** | The per-*process* ceiling seam: CPU time, address space, file size, descriptors, processes, core size. The helper applies every ceiling the specification carries, and R0 measured what each one then bounds — see [Measured per-Waking ceiling mechanisms](#measured-per-waking-ceiling-mechanisms). Only the core-file slot is Waking-scoped in the sense the public vocabulary needs, and it is the only one the executor populates, at zero, for every Waking. The other five are per-process hardening whose sum over a Waking's processes is unbounded; a later plan that wants them applied adds the constant, its envelope record and its constancy test together. |

The layer is a few thousand lines of safe Rust across the crate and its helper binary. Each piece is individually testable and replaceable, and the whole of it sits behind one `Sandbox` trait so the mechanism can be replaced without the Waking lifecycle learning anything about namespaces.

### Measured per-Waking ceiling mechanisms

The composition offers seven candidate ceilings. R0 of the resource-ceiling plan
measured every one of them against a real kernel before any of their names could
become public vocabulary, because an enum variant is not evidence that a payload
was bounded. The specimens are
`crates/giwri-sandbox/tests/resource_ceiling_mechanisms.rs`; each states its host
qualification and skips green with a printed reason rather than passing quietly.

| Semantic candidate | Kernel mechanism | Measured scope | Terminal behaviour | Portability caveat |
| --- | --- | --- | --- | --- |
| wall-clock time | supervisor deadline, then `kill(-1)` from the namespace's PID 1 (sandboxed) or `kill(-pgid)` (unsandboxed) | **the whole Waking** on the namespace backend — a descendant that called `setsid` was still reached; **the process group only** on the unsandboxed backend, where the same descendant outlived the ceiling and went on writing | `TerminalOutcome::TimedOut`, recorded as the ceiling rather than as the payload's signal | the namespace half was measured on zebes on 2026-09-06 (the R0 host refuses unprivileged user namespaces and skips it). The group half is an *unenforced* dimension on that backend rather than an accepted limit |
| CPU time | `RLIMIT_CPU` | **one process**, summed over its threads: four spinning threads reached a one-second ceiling in 262 ms of wall time where one took 1.02 s. A child starts a fresh counter — a parent at zero CPU sat under the same ceiling while its child spent a full second and was killed | `SIGKILL` as the helper sets it (`setrlimit(r, v, v)`, soft equal to hard); `SIGXCPU` first only when the hard limit is above the soft one | a Waking that starts N processes may spend N × the ceiling. Under the helper's spelling the breach is also indistinguishable, from the signal alone, from the supervisor's own timeout kill |
| address-space size | `RLIMIT_AS` | **one process's virtual address space**. Under 256 MiB the payload could not reserve 1 GiB — and made the host hold 320 MiB of tmpfs pages anyway | the allocation fails and the payload is told; no signal | this is not a memory ceiling. tmpfs pages are host memory the payload never maps, so any field spelled "memory" over this mechanism is false the moment the payload writes to `/tmp` |
| maximum single-file size | `RLIMIT_FSIZE` | **one file**. A 4096-byte ceiling stopped an 8 KiB write at exactly 4096 bytes and permitted 512 separate 4096-byte files — 2 MiB — without complaint | `SIGXFSZ`; `EFBIG` where the signal is handled or ignored | per-file and per-process. It bounds no footprint, and publishing it as though it did is the mislabelling `waking-resource-ceiling-semantics.md` §8 forbids |
| engine-provided writable-scratch footprint (narrowed 2026-09-06 from whole-Waking; disk-backed 2026-12-03) | **[Revised 2026-12-03]** none in the helper: the engine creates a per-Waking directory beneath its state directory, the helper binds it at its staging point, and the engine's watchdog polls its allocated bytes and entries and stops the Waking past either (`waking-resource-ceiling-semantics.md` §8). Until 2026-12-03 it was `size=` and `nr_inodes=` on the helper's `/tmp` tmpfs, verified after the mount and refused at a `scratch-bound` setup step; both that step and its `scratch-bound-unavailable` diagnosis are retired. The root tmpfs keeps a fixed helper bound, read back through the mount-and-verify path and refused at the `root-tmpfs` step, plus a per-node `from_file` Landlock grant under `/dev` as hardening; host-backed writable scopes are outside the dimension | **the engine's, not any process's or any mount's** — the watchdog sees every process's writes through the one directory. The tmpfs bound it replaced was measured 2026-09-06 on zebes (x86-64, kernel 7.0.0-29-generic, unprivileged user namespaces permitted): `size=1m,nr_inodes=16` accepted exactly 1 048 576 bytes and 14 further names | the Waking is stopped and terminalizes `execution_failed/scratch_limit_exceeded` (or `scratch_unmeasurable`, when part of the directory stays closed to the watchdog); a write between two polls can pass the bound first, so the status is `monitored` and the poll interval is recorded beside it (the tmpfs answered `ENOSPC` with no signal) | a disk directory pins no host memory, which a tmpfs per running Waking did; declared writable scopes stay outside the dimension by name and their growth stays an open hole (`waking-resource-ceiling-semantics.md` §11 item 13) |
| private `/dev/shm` (added 2026-12-31) | `size=` and `nr_inodes=` on its own tmpfs, read back after the mount | **the whole Waking**: every process writes through the one mount. A 1 MiB bound accepted exactly 1 048 576 bytes | `ENOSPC` for a write or a new name; `SIGBUS` for touching a mapped page the tmpfs cannot supply | host memory, taken as pages are written and at most the bound. The engine is not told, so it cannot name the ceiling as the cause |
| open-file count | `RLIMIT_NOFILE` | **one process's descriptor table**, counting what it inherited: a ceiling of 64 left room for 61 further descriptors | `EMFILE` error return; no signal | per process, and inherited, so a Waking's total open descriptors are bounded by ceiling × processes rather than by the ceiling |
| process/task count | `RLIMIT_NPROC` | **every process the real user id owns in the user namespace** — not the ones this Waking started. A ceiling of 4 refused the payload's very first spawn with `EAGAIN`, although it had created nothing | `EAGAIN` at `fork`; no signal | not Waking-local wherever the payload shares a user namespace with the account, which is every unsandboxed Waking. It becomes Waking-local only inside the helper's nested user namespace, whose ucounts start near zero — a claim no host available to this work could measure |
| core-file production | `RLIMIT_CORE` | **the crashing process's dump.** At zero, an aborting payload left nothing beside it | the crash signal is unchanged; no dump is written | the ceiling is checked before `core_pattern` is consulted, so zero suppresses the dump whether the pattern names a file or a pipe (the R0 host's is an apport pipe). No value a workflow could choose changes anything a Waking can observe |
| engine-owned STDIO capture | engine-side bounded reader (`crates/giwri-sandbox/src/capture.rs`) | **the whole Waking's stream**, per stream, backend-independently | `execution_failed/stdio_capture_limit_exceeded`; `capture_unenforceable` when the transport cannot be established before launch | none; the mechanism is the engine's own and does not depend on the kernel. Landed 2026-09-05 |

The per-backend split in the wall-clock row is now something the code says as
well as something this document says. Both mechanisms are reached through
`giwri-threshold`, the crate that owns the operating-system boundary
(`crates/giwri-threshold/src/process.rs`), and leadership of a process group is
a parameter of starting there rather than an assumption of it: `start_leading_group`
returns a `GroupLeader`, whose `group()` yields the `ProcessGroup` token
`end()` is spelled on, and `start` returns a `GroupMember`, which has no group
to name. The sandbox helper's second stage
(`crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs`) and the payload it
execs both decline, deliberately, because each has to stay inside the group the
engine's ceiling addresses; the helper's own `kill(-1)` stays a namespace-wide
signal rather than a group end, and states beside itself why no group primitive
could express it.

"Declines" there is literal: `start` performs no process-group operation at
all, and that is load-bearing rather than tidy. Stage 2 is started *after*
`unshare(CLONE_NEWPID)`, so it is PID 1 of a new PID namespace in which stage
1's process-group identifier names nothing; even restating the caller's own
group — a `setpgid(0, getpgrp())` that is a no-op anywhere else — is refused
with `EPERM` and fails the re-exec before the image is reached. A build that did
so reported every namespaced Waking as an unavailable sandbox, caught by
`criterion_2_availability_is_established_by_launching_a_real_sandbox` on a host
where the isolation actually works. The residue that motivated stating a group
is handled by ownership instead: `start_leading_group` consumes its `Command`,
because `process_group` is a builder setter no later call can clear, so a value
that asked for leadership cannot be started again as a member.

Which mechanism a Waking ends by therefore remains a property of the recorded
`SandboxKind`, and a stage that declines leadership can no longer address a
group at all — so the mechanism cannot be mis-signalled from a non-leader. Two
limits on that guarantee are worth stating, because "impossible" in an isolation
document reads as a security invariant rather than as a description of one
crate's API. Which stages may *ask* for leadership is still a reviewed choice at
each call site, not a property of the types: nothing stops a future edit from
switching stage 2 to `start_leading_group`, which on the unsandboxed backend
would put it outside the `kill(-pgid)` the ceiling sends. And that everything
routes through the crate at all is held by the `command_started_outside_threshold`
and `raw_process_syscall_outside_threshold` lints rather than by the compiler —
see "What the lint still does not reach" in `docs/engineering-rules.md` for
where that guard stops.

Two further measurements govern R5 rather than a dimension of their own.

**A Landlock rule anchored on a node narrows the grant and costs nothing.** The
helper used to grant `AccessFs::from_all` on the `/dev` *directory*, so a payload
could create entries there and grow the root tmpfs through them. Replacing that with
one rule per bound device node denies exactly that while leaving each node
writable — measured for both `AccessFs::from_all` and `AccessFs::from_file`
anchored on a non-directory. The compatibility result is the same for all three
shapes, which is the part worth knowing: on the R0 host (kernel 6.8, against the
ABI V5 the helper asks for) even the present directory rule reports
`RulesetStatus::PartiallyEnforced`, and the helper refuses only
`RulesetStatus::NotEnforced`. A rule the crate downgrades is therefore
indistinguishable from an intact one by that check alone, on every kernel below
the asked-for ABI. `AccessFs::from_file` is the spelling that states the intent
rather than leaving the crate to infer it, and it is what the helper now writes:
one rule per bound device node, and no rule on the directory that holds them.

**The unsandboxed backend applies no `setrlimit` ceiling and refuses none.** A
specification carrying five `setrlimit` ceilings ran a payload that observed none
of them — CPU, address space and file size all unlimited, descriptors this host's
own million. Under
[`waking-resource-ceiling-semantics.md`](waking-resource-ceiling-semantics.md) §9
that is acceptable for exactly the engine-policy dimensions and exactly this
backend, provided the record says so — and it now does: the envelope carries each
such dimension as *not established*, the way `SandboxKind::Unsandboxed` already
carries the unbound filesystem view and the absent network denial. Every authored
ceiling is engine-enforced on this backend already. What the measurement rules
out is a record that claims a ceiling this backend never applied, and what the
status rules out is a substitution across the two: an unsandboxed Waking and a
sandboxed one now compute different reuse keys, because the statuses differ.

**Where these were measured.** Every row above marked measured was measured on
one host: x86-64 Ubuntu, kernel 6.8.0-138-generic, four cores,
`kernel.apparmor_restrict_unprivileged_userns=1`, Landlock present in
`/sys/kernel/security/lsm`. The two rows that need a host granting unprivileged
user namespaces — the namespace backend's wall-clock reach and the tmpfs
`size=`/`nr_inodes=` bound — were measured on 2026-09-06 on zebes, x86-64,
kernel 7.0.0-29-generic, `kernel.apparmor_restrict_unprivileged_userns=0`; the
same host re-measured the Landlock node rule against a kernel at the asked-for
ABI. [`architecture-test-contract-assessment.md`](architecture-test-contract-assessment.md)
§7 carries each row's host qualification.

### Why this composition over alternatives

| Alternative | Why not |
| --- | --- |
| **bubblewrap (bwrap)** | C binary, requires shelling out. GIWRI needs programmatic control over mount topology (materialized execution views are engine-constructed, not static bind-mount lists), and subprocess orchestration adds unnecessary failure modes. bwrap is a good reference implementation. |
| **kern** | Rust container runtime, but brings OCI machinery, compose files, and SDK patterns that are more than GIWRI needs. GIWRI is not running container images — it is isolating individual process invocations against engine-constructed filesystem views. Milestone 2.2 did not weaken this: GIWRI's OCI provider composes distribution and layer-application libraries to *produce* a root filesystem, and this layer then binds that tree read-only under a root it built itself. Nothing acquires a container runtime's lifecycle in the process. |
| **hakoniwa** | Closest all-in-one Rust sandbox library. LGPL-3.0 for the library, small community (78 stars). The license constraint and community size are risks for a foundational dependency. |
| **WASM/V8** | Different isolation model (language-level, not OS-level). GIWRI executes arbitrary shell commands and binaries, not language-sandboxed functions. |

### Composition shape: two-stage re-exec

The draft stance in this document once proposed `clone(2)` plus `pre_exec`. The S11 spike rejected it, and the report records the measurement behind every ordering constraint below.

GIWRI does **not** compose the sandbox with `clone(2)` plus `pre_exec`. Both of that approach's load-bearing primitives are `unsafe` in Rust — `nix::unistd::fork` is a `pub unsafe fn`, and `CommandExt::pre_exec` is an `unsafe fn`, correctly so, since it runs arbitrary code in the post-fork window where only async-signal-safe operations are legal while this setup allocates throughout. Neither is necessary.

Instead the engine spawns a dedicated `giwri-sandbox-helper` binary through an ordinary `std::process::Command`, and the helper builds the sandbox entirely in safe code. The key fact is that `unshare(CLONE_NEWPID)` affects the caller's *subsequently created children* rather than the caller, so an ordinary `Command::spawn` after the unshare yields PID 1 of the new PID namespace with no `fork` and no `pre_exec` anywhere. **No per-crate `unsafe` exception is needed; `unsafe_code = "forbid"` stays workspace-wide.**

The composition needs two helper stages, not one:

```text
engine constructs ExecutionView, then a SandboxSpec
        |  Command::spawn, one versioned text request written on stdin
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
        |    project the Runtime realization's userspace, read-only
        |    stage the scratch surface (a bind of the engine's per-Waking
        |      directory); bind its tmp/ at /tmp and its home/ at
        |      /home/giwri; detach the staging mount
        |    bind each materialized filesystem scope; remount read-only scopes MS_RDONLY
        |    minimal /dev (null, zero, full, random, urandom), and links
        |      fd, stdin, stdout, stderr into /proc/self/fd
        |    tmpfs /dev/shm under the recorded bound (1777)
        |    GIWRI's generated /etc from its fixed template (0755 dir, 0644 files)
        |    tmpfs the secret facility (0700); write its files (0600)
        |    mount /proc                   <- BEFORE pivot_root
        |    pivot_root; umount2(MNT_DETACH) the old root
        |    apply the Landlock ruleset; setrlimit; set the host name
        |  Command::spawn(the user command)         -> the payload, PID 2
        v
payload
```

**[Revised 2026-12-03]** The payload's `/tmp` and its home `/home/giwri` are
disk-backed: both are the engine's per-Waking directory
`<state dir>/scratch/<waking>/`, its `tmp/` (`1777`) and `home/` (`0755`), which
the helper binds rather than mounting a tmpfs, and which the engine removes when
the Waking ends. Files the payload writes there are owned by the invoking
account, as a writable scope's are. What stays in memory is the root tmpfs, with
its fixed bound; the secret facility, which must
(`runtime-environment-and-secret-semantics.md` §8.0); and `/dev/shm`.
The helper refuses a scratch directory that already holds a `tmp/` or `home/`,
so a directory is never shared between Wakings.

**[Added 2026-12-31]** The payload has a private `/dev/shm`: a tmpfs of its own,
`1777`, `nosuid,nodev,noexec`, under the bound the Waking records
(`waking-resource-ceiling-semantics.md` §8). POSIX semaphores and shared memory
live there, so without it Python's `multiprocessing.Pool` and anything else that
opens one failed with `ENOENT`. It is mounted by the path that mounts the root
tmpfs, read back the same way, and refused at the `shared-memory` step when the
kernel did not take the bound. Landlock grants the payload that directory and
nothing else new under `/dev`. It is in memory because it has to be: measured
2026-12-31, a C library of version 2.31 refuses every semaphore with `ENOSYS`
when `/dev/shm` is a directory on ext4, where 2.41 accepts it.

**[Added 2026-12-31]** `/dev/fd`, `/dev/stdin`, `/dev/stdout` and `/dev/stderr`
link to `/proc/self/fd` and its first three entries, as container runtimes
provide them. Without `/dev/fd` a shell's process substitution, `<(...)`, failed
with `ENOENT`. The links name only what the process already holds open. A
payload's captured streams are the engine's own files, outside its root, so
Landlock refuses to open one again by name; each routed stream therefore has a
rule of its own, allowing only what the inherited descriptor does: reading the
input, writing the output. The input is the engine's file rather than a copy, so
that it cannot be opened for writing is asserted.

Waking external-effect authority is not a materialized filesystem scope. If a concrete typed effect adapter exposes a process-visible facility, that adapter must add the selected facility to the private root, descriptor table, namespace, or broker configuration explicitly and define its authority; the generic filesystem scope machinery does not manufacture an effect surface.

Stage 2 doubles as the namespace's init: it reaps orphans reparented onto it, and it is the process from which the wall-clock ceiling's `kill(-1, SIGKILL)` is issued — a kill that reaches every process in the namespace, including anything the payload double-forked away, and cannot reach anything outside it.

Three constraints in that ordering are not stylistic, and each was established by measurement:

- **Two stages, not one.** After `unshare(CLONE_NEWPID)` the caller is not itself in the new PID namespace, so a single-stage helper can neither mount a procfs reflecting it nor act as the init whose death collapses it.
- **`/proc` before `pivot_root`.** The kernel's `mount_too_revealing()` check refuses a fresh procfs when the mount namespace is owned by a non-initial user namespace and no fully visible procfs is already present. Detaching the old root removes the last one, so mounting afterwards fails with `EPERM`. The same constraint applies to `sysfs`.
- **Read-only binds need an explicit remount.** A bind mount does not inherit read-only from the flags of the original `mount` call: `MS_BIND` first, then a second `MS_BIND | MS_REMOUNT | MS_RDONLY` on the same target. Omitting the second call yields a silently writable "read-only" input, which no test catches unless it specifically tries to write to a read-only scope.

**Landlock is required, not optional.** Mount topology alone leaves the sandbox's own tmpfs root writable: a payload can create files anywhere in the pivoted root that no read-only bind happens to cover. The ruleset — read-only on `/`, read-write only on the materialized writable filesystem scopes plus `/tmp`, the home facility `/home/giwri`, `/dev/shm`, and each device node — closes that, at no measurable cost. A kernel that will not enforce it is a degraded configuration to be classified, not silently accepted; `landlock`'s best-effort compatibility level degrades gracefully by design, so the returned `RulesetStatus` is checked and `NotEnforced` is treated as unavailability.

**The request travels on a pipe, not in `argv`.** Protocol version 1 handed the
request to stage 1 as `argv[1]`, which is world-readable through
`/proc/<pid>/cmdline` for as long as the process exists. That was survivable while
a request carried only non-secret authorization, and stopped being survivable when
Milestone 2.1 gave a sandboxed payload ephemeral secret delivery
([`runtime-environment-and-secret-semantics.md`](runtime-environment-and-secret-semantics.md) §8):
a delivered credential in `argv` is a credential published to every process on the
host. Version 2 therefore writes the whole request to stage 1's standard input, and
stage 1 writes the restaged request to stage 2's — one private channel rather than a
second, differently shaped channel beside the first. A child that ends before
reading is not diagnosed as unstartable; the truncated request is read as a protocol
refusal at the far end, which is the truthful locus.

**The Runtime realization is the base userspace, and it is projected before
anything else.** A resolved Runtime realization
([`runtime-environment-and-secret-semantics.md`](runtime-environment-and-secret-semantics.md))
states where its executable userspace is held on this executor and where the
realized process sees it, and the sandbox specification carries that statement
verbatim. "Where it is held" is a pathname the separately executed helper resolves
for itself, so it must be one that means the same thing there: the engine's
caches beneath an anchored project are rooted at that anchor's
`/proc/self/fd/<n>` name, which resolves against the helper's own descriptor
table, and the OCI provider therefore states the kernel's current name for the
root it walked to (no-follow beneath the engine-composed remainder), confirmed to
still resolve to that directory. The specification refuses any host path beneath
`/proc/self` or `/proc/thread-self` before anything is launched. The same
defect reached the Nix provider, whose `nix build --out-link` named a held
root beneath the anchor's descriptor alias; it now exports that directory the
same way, and the refusal is no longer the specification's alone: every start
through `giwri_threshold::process` refuses such a name among a command's
arguments and environment values (`giwri_threshold::process_relative`), except
the two payload starts, whose vectors are authored and where `/proc/self` means
the payload's own process. The program path and working directory are not
examined, because both are resolved before `exec` in the starting process. The helper
resolving that name again is the same point-in-time binding every other source
path it is given has. A provider whose userspace *is* a root filesystem states one projection
at `/`; because the sandbox root is the engine-owned tmpfs the pivot is performed
from, that form cannot be mounted there and is projected instead as the tree's own
top-level entries — `/bin`, `/etc`, `/lib`, `/usr` — each bound read-only, with a
top-level symlink reproduced *as a symlink* rather than bound, since `mount(2)`
resolves its arguments and would attach whatever the link names. A provider whose
userspace is not root-filesystem-shaped states its own targets and they are bound
where it said. A package-store provider states one projection per member of the
closure it realized, each at the member's own absolute path, because that is
where every binary in that closure was built to look for its neighbours. A
member is carried as the kind of object it is, by the same rule as a top-level
entry: a directory or a regular file is bound read-only, and a link — real
closures hold them, such as a wrapper's `-man` output pointing at the wrapped
package's — is reproduced as a link, never bound. The store paths a link names
are references Nix puts in the closure, so its target is projected beside it;
GIWRI does not check that, and a link whose target is absent would dangle
inside the private root rather than reach the host. The
store directory itself is never a target, since binding it would carry every
unrelated package on the executor into every Waking. The intermediate
directories such members resolve through — `/nix/store` for a closure of
`/nix/store/…` paths — are created as ordinary directories in the private
root's own tmpfs while the mount points are made, and are unwritable for the
same reason the rest of the private root is: the Landlock ruleset grants write
authority over GIWRI's own facilities and the declared writable scopes and over
nothing else. A realization that projects nothing — the bootstrap one, whose
userspace is ambient host state — yields the specification the sandbox has always
been given.

Precedence follows the ordering: the realization first, then the scratch surface
(`/tmp` and the home), then the materialized filesystem scopes, then GIWRI's
own `/dev` and `/dev/shm`, composed `/etc`, secret facility and `/proc`. A scope may be declared
beneath `/home/giwri` — that is how content is placed in the home on purpose —
but a scope at or beneath `/proc`, `/dev`, `/etc` or `/tmp` is refused before
launch ("which GIWRI creates itself"), as is a scope that would cover the home:
the first would be mounted over or would hide part of the recorded scratch
surface, which before 2026-12-03 happened silently for a scope under `/tmp`. The
facilities are excluded from a whole-tree projection outright rather than mounted
over it, because GIWRI writes *into* `/dev` and into the secret facility while
building the root and cannot write into a read-only bind of an image's own `./dev`;
a materialized scope is not excluded, because binding it over its projected path
is an ordinary overmount. Five arrangements are refused before anything is
launched rather than discovered halfway through building a root: a projection
that would cover a GIWRI facility, one that would sit beneath a facility and be
hidden by it, a materialized filesystem scope declared *beneath* a projected
path — whole-tree projections included, judged against the expanded top-level
entries the realization actually ships — whose mount point would have to be
created inside read-only userspace, two projections whose normalized targets
stand in an ancestor/descendant relation and so could not both survive the
mount ordering, and a projection carrying anything other than directories,
regular files, and symlinks: a device node, FIFO, or socket anywhere in a
projected tree — the walk inspects it entirely before accepting it — is host
authority no read-only bind neutralizes, and is refused with the object's mode
named. An effect-authority label that materializes no object does not enter
that mount precedence relation.

The projection is read-only without exception, and the second `MS_RDONLY` remount
matters more here than anywhere else: the realization's tree is engine-private and
shared by every Waking that resolved the same realization, so a writable
"read-only" bind would let one payload edit the base userspace of all of them. The
development implementation (`Unsandboxed`) **refuses** a specification carrying a
projection rather than approximating it: everything else that implementation omits
it omits upwards, and is recorded as `SandboxKind::Unsandboxed`, but running a
payload against the host's own `/usr` while its Waking records a hermetic
realization would make the recorded Runtime a fiction.

`runtime` is an ordinary request field that claimed no protocol revision of its
own. A request that carries none is byte-identical to one without the field, the
transport and escaping are unchanged, and the decoder's vocabulary is closed — a
helper of an older build handed a `runtime` line refuses at the `protocol-decode`
step before creating a namespace, so the failure a version bump exists to prevent
(a helper silently ignoring authority it does not understand) is unreachable.
The protocol's actual revisions are the transport moves: the request onto the
standard-input pipe, and the payload-started marker between request and report.

**The ephemeral secret facility is a mount, not a copy.** A Waking whose Runtime
declares a file-delivered secret gets one more GIWRI-created `tmpfs`, mounted
`0700` at the facility path before the pivot, with each secret file created `0600`
within it. It is the same class of minimal facility as `/proc`, `/dev`, and `/tmp`,
and its properties follow from being one: the secret never touches the host
filesystem, it is outside every declared scope so the alias walk and harvest
cannot structurally reach it, and it dies with the mount namespace — so there is no
cleanup step that could fail to run. Landlock grants it read access along with the
rest of `/` and no write access, because the helper writes it before
`restrict_self` and the payload only reads it.

`chroot` is not an alternative to `pivot_root`: it leaves the old root reachable through any retained descriptor, whereas `pivot_root` followed by a detaching unmount removes it from the mount namespace entirely.

The engine monitors the sandbox via the ordinary Waking lifecycle: wait for the helper's report, harvest outputs from writable mounts, record `WakingResult`. If the engine exits first, `PDEATHSIG` collapses the whole namespace.

### The network model, and where DNS and TLS come from

Frozen behaviour 5 is two mechanisms with nothing in between, and this is the
whole of what V1 implements.

| Authority | Mechanism | What the payload observes |
| --- | --- | --- |
| Denied — no `network` capability | Stage 1 adds `CLONE_NEWNET` | An empty network namespace: `lo` exists, it is **down**, and every connection — loopback included — fails immediately with `ENETUNREACH` rather than hanging |
| Granted — the `network` capability | Stage 1 omits `CLONE_NEWNET` | The engine's own network namespace, entire: the same interfaces, the same routes, the same reachability the engine has |

There is no third state, no per-destination filter, and no partial grant. A
granted Waking is as reachable as the engine that launched it, which is coarse,
does **not** meet "only to the extent declared", and is recorded as coarse
wherever the effective envelope is reported. `DEFERRED.md` carries the graduated
grant and its candidate mechanisms.

Two consequences follow that are easy to state wrongly, so they are stated here.

**Denial is not a firewall; it is the absence of a network.** Nothing is
consulted, nothing is refused, and no policy is evaluated. The payload has no
usable interface, so there is nothing for a policy to be about. This is the same
shape as behaviour 1: absence rather than refusal, so a payload cannot probe
authority through the shape of its own failures.

**A grant carries no host configuration with it.** Reachability is a
namespace; DNS and TLS are userspace. The law, as restated by the owner on
2026-12-03 (plan `agent-plans/2026-12-03-sandbox-home-etc-and-installable-base.md`
§3A):

> **GIWRI never copies host resolver, name-service or trust state into a
> sandbox. It may supply a generated `/etc` that does not depend on the host.**

Hermeticity and least authority are the reasons for the law, and the restated
form keeps both. Every kernel-sandboxed Waking gets GIWRI's own `/etc`, written
by the helper from a fixed engine template, and nothing in it is read from the
host:

| File | When | Content |
| --- | --- | --- |
| `passwd`, `group` | always | one entry for the Waking's fixed uid/gid (`giwri:x:1000:1000:GIWRI Waking:/home/giwri:/bin/sh`) |
| `hosts` | unless `name_service = "realization"` | localhost only |
| `nsswitch.conf` | unless `name_service = "realization"` | `hosts: files dns` |
| `resolv.conf` | with `network` granted, unless `name_service = "realization"` | `nameserver 1.1.1.1`, `nameserver 8.8.8.8` (owner-approved public resolvers) |

An image's other `/etc` entries — `ssl`, `os-release`, and the rest — are
projected one level down, read-only, beside the generated files. The image's
own `passwd`, `group`, `resolv.conf`, `hosts` and `nsswitch.conf` are not
projected; GIWRI's take their place. A store-shaped realization has no `/etc`,
so its payload sees the generated files alone. `/etc` is a facility on the root
tmpfs: it is not Landlock-writable, and its files are `0644`.

**The author can override the name service, and only the author.** An image or
flake prepared with a network configuration of its own — internal DNS, a
resolver of its own — is selected with the Runtime's `name_service =
"realization"`. GIWRI then writes none of the three name-service files, and the
realization's own stand untouched; a store closure carrying none has none. The
choice is part of the Runtime definition's identity, is recorded on the
Waking's envelope (`name_service`, present for every kernel-sandboxed Waking),
and is in the exact-reuse key through that envelope. There is no value naming
the host and no authored resolver list: a custom network setup belongs in a
realization.

Trust state is never GIWRI's to supply under either choice: a payload validates
TLS only against anchors its realization carries.

The practical reading for an author: a Runtime whose image ships no CA bundle
will fail TLS verification inside the sandbox even with `network` granted, and
that is correct behaviour rather than a sandbox defect. The fix is a realization
that carries its own trust store, not an engine that lends the payload the
host's.

**How this is measured.** `crates/giwri-sandbox/tests/network_conformance.rs`
holds the specimens, hermetically and on the loopback interface. A throwaway
certificate authority is minted in the test process, signs a leaf for a name
under RFC 6761's reserved `.test`, and is baked into a fixture realization's own
`/etc/ssl/certs`; the same realization ships the `/etc/nsswitch.conf`,
`/etc/hosts`, and `/etc/resolv.conf` that a name lookup reads.

- `the_generated_name_service_is_the_template_and_never_the_hosts` runs that
  realization with `network` and the default name service. Inside, the three
  name-service files equal the template byte for byte — not the image's, and
  not this host's, whose files are read only to show they differ. The only
  trust store is the image's, holding its one anchor.
- `granted_networking_resolves_a_name_and_validates_tls_from_the_projected_trust_store`
  runs it with `name_service = "realization"`. The payload — built by the same
  `cargo test`, not a checked-in artifact — resolves the name through
  `getaddrinfo(3)` out of the image's own hosts database, connects, loads the
  operating-system trust store the way any TLS client does, and completes a
  verified exchange. With `network` granted it succeeds and reports exactly one
  trust anchor; without it the endpoint is unreachable and the interface list is
  `lo` alone. That the same authority is rejected by *this host's* trust store
  is asserted unconditionally, so a passing granted case cannot be explained by
  ambient trust.
- `an_images_etc_is_its_own_entries_beside_what_giwri_generates` states the
  same composition in process, through the real projection algebra.

This replaces a structural guard that forbade the sandbox crate from naming
any host `/etc` file. That guard encoded the old law, under which GIWRI
supplied no `/etc` at all. Under the restated law the sandbox writes such files
itself, so the guarantee is measured where it holds: in what the payload
reads.

Name resolution in that specimen goes through the realization's hosts database
rather than over a wire, and the file says so rather than implying otherwise.
The claim it measures is that every input to a payload's name resolution comes
from the projected userspace; a resolver of GIWRI's own could not strengthen it,
because `resolv.conf` names a server only on port 53, which an unprivileged test
process cannot bind. A specimen that resolves over a socket it owns waits on the
graduated network grant.

**A store-shaped realization supplies no resolver of its own.** A closure is
store paths at their native absolute locations and carries no `/etc`, while
libc reads `/etc/nsswitch.conf`, `/etc/hosts`, and `/etc/resolv.conf` at
compiled-in absolute paths that no store path can be. Before 2026-12-03 that
meant a network-granted Nix payload could not resolve a name at all (Milestone
2.3 measured it: `getaddrinfo` answered `Temporary failure in name
resolution`). It now resolves through the generated template — localhost and
the two public resolvers — and through nothing of the host's.
`a_store_shaped_realization_supplies_no_ambient_name_resolution` still shows
that a name only the rootfs realization's hosts database holds has no answer
here. The TLS case beside it shows GIWRI's `/etc` for a closure holding exactly
the account and the name-service template, with no trust store.

### Availability is established by launching, and unavailability is refusal

Sandbox availability is a property of the host and its configuration, both stable for an engine session, so it is established **once at engine startup and never mid-Waking**. Discovering unavailability part-way through a Waking would mean either a half-created Waking, which the lifecycle forbids, or a silent downgrade, which the law below forbids.

The probe is a real launch of the real helper, never a feature sniff. A sysctl or an LSM listing is a proxy, and on an Ubuntu-family host the observable failure is three steps downstream of the sysctl that causes it: `unshare(CLONE_NEWUSER)` succeeds, AppArmor transitions the caller into the stock `unprivileged_userns` profile which denies every capability, and the identity-map write then fails with `EPERM`. The probe therefore uses a specification with no payload: every setup step runs and only the payload spawn is skipped, because a sandbox with nothing granted contains no executable to run.

Because every setup step is individually named, classification is a match on the reported locus:

| Reported step | Classification |
| --- | --- |
| `unshare`, `setgroups-deny`, `uid-map`, `gid-map` | `userns_denied` |
| any mount, bind, remount, `pivot-root`, `detach-old-root` | `mount_denied` |
| `secret-facility`, `etc-facility` | `mount_denied` |
| `landlock` | `landlock_unavailable` |
| `protocol-decode` | `helper_protocol_mismatch` |
| the helper binary is missing or not executable | `helper_missing` |

The `runtime-projection` step is deliberately absent from that table, and its absence is the table's scope rather than an omission. Binding a projected entry and remounting it read-only are the ordinary `bind` and `read-only-remount` steps, classified as `mount_denied` like every other mount; `runtime-projection` names only the part that reads the realization's own tree, which is a realization problem rather than a host-capability one. The probe carries no projection — it grants nothing and has no realization to project — so the step cannot arise there, which is why availability never depends on it.

> **Sandbox unavailability is refusal, not degradation.** An engine that cannot establish kernel-enforced isolation must refuse to run Wakings by default, and must never silently fall back to unsandboxed execution.

A refusal at startup is reported as `sandbox_unavailable`, carrying the classified reason, the diagnosis, and the remedy for that reason — never a bare failure. No Waking is created, because a Waking that exists is a Waking that was authorized to launch.

**[Settled 2026-09-03]** The same law governs the helper the engine would reach the kernel through, and it is stated here because a helper is where the law is easiest to lose. A helper file the host will not confine — a symlink, a non-regular file, one not owned by root, or one an unprivileged user could rewrite — cannot carry the boundary a sandboxed Waking claims, and a successful probe of one proves only that it can emit the expected report. **No unconfined helper ever runs a payload on the default path**, whatever its origin. What the origin decides is which fact the operator is told:

- A **packaged** helper failing that inspection is a **tamper indicator**: the packaged path is supposed to be root-owned and unwritable, so something is wrong with the installation. It is refused as `sandbox_helper_unauthenticated`, located at the helper.
- An **override** (`GIWRI_SANDBOX_HELPER`) or **development-layout** helper failing it is not tamper, and is not dressed up as it: no `AppArmor` profile attaches to either path, so this is the ordinary state of a helper outside a package. It is refused as `sandbox_helper_unconfined`, naming the origin, the path, and the inspection's own diagnosis, and located at `--unsandboxed` — the operator's remedy short of installing the package.

The remedy is a *locus*, not a recommendation to run without isolation: an operator who chooses it gets an explicitly selected run whose recorded `SandboxKind::Unsandboxed` is the truth about what happened. That is exactly the property the earlier warn-and-run treatment of these two origins destroyed, by running payloads through an unconfined helper while the durable evidence recorded the kernel-confined kind. The deliberate cost is to the from-source workflow: on a host that will not confine a build-tree helper, a development run now requires the flag.

Unsandboxed execution stays reachable only through a separate, explicitly constructed implementation, selected explicitly — never a default, never inferred from a failed probe, and never reachable by a host that merely happens to be misconfigured. Since Milestone 2.1 it is the **weak, unsandboxed bootstrap Runtime realization**, reached through the same Runtime selection and `RuntimeResolution` machinery as every other Waking rather than through a second execution system; `--unsandboxed` survives as explicitly deprecated migration sugar for selecting it, and operator-facing diagnostics name the realization rather than the flag. Since Milestone 2.2 the flag is additionally confined to what it always honestly selected, though by refusal rather than by routing. The flag chooses the sandbox implementation and nothing else: a Runtime declaring a provider source is still resolved and realized by that provider, exactly as it would be otherwise, and the refusal comes afterwards when `Unsandboxed` is handed the resulting projection. The effect is that the flag can only *run* a Waking whose realization projects nothing — the bootstrap one — and cannot quietly run a hermetic Runtime against the host's own userspace. `DEFERRED.md` carries what removing it waits on. There is deliberately no third, "degraded" sandbox kind: a boundary that sometimes holds is one nobody can reason about, and naming it would invite exactly that. Every Waking records the sandbox kind it ran under, because comparing a sandboxed run against an unsandboxed one is comparing different execution envelopes and the recorded evidence has to say so.

Sandbox kind and realization strength are independent facts, and a Waking records both. Milestone 2.1 shipped one weak value of the second alongside both values of the first: with only the bootstrap provider behind the realization boundary, a **sandboxed** Waking was strongly confined and weakly realized — the isolation genuinely enforced, the userspace inside it still ambient host filesystem rather than something GIWRI obtained. That was a truthful pairing rather than a degraded sandbox; nothing about it weakened the confinement contract, and the weakness was exclusively in what the payload was confined *around*.

Milestone 2.2 replaced the provider without moving the seam, so both values of both facts now exist and a reader must not collapse them. A Runtime declaring an OCI source resolves to a **strong** realization, and a sandboxed Waking against one is strongly confined *and* strongly realized — the first composition GIWRI may describe as hermetic. A Runtime declaring no source still means the weak bootstrap realization, and the pairing above still describes it exactly. Which of the two a given attempt had is read off the Waking rather than assumed from the milestone. See [`runtime-environment-and-secret-semantics.md`](runtime-environment-and-secret-semantics.md) §6.1.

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
| **macOS** | **Not implemented.** The intended strategy is a managed Linux VM with the same sandboxing inside it (see below); no macOS support exists today. |
| **Containers (Docker/Podman)** | GIWRI running inside a container can still create nested user namespaces if the outer container permits it (`--privileged` or `--security-opt seccomp=unconfined` or configured user-namespace support). Document the required outer-container configuration. |

### macOS: managed Linux VM with native sandboxing — *proposed, not implemented*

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

## Optional hardening, not part of the V1 contract

Everything in this section was considered during mechanism selection and deliberately left out. The distinction that matters: **nothing in the frozen behaviour depends on any of it.** Each would raise the cost of a hypothetical escape from a boundary that already holds; none is load-bearing for the execution-view, effect-authority, or storage-integrity guarantees. Each has a `DEFERRED.md` entry carrying its open design questions.

| Hardening | Status | What it would add, and what it waits on |
| --- | --- | --- |
| **Seccomp BPF allowlists** | Not implemented. No filter is installed. | Syscall allowlisting narrows the kernel attack surface a payload can reach. The posture is settled — deny by default, allowlist determined empirically — and the policy is not; landing a set nobody has measured against real Ritual workloads would be adding untested policy. Any seccomp crate must additionally be read at its pinned version to confirm its surface is safe-only, on the standard S11 applied to `nix` and `landlock`: the workspace-wide `unsafe_code = "forbid"` must survive. |
| **cgroup v2 accounting** | Not implemented. | A stronger enforcement/accounting backend for `EffectiveResourceCeilings` in [`waking-resource-ceiling-semantics.md`](waking-resource-ceiling-semantics.md): potentially more truthful whole-Waking CPU, memory, PID/task, and I/O limits than `setrlimit` can express, plus observations a `WakingResult` could record. It does **not** define a second resource ontology. It waits on a deployment story: cgroup v2 delegation is a systemd-scope-versus-direct-cgroupfs question the engine has no answer to yet. The prior obligation is smaller and closer: truth-test and populate the baseline ceilings that already exist. |
| **Graduated network grant** | Deny half implemented exactly; grant half coarse. | The declared extent of granted network authority, enforced rather than assumed, and recorded as part of the effective execution envelope. `slirp4netns` or `pasta` on a `tuntap` device inside the namespace is the likely mechanism, since it needs no privilege; the alternatives are a `veth` pair into a filtered bridge, which needs host-side privilege, and socket-level filtering once seccomp exists. |
| **macOS managed VM** | Not implemented. | One sandbox implementation on both platforms, at the cost of a VM lifecycle and a virtio-fs handoff. There is no macOS support at all today. |
| **Per-binary AppArmor profile** | Not implemented; the host restriction it addresses is diagnosed. | Confinement that lets an Ubuntu-family host run Wakings without the host-wide sysctl relaxation. Loading a profile needs root on a real host, which neither the spike nor the implementation had, and shipping an unvalidated profile as though it were tested would be worse than shipping none. |
| **GPU/accelerator device passthrough** | Not implemented. | Bind-mounting specific device nodes into the sandbox for a GPU-capable node type. Fine-grained accelerator partitioning is a separate hardware-specific problem. |
| **Linux read-only-projection execution views** | Not implemented. | The optimization in [`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md) §16, which would let large immutable trees be shared without copying. The current mechanism reflinks or copies, and enforces the read-only half here at the sandbox boundary. |

---

## Relationship to existing architecture

This document specifies the **mechanism** for contracts established elsewhere:

- **Execution views** ([`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md) §4–5): materialization produces ordinary files in a private directory. This document says that directory is inside a mount namespace, not merely a temporary directory on the host filesystem.
- **Waking lifecycle** ([`control-execution-semantics.md`](control-execution-semantics.md)): the sandbox is prepared after input materialization and before user-process spawn. Sandbox preparation failure is an infrastructure failure, not a half-created Waking.
- **Effect authority** ([`effect-authority-semantics.md`](effect-authority-semantics.md), [`effect-ambiguity-and-retry-semantics.md`](effect-ambiguity-and-retry-semantics.md), [`waking-host-filesystem-boundary.md`](waking-host-filesystem-boundary.md)): Waking effects are a separate semantic authority dimension, not filesystem bindings. Network authority is enforced here through the network namespace; future typed device/socket/channel adapters own their specific delivery mechanisms. Persistent external filesystem mutation crosses the engine-side Capture/Publish boundary. A future direct-host-filesystem capability requires its own explicit authority and sandbox design.
- **Fault locus** ([`control-execution-semantics.md`](control-execution-semantics.md) §"Effective Waking fault locus"): the sandbox contract is part of the effective execution envelope. Filesystem bindings, network permissions, and resource ceilings participate in the fault locus.
- **Storage integrity** ([`storage-validation-and-verification.md`](storage-validation-and-verification.md)): user processes cannot reach engine-private CAS, authority store, or definition-history namespaces. The sandbox is the enforcement boundary that makes storage-integrity assumptions hold without trusting user code.

---

## Explicit non-goals

- **GPU/accelerator isolation.** Device partitioning requires hardware-specific mechanisms beyond namespace isolation. A GPU-capable node type would bind-mount specific device nodes into the sandbox, but fine-grained GPU scheduling is out of scope.
- **Remote execution.** Sandboxing a process on a remote host requires a deployment and orchestration layer that does not yet exist.
- **Language-level sandboxing.** GIWRI runs arbitrary shell commands and binaries. The isolation boundary is the OS process, not a language VM.
- **macOS-native isolation.** No current macOS API provides equivalent namespace isolation. The managed-VM strategy avoids platform-specific sandbox code; Seatbelt/App Sandbox profiles are not maintained.
- **Exact seccomp allowlists.** Seccomp is optional hardening rather than part of the contract, and the specific syscall set will be determined empirically if and when it is adopted. This document establishes the posture, never the policy.
- **Container image management.** GIWRI does not run OCI container images, and Milestone 2.2 did not change that. A Runtime provider may *supply* a root filesystem obtained from an image, which this document's projection mechanics then bind read-only beneath an engine-constructed root — but no container is launched, no runtime spec is honoured, no image `Entrypoint`, `Cmd`, `Volumes`, `WorkingDir`, or `User` is adopted, and no container lifecycle, restart policy, or container networking enters GIWRI semantics. The sandbox still isolates a single process invocation against an engine-constructed execution view, not a packaged application. Acquiring and identifying that userspace belongs to [`runtime-environment-and-secret-semantics.md`](runtime-environment-and-secret-semantics.md) §4.2, not here; this document's interest ends at what a resolved realization states it projects.
