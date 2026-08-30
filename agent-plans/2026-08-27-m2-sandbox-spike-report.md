# Plan: M2 Sandbox Mechanism Spike (S11) — Evidence and Recommendation

**Date:** 2026-08-27
**Status:** Complete
**Scope:** Bounded mechanism spike answering whether the M2 Waking isolation contract can be satisfied on Linux with zero `unsafe` Rust in any GIWRI crate, preserving workspace-wide `unsafe_code = "forbid"`. Evaluates a re-exec sandbox composition — engine spawns a dedicated `giwri-sandbox-helper` binary via ordinary `std::process::Command`, and the helper builds the sandbox entirely in safe code — against the ten pass criteria defined for S11. Produces a go/no-go recommendation, the dependency set for S12, and host-configuration requirements.

**Consumes:** `docs/execution-sandbox-isolation.md` (draft stance), `docs/storage-and-execution-view-semantics.md` §4–6, `docs/control-execution-semantics.md` § "Minimal Waking lifecycle and crash-consistency boundaries", workspace root `Cargo.toml`.
**Unblocks:** S12 (real sandbox implementation in a GIWRI crate), and the `sandbox_unavailable` classification path in the Waking lifecycle.
**Does not implement:** any workspace crate change. The prototype lives in an untracked `spike/` directory, is not a workspace member, and is never merged. Seccomp allowlists, cgroup v2 accounting, macOS/VM strategy, and GPU passthrough remain out of scope.

---

## 1. Recommendation

> **Conditional GO on the re-exec composition.** The evidence splits three ways and the recommendation is only as strong as each part: criterion 1 (no `unsafe`) **passed natively**; criterion 2 (unprivileged operation) **failed on this host as configured** — Ubuntu's `apparmor_restrict_unprivileged_userns=1` denies the user-namespace creation the whole composition rests on (§3); and criteria 3–10 **passed as mechanism evidence in a privileged container** (§2, §5), which was used precisely because the host could not exercise the intended unprivileged path. The proposed AppArmor-profile remedy (§4.2) is a **design hypothesis S12 must validate**, not a measured result. The mechanism is therefore validated; unprivileged operation on a stock Ubuntu host is not, and S12 must not cite this report as if it were. No `unsafe` block appears anywhere in the prototype's GIWRI-authored code, and this is enforced by the compiler rather than asserted by inspection: every crate root carries `#![forbid(unsafe_code)]` and the package carries `[lints.rust] unsafe_code = "forbid"`, mirroring the workspace. The prototype compiles and runs. **No per-crate `unsafe` exception is needed, and `unsafe_code = "forbid"` can stay workspace-wide.**

The draft doc's proposed mechanism — `clone(2)` plus `pre_exec` composition — should be **replaced** in `docs/execution-sandbox-isolation.md`. Both of its load-bearing primitives are `unsafe` in Rust (`nix::unistd::fork` is `pub unsafe fn`; `std::os::unix::process::CommandExt::pre_exec` is `unsafe fn`), and neither is necessary. The re-exec composition reaches the same isolation contract through safe wrappers only.

The key insight held up under measurement: `unshare(CLONE_NEWPID)` affects *subsequently created children*, not the caller. An ordinary `Command::spawn` after the unshare therefore yields PID 1 of the new PID namespace with no `fork` and no `pre_exec` anywhere.

One structural correction to the S11 brief emerged from the evidence: the composition needs **two** helper stages, not one. See §6.1.

---

## 2. Validation environment — and what is native vs container evidence

This matters, so it is stated before any results.

| | Environment | What it proves |
| --- | --- | --- |
| **Native (host)** | Ubuntu 24.04.4 LTS, kernel 6.8.0-138-generic, x86_64, uid 1000 (`sonic`), AppArmor enforcing, `/sys/kernel/security/lsm` = `lockdown,capability,landlock,yama,apparmor` | **Criterion 1** (no `unsafe`; compile-enforced) and **criterion 2** (unprivileged availability — see §3). Criterion 1 is a property of the source and toolchain, not of the runtime host. |
| **Container** | `docker run --rm --privileged --security-opt systempaths=unconfined -v <spike>/target/release:/giwri-bin:ro ubuntu:24.04 /giwri-bin/harness`, Docker 29.7.2, same kernel | **Criteria 3–10.** Mechanism evidence only. |

> **Criteria 3 through 10 were measured in a container, not natively on this host.** Do not read them as host evidence. The reason is criterion 2: this host's AppArmor configuration currently prevents an unprivileged process from obtaining capabilities in a user namespace at all, so the mechanism cannot be exercised natively here until the host is configured (§4). The container run is privileged specifically to work around that host restriction; the *code path* exercised is identical, and the id-map written is the same single-id self-map idiom the unprivileged path uses.

The container required two non-default settings, both artifacts of Docker rather than of the composition:

- `--security-opt seccomp=unconfined` (implied by `--privileged`): Docker's default seccomp profile blocks `mount`, `umount2`, and `pivot_root`. A GIWRI engine on a bare host has no such filter.
- `--security-opt systempaths=unconfined`: Docker masks several `/proc` submounts. Not ultimately the cause of the `mount_proc` failure (see §6.2), but removed to eliminate it as a variable.

The binaries were built natively on the host (Ubuntu 24.04, glibc 2.39) and bind-mounted read-only into a matching `ubuntu:24.04` container, so the tested artifact is the host-built artifact.

---

## 3. Criterion 2 — unprivileged operation on this host: **FAILS as configured**

This is the single significant negative finding, and it is a host-configuration fact, not a defect in the composition.

`unshare -Ur /bin/echo ok` fails on this host today, as uid 1000, outside any tool sandbox:

```text
$ unshare -Ur /bin/echo OK
unshare: write failed /proc/self/uid_map: Operation not permitted
```

The precise mechanism, from the kernel audit log:

```text
apparmor="AUDIT"  operation="userns_create" class="namespace"
    info="Userns create - transitioning profile" profile="unconfined"
    comm="unshare" requested="userns_create" target="unprivileged_userns"
apparmor="DENIED" operation="capable" class="cap"
    profile="unprivileged_userns" comm="unshare"
    capability=21 capname="sys_admin"
```

So, stated exactly:

1. `kernel.apparmor_restrict_unprivileged_userns = 1` (Ubuntu 24.04 default).
2. `unshare(CLONE_NEWUSER)` itself **succeeds** — the call does not fail.
3. AppArmor transitions the calling process into the stock `unprivileged_userns` profile, whose first rule is `audit deny capability`.
4. The process therefore holds **no capabilities** in the namespace it just created. Writing `/proc/self/uid_map` fails with `EPERM`, and `mount`/`pivot_root` would fail for the same reason.

`bwrap` works on this host only because Ubuntu ships `/etc/apparmor.d/bwrap-userns-restrict`, a profile attached to `/usr/bin/bwrap` containing `allow capability` and `allow userns`. It is not a kernel difference; it is a policy exemption granted to one binary by path.

Verified corollary — the exemption is deliberately **non-transitive**. Running an unprivileged, `--cap-drop=ALL`, uid-1000 container under that profile:

```text
$ docker run --security-opt apparmor=bwrap --cap-drop=ALL --user 1000:1000 ... unshare -Ur /bin/echo
UNPRIV-with-profile OK                      # PID 1, profile "bwrap"

$ ... sh -c 'unshare -Ur /bin/echo OK'      # one exec deeper
unshare: write failed /proc/self/uid_map: Operation not permitted
                                            # profile is now "bwrap//&unpriv_bwrap"
```

The profile's own comment states the intent: *"bwrap is allowed access to user namespaces and capabilities within the user namespace, but its children do not have capabilities, blocking bwrap from being able to be used to arbitrarily by-pass the user namespace restrictions."* It implements this with `allow pix /** -> &unpriv_bwrap`, stacking children into a capability-stripped subprofile.

**This directly constrains the S12 AppArmor profile** and is the sharpest design consequence of the whole spike — see §4.2 and §6.1.

---

## 4. Host-configuration requirements

Two remedies. The second is the real answer for Ubuntu-family hosts.

### 4.1 Remedy A — relax the sysctl (development and CI convenience)

```sh
sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0     # reversible, not persistent
# persist:
echo 'kernel.apparmor_restrict_unprivileged_userns=0' | sudo tee /etc/sysctl.d/60-giwri-userns.conf
```

Simple, and appropriate for a CI runner image. It is a **host-wide** security relaxation affecting every process on the machine, so it is the wrong default to ask of a developer workstation or a shared build host.

### 4.2 Remedy B — ship a GIWRI AppArmor profile (recommended for distribution)

Mirror what Ubuntu does for `bwrap`, but attached to the GIWRI helper and — critically — **not** stacking-restricted against itself, because the composition re-execs the same binary.

Sketch, `/etc/apparmor.d/giwri-sandbox-helper`:

```text
# Grants the GIWRI Waking sandbox helper the capabilities it needs *inside*
# the user namespace it creates. Modeled on Ubuntu's bwrap-userns-restrict.
abi <abi/4.0>,
include <tunables/global>

profile giwri-sandbox-helper /usr/lib/giwri/giwri-sandbox-helper
        flags=(attach_disconnected) {
  allow capability,
  allow userns,
  allow mount,
  allow umount,
  allow pivot_root,
  allow file rwlkm /{**,},
  allow network,
  allow unix,
  allow signal,

  # The helper re-execs ITSELF for stage 2. That exec must INHERIT this
  # profile, not stack into a capability-stripped subprofile, or stage 2
  # loses CAP_SYS_ADMIN in the user namespace stage 1 created and every
  # mount fails. This is the one place a bwrap-style
  #   allow pix /** -> &stripped
  # rule would silently break the composition.
  allow ix /usr/lib/giwri/giwri-sandbox-helper,

  # Payload code is confined by mount topology, Landlock, and (later)
  # seccomp — not by AppArmor. Stack it into a stripped subprofile so the
  # helper cannot be used as a general userns-restriction bypass.
  allow pix /** -> &giwri_payload,

  include if exists <local/giwri-sandbox-helper>
}

profile giwri_payload flags=(attach_disconnected) {
  audit deny capability,
  audit deny change_profile,
  allow userns,
  allow network,
  allow signal,
  allow unix,
  allow file rwlkm /**,
  allow pix /** -> &giwri_payload,
}
```

This must be validated in S12 — it was **not** tested here, because loading an AppArmor profile requires root on the host and the user was away. It is a design sketch derived from measured behavior of the stock `bwrap` profile, not measured evidence. Treat validating it as an explicit S12 task.

Also note: the helper must be installed at a **fixed, non-user-writable path**, since AppArmor attaches profiles by executable path. A helper resolved out of `~/.cargo/bin` or a build directory cannot be confined this way. That is a packaging constraint S12 inherits.

### 4.3 Other hosts

| Host | Status |
| --- | --- |
| Non-AppArmor Linux (Fedora/SELinux, Arch, Debian without the Ubuntu patch) | Unprivileged userns generally available; no profile needed. Verify `/proc/sys/user/max_user_namespaces > 0`. |
| Ubuntu 24.04+ | Requires remedy A or B. |
| Docker/Podman | Outer runtime must permit nested userns and not seccomp-block `mount`/`pivot_root`/`umount2`. Document required flags; do not assume. |
| WSL2 | Real kernel, expected to work; unverified here. |

---

## 5. Per-criterion evidence

Commands are as in §2. Output is summarized; the shape of each result is reproduced verbatim where it is the evidence.

### Criterion 1 — no `unsafe` in GIWRI-authored code: **PASS** (native)

Enforced, not asserted. Every crate root carries `#![forbid(unsafe_code)]`; `spike/Cargo.toml` carries `[lints.rust] unsafe_code = "forbid"`. The crate compiles:

```text
$ grep -rn "unsafe" spike/src/
spike/src/lib.rs:4:#![forbid(unsafe_code)]
spike/src/bin/helper.rs:12:#![forbid(unsafe_code)]
spike/src/bin/harness.rs:3:#![forbid(unsafe_code)]
spike/src/bin/probe.rs:2:#![forbid(unsafe_code)]
        (plus one doc comment; no `unsafe` blocks)

$ cargo build --release
    Finished `release` profile [optimized] target(s)
```

Every API the composition depends on was confirmed to be a safe `pub fn` at the pinned version, by reading `nix-0.31.3` source rather than trusting documentation:

| API | Declaration in `nix` 0.31.3 |
| --- | --- |
| `sched::unshare` | `pub fn unshare(flags: CloneFlags) -> Result<()>` |
| `mount::mount` | `pub fn mount<...>` |
| `mount::umount2` | `pub fn umount2<P>(target, flags) -> Result<()>` |
| `unistd::pivot_root` | `pub fn pivot_root<P1, P2>(...)` |
| `unistd::chdir` | `pub fn chdir<P>(path) -> Result<()>` |
| `unistd::sethostname` | `pub fn sethostname<S>(name) -> Result<()>` |
| `unistd::getuid` / `getgid` | `pub fn getuid() -> Uid` / `pub fn getgid() -> Gid` |
| `sys::prctl::set_pdeathsig` | `pub fn set_pdeathsig<T>(signal: T) -> Result<()>` |
| `sys::resource::setrlimit` | `pub fn setrlimit(...)` |
| `sys::signal::kill` | `pub fn kill<T>(pid, signal) -> Result<()>` |
| `sys::wait::waitpid` | `pub fn waitpid<P>(...)` |
| **`unistd::fork`** | **`pub unsafe fn fork() -> Result<ForkResult>`** — the one the composition avoids |

id-map writing, `setgroups` denial, and directory creation are ordinary `std::fs`. The `landlock` 0.4.7 builder API (`Ruleset` → `create` → `add_rule` → `restrict_self`) is entirely safe, and `restrict_self()` sets `PR_SET_NO_NEW_PRIVS` internally.

### Criterion 3 — child sees only its execution view: **PASS** (container)

Payload `ls -a /` inside the sandbox versus the engine-side root:

```text
sandbox root_entries = bin,dev,giwri,in,lib,lib64,out,proc,sbin,tmp,usr
engine   root        = .dockerenv,bin,boot,dev,etc,giwri-bin,home,lib,lib64,
                       media,mnt,opt,proc,root,run,sbin,srv,sys,tmp,usr,var
```

`etc`, `home`, `root`, `var`, `boot`, `sys`, `run`, `opt`, `srv`, `media`, `mnt` are absent. Notably `/giwri-bin` — the stand-in for engine-private storage, and the directory the helper binary itself lives in — is **absent from the payload's mount namespace**, while the single authorized file from it appears at `/giwri/probe`. That is the `.giwri`-engine-directory case the criterion asks about.

Supporting facts from the same run: `pid=2`, `uts_nodename=giwri-waking` (UTS namespace confirmed), and `/proc/self/mounts` lists exactly the constructed tree — tmpfs root, the declared binds, private `/tmp`, minimal `/dev` (`null`, `zero`, `urandom`, `random`, `full`), and `proc`.

### Criterion 4 — scope enforcement: **PASS** (container)

Run twice, with and without Landlock, which turns out to be the most informative result in the spike:

```text
[landlock: true]  mount topology + Landlock ruleset
  writable scope              /out/result.txt   -> OK
  read-only scope             /in/input.txt     -> DENIED-ON-OPEN (read-only filesystem)
  read-only scope (new file)  /in/sneak.txt     -> DENIED-ON-OPEN (read-only filesystem)
  undeclared: sandbox root    /escape.txt       -> DENIED-ON-OPEN (permission denied)
  undeclared: private /tmp    /tmp/scratch.txt  -> OK        (declared scratch; intended)
  undeclared: /usr            /usr/escape.txt   -> DENIED-ON-OPEN (read-only filesystem)
  undeclared: /etc            /etc/escape.txt   -> DENIED-ON-OPEN (entity not found)

[landlock: false] mount topology ALONE
  undeclared: sandbox root    /escape.txt       -> OK        <-- writable!
  (all other rows identical)
```

Engine-side confirmation that the writable scope actually landed outside the sandbox: `Ok("giwri-spike\n")` read back from the host-side output directory.

**Landlock is load-bearing, not decoration.** Mount topology alone leaves the sandbox's own tmpfs root writable — a payload could scribble anywhere in the pivot root that is not covered by a read-only bind. The Landlock ruleset (read-only on `/`, read-write only on declared writable scopes plus `/tmp` and `/dev`) closes it. S12 must not treat Landlock as optional defense-in-depth.

Note the two distinct denial *kinds* are themselves useful: `read-only filesystem` means the mount layer refused; `permission denied` means Landlock refused. That distinction is worth surfacing in retained failure evidence.

### Criterion 5 — network denied by default, reachable when granted: **PASS** (container)

```text
[network: false]                      [network: true]
  interfaces: lo                        interfaces: lo, eth0
  connect 1.1.1.1:80 = DENIED           connect 1.1.1.1:80 = REACHED
      (network unreachable)             connect 127.0.0.1:22 = DENIED
  connect 127.0.0.1:22 = DENIED             (connection refused)
      (network unreachable)
```

Denied-by-default is the empty network namespace from `CLONE_NEWNET`: `lo` exists but is down, so even loopback is unreachable, and the error is `ENETUNREACH` rather than a timeout — the failure is immediate and unambiguous.

**Caveat on the grant path, stated plainly:** the spike implements "granted" as *not unsharing `CLONE_NEWNET`*, i.e. the payload keeps the engine's own network namespace. That is a coarse all-or-nothing grant and is **not** what `docs/execution-sandbox-isolation.md` promises ("only to the extent declared"). A real graduated grant needs one of: a `veth` pair into a bridge with filtering (requires privilege on the host side of the pair, so likely a small privileged engine-side step or a pre-provisioned bridge), a userspace network stack such as slirp4netns/pasta attached to a `tuntap` device inside the namespace (no privilege required, and the usual choice for unprivileged sandboxes), or a socket-level filter once seccomp lands. S12 should treat "declared network extent" as a separate design item; the spike validates the *deny* half of the contract only.

### Criterion 6 — concurrent sandboxes are mutually invisible: **PASS** (container)

Two helpers launched concurrently from separate threads. Both report identically:

```text
[sandbox A]                           [sandbox B]
  self_pid = 2                          self_pid = 2
  visible_pids = [1, 2]                 visible_pids = [1, 2]
  pid 1 = helper (stage 2 init)         pid 1 = helper
  pid 2 = probe                         pid 2 = probe
  pid 3/100/1000/5000 not visible       pid 3/100/1000/5000 not visible
  signalable_pids_in_1..=8192 = [1, 2]  signalable_pids_in_1..=8192 = [1, 2]
```

Both payloads believe they are PID 2 simultaneously, which is only possible in distinct PID namespaces. The signalling sweep is exhaustive rather than sampled: each payload attempted `kill(pid, 0)` for every pid in `1..=8192` and could address exactly two processes — its own namespace's init and itself. Neither sibling, nor the engine, nor any host process is reachable.

### Criterion 7 — die-with-parent: **PASS** (container)

The payload spawns a grandchild that appends a heartbeat line every 100 ms to a file in the writable scope, then sleeps. The engine samples the file, `SIGKILL`s the helper, and samples again.

```text
beats t=0.6s : grandchild=6
beats t=1.2s : grandchild=12     <- rising, so the namespace is live
killing helper pid 66 with SIGKILL
beats after  : grandchild=12
beats +1s    : grandchild=12
VERDICT: payload STOPPED  grandchild STOPPED
```

Heartbeats stop dead at the kill and never resume. The grandchild is the important part: it proves the collapse reaches the whole namespace, not just the direct payload. The chain is `SIGKILL` helper stage 1 → stage 2's `PR_SET_PDEATHSIG(SIGKILL)` fires → stage 2 is PID 1 of the PID namespace, so the kernel `SIGKILL`s every remaining process in it.

### Criterion 8 — wall-clock timeout, distinguishable: **PASS** (container)

800 ms ceiling on a payload that spawns a heartbeating grandchild and then sleeps for an hour:

```text
helper wall time: 812.01ms
outcome: Timeout { limit_ms: 800 }
beats at helper exit: grandchild=8
beats 1.2s later    : grandchild=8
VERDICT: whole namespace TERMINATED
```

12 ms of overshoot on an 800 ms ceiling. The terminal fact is `Timeout { limit_ms }` — a distinct variant, not a `UserSignalled { signal: 9 }` that an analyst would have to guess at. The kill is `kill(-1, SIGKILL)` issued from PID 1 *inside* the namespace, which reaches every process there including anything the payload double-forked away, and cannot reach anything outside it.

### Criterion 9 — setup failure vs payload failure: **PASS** (container)

Three failures that a naive implementation would collapse into "non-zero exit" stay distinct:

```text
unmountable input scope   -> SandboxSetupFailed { stage: "stage2",
                                 step: "stat_bind_source",
                                 detail: "No such file or directory (os error 2)" }
payload image absent      -> UserSpawnFailed { detail: "No such file or directory (os error 2)" }
payload exits 3           -> UserExited { code: 3 }
```

Every setup step is individually named, so the failure locus is recorded rather than inferred — `unshare`, `uid_map`, `mount_root_tmpfs`, `bind`, `remount_ro`, `mount_proc`, `pivot_root`, `landlock_restrict`, and so on. During development this paid for itself immediately: the two real failures encountered were reported as `stage1/unshare/EPERM` and `stage2/mount_proc/EPERM`, which is what made §3 and §6.2 diagnosable at all.

This maps cleanly onto the frozen lifecycle law in `docs/control-execution-semantics.md`: `SandboxSetupFailed` is a pre-authorization staging failure — *"Failure in those pre-launch engine/staging steps is not a half-created Waking"* — and must be recorded before the Waking exists. `UserSpawnFailed`, `UserExited`, `UserSignalled`, and `Timeout` are all `WakingResult` classes. The boundary between the two groups is exactly the boundary the lifecycle already draws.

### Criterion 10 — per-child overhead: **PASS, informational** (container)

Median of 20 launches each, payload is an immediate `exit(0)`:

| Measurement | Median | Min | Max |
| --- | --- | --- | --- |
| Unsandboxed direct spawn (baseline) | **2.04 ms** | 1.69 ms | 2.88 ms |
| Sandboxed, with Landlock | **9.58 ms** | 8.90 ms | 11.44 ms |
| Sandboxed, without Landlock | 9.49 ms | 8.42 ms | 31.69 ms |
| Stage 2 internal setup only (unshare→mounts→pivot→Landlock→rlimits) | **1.33 ms** | — | — |

Reading it: **≈7.5 ms of added latency per Waking.** The decomposition matters more than the total. Only ~1.33 ms is namespace and mount work; the composition adds two extra process spawns (stage 1 and stage 2) beyond the payload, and at ~2 ms per spawn in this environment that accounts for ~4 ms of the ~7.5 ms. **Landlock costs nothing measurable** — 9.58 ms vs 9.49 ms is inside the noise, and the max column shows the noise is larger than the difference.

Caveats: measured in a container on overlayfs, which inflates both `exec` and mount costs; the host figure should be lower. The `31.69 ms` outlier is scheduler noise on a busy machine. This is an informational number for S12 budgeting, not a benchmark.

---

## 6. Findings that change the S12 design

### 6.1 The helper needs two stages, not one

The S11 brief describes a single helper whose `main()` unshares and then spawns the user command. That does not work, for two independent reasons discovered during the spike:

1. **`/proc` must be mounted from inside the new PID namespace.** After `unshare(CLONE_NEWPID)`, the caller is *not* in the new namespace — only its subsequent children are. A single-stage helper is therefore in the old PID namespace and cannot mount a procfs reflecting the new one.

2. **Die-with-parent needs an init inside the namespace.** If the user command is spawned directly as PID 1 of the new PID namespace, killing the helper does not kill it: the kernel collapses a PID namespace when its PID 1 exits, and the helper is outside. There is no safe way to set `PR_SET_PDEATHSIG` in the child without `pre_exec`.

The two-stage re-exec solves both at once, and does so *because* re-exec is already the technique in play:

```text
engine
  |  Command::spawn (ordinary)
  v
stage 1  (helper)
  |    set PR_SET_PDEATHSIG(SIGKILL)          -> dies with engine
  |    unshare(NEWUSER|NEWNS|NEWPID|NEWIPC|NEWUTS[|NEWNET])
  |    write setgroups=deny, uid_map, gid_map  -> ordinary std::fs
  |  Command::spawn(current_exe(), "stage2")   -> becomes PID 1 of the new PID ns
  v
stage 2  (helper, PID 1 of the new PID namespace)
  |    set PR_SET_PDEATHSIG(SIGKILL)          -> dies with stage 1; as PID 1,
  |                                              its death collapses the whole ns
  |    mount --make-rprivate /
  |    tmpfs root; binds (ro remounted MS_RDONLY); tmpfs /tmp; minimal /dev
  |    mount -t proc  <- BEFORE pivot_root (see 6.2)
  |    pivot_root; umount2(MNT_DETACH) old root
  |    Landlock ruleset; setrlimit; sethostname
  |  Command::spawn(user argv)                 -> the payload, PID 2
  v
payload
```

Note that stage 2 doubles as the namespace's init: it reaps orphans reparented onto it, and it is the process from which the timeout `kill(-1, SIGKILL)` is issued. Both of those are things a namespace needs an init for and neither requires `unsafe`.

The AppArmor consequence from §3 lands precisely here: **stage 1 re-execs the same binary path**, so a profile that stacks children into a capability-stripped subprofile (as Ubuntu's `bwrap` profile deliberately does) breaks stage 2 at its first `mount`. The profile must grant `ix` on the helper's own path while still stripping the payload. This is the least obvious requirement in the whole report and the easiest to get wrong.

### 6.2 `/proc` must be mounted before `pivot_root`

Mounting procfs *after* pivoting fails with `EPERM`, which cost real time to diagnose and will cost S12 the same time if not recorded. The kernel's `mount_too_revealing()` check refuses a fresh procfs mount when the caller's mount namespace is owned by a non-initial user namespace **and** no fully-visible procfs is already present in that namespace. Detaching the old root removes the only visible procfs, so the subsequent mount is refused.

Mounting into `<newroot>/proc` while the outer `/proc` is still visible satisfies the check. The mount still reflects the new PID namespace, because the mounting process is already inside it — verified: the payload sees exactly `[1, 2]`.

The same constraint applies to `sysfs` and is worth remembering if S12 ever binds one.

### 6.3 Read-only binds need an explicit remount

A bind mount does not inherit read-only from the flags of the original `mount` call. `MS_BIND` first, then a second `MS_BIND | MS_REMOUNT | MS_RDONLY` on the same target. Omitting the second call yields a silently writable "read-only" input scope — a correctness hole that no test would catch unless it specifically tries to write to a read-only scope. Criterion 4 does exactly that; S12's test suite must keep that test.

### 6.4 Landlock is required, not optional

Per §5 criterion 4: mount topology alone leaves the sandbox's own tmpfs root writable. Landlock costs nothing measurable. Both facts point the same way — treat `landlock` as a hard dependency of the isolation contract, and treat a kernel without Landlock as a degraded configuration to be classified (§7), not silently accepted.

### 6.5 The network grant is unsolved

See §5 criterion 5. Deny-by-default is done and solid. Graduated grant is a separate S12 design item; `slirp4netns`/`pasta` is the likely answer for an unprivileged engine.

---

## 7. The `sandbox_unavailable` classification path

The spike makes this concrete, and §3 makes it necessary — this is not a hypothetical branch.

**Probe at engine startup, once, not mid-Waking.** Sandbox availability is a property of the host and its configuration, both of which are stable for an engine session. Discovering unavailability during a Waking would mean either a half-created Waking or a silent downgrade, and the lifecycle in `docs/control-execution-semantics.md` forbids the first while §7's law below forbids the second. Probing at startup also lets the engine refuse work cleanly rather than accept a graph it cannot execute.

**The probe should be the real thing, not a feature sniff.** Reading `/proc/sys/kernel/apparmor_restrict_unprivileged_userns` would have been misleading here: the sysctl is a proxy, and the observable failure was three steps downstream of it. The probe is a full helper launch — spawn `giwri-sandbox-helper` with a trivial spec (empty bind set, `/bin/true` or an internal no-op payload) and require `UserExited { code: 0 }`. Anything else classifies the host. Cost is one launch (~10 ms measured) per engine session, which is free.

That probe reuses the exact code path a Waking uses, which is the same DRY principle `CLAUDE.md` requires for storage verification: availability should be established by exercising the trusted primitive, not by a parallel reimplementation of what the primitive needs.

The probe's structured failure already carries the locus, so classification is a match on the reported step:

| Probe result | Classification | Operator remedy |
| --- | --- | --- |
| `UserExited { code: 0 }` | available | — |
| `SandboxSetupFailed { step: "unshare" \| "uid_map" \| "setgroups_deny" }` | `sandbox_unavailable { reason: userns_denied }` | §4 remedy A or B |
| `SandboxSetupFailed { step: "mount_*" \| "pivot_root" }` | `sandbox_unavailable { reason: mount_denied }` | outer container seccomp/privilege |
| `SandboxSetupFailed { step: "landlock_*" }` | `sandbox_unavailable { reason: landlock_unavailable }` | kernel < 5.13, or Landlock absent from the LSM list |
| helper binary missing or not executable | `sandbox_unavailable { reason: helper_missing }` | installation |

**The governing law, and the one that must not be quietly softened:**

> **Sandbox unavailability is refusal, not degradation.** An engine that cannot establish kernel-enforced isolation must refuse to run Wakings by default, and must never silently fall back to unsandboxed execution.

Unsandboxed execution stays reachable only through an explicit, per-invocation operator opt-in — never a default, never inferred from a failed probe. This is the mechanism realization of the existing stance in `docs/execution-sandbox-isolation.md`: *"Sandbox-less execution is a development convenience, not a supported deployment mode."*

When the opt-in is used, every affected Waking must record that it ran unsandboxed, and that fact must be part of the effective fault locus. Comparing a sandboxed run against an unsandboxed one is comparing different execution envelopes, and the recorded evidence has to say so or the comparability contract is quietly broken. The `sandbox_unavailable` classification is itself a recordable engine-level fact with the probe's `reason` preserved — it is diagnosis, not just an error string.

---

## 8. Dependency set for S12

Pin these exactly. Both were built and run.

```toml
[dependencies]
nix = { version = "0.31.3", features = [
    "sched",      # unshare, CloneFlags
    "mount",      # mount, umount2, MsFlags, MntFlags, pivot_root
    "process",    # sys::prctl::set_pdeathsig, sys::wait::waitpid
    "resource",   # setrlimit, Resource
    "signal",     # kill, Signal
    "user",       # getuid, getgid
    "hostname",   # sethostname
    "fs",         # chdir and path helpers
] }
landlock = "0.4.7"
```

`nix` 0.31.3 resolves `libc` 0.2.189, `cfg-if`, `bitflags` 2.x, `cfg_aliases`. `landlock` 0.4.7 adds `enumflags2` 0.7.12 and `thiserror` 2.0.20. Total new transitive footprint at the time of the spike: 22 packages including build-time proc-macro crates. Both crates build clean on the workspace toolchain (Rust 1.98.0, edition 2024) with `unsafe_code = "forbid"` in effect on the GIWRI side.

Notes for S12:

- Both are Linux-only. Gate them behind `[target.'cfg(target_os = "linux")'.dependencies]` so non-Linux workspace builds are not broken by the sandbox crate.
- `landlock`'s `ABI::V5` with the default best-effort compatibility level degrades gracefully on older kernels rather than failing. Do not leave that implicit: check the returned `RulesetStatus` and treat `NotEnforced` as `sandbox_unavailable { reason: landlock_unavailable }` rather than as success. The spike does this.
- No `extrasafe` yet. Seccomp is explicitly out of scope for S11/S12; when it lands, verify its API surface is safe-only before adopting, on the same standard applied in §5 criterion 1.

---

## 9. Rejected alternatives

| Alternative | Why rejected |
| --- | --- |
| **`clone(2)` + `pre_exec`** (the draft doc's proposal) | Requires `unsafe`: `nix::unistd::fork` is `pub unsafe fn`, and `CommandExt::pre_exec` is `unsafe fn` — correctly so, since it runs arbitrary code in the fragile post-fork/pre-exec window where only async-signal-safe operations are legal, and the sandbox setup here does allocation, file I/O, and `Vec` building throughout. The re-exec composition reaches an identical isolation contract in safe code, and additionally gets `unshare` failures reported through ordinary `Result` rather than through a child that cannot report. **Superseded, and it should be corrected in the doc.** |
| **A scoped per-crate `unsafe` exception** | Unnecessary — the point of criterion 1. Do not add one. Workspace-wide `unsafe_code = "forbid"` survives M2 intact. |
| **Shelling out to `bwrap`** | Would in fact have worked on this host today without any AppArmor work, which is a real short-term advantage worth acknowledging. Rejected anyway: it is a C binary with a static command-line bind-list interface, and GIWRI's execution views are engine-constructed and dynamic; it puts the isolation contract behind an argv-formatting layer that cannot be unit-tested against the kernel behavior it is supposed to produce; and criterion 9's per-step failure locus would degrade to parsing `bwrap`'s stderr. `bwrap` remains the best available reference implementation — §6.2's `/proc` ordering is what `bwrap` does — and its AppArmor profile is the model for §4.2. |
| **`hakoniwa`, `kern`, OCI runtimes** | Unchanged from the freeze rationale in `docs/execution-sandbox-isolation.md`: LGPL-3.0 and small community for `hakoniwa`; OCI image machinery GIWRI does not need for the others. The spike measured the whole integration layer at roughly 400 lines of safe Rust, which is squarely in the "own it" range the doc anticipated. |
| **`chroot` instead of `pivot_root`** | `chroot` leaves the old root reachable through a retained descriptor and is escapable by a process that keeps one. `pivot_root` followed by `umount2(MNT_DETACH)` removes the old root from the mount namespace entirely. Criterion 3's evidence depends on this. |
| **Relying on mount topology without Landlock** | Measured and refuted — criterion 4, `[landlock: false]`: the sandbox's own tmpfs root is writable. |
| **Relaxing the sysctl host-wide as the shipping answer** | Acceptable for a CI runner image, wrong for a workstation: it lifts the restriction for every process on the machine to benefit one binary. The per-binary AppArmor profile (§4.2) grants the same capability with the blast radius the situation actually calls for. Offered as remedy A for development convenience, not as the recommendation. |

---

## 10. Prototype

`spike/` in the S11 worktree — **untracked and deliberately not part of this Preserve**. Not a workspace member (its `Cargo.toml` declares an empty `[workspace]` table so Cargo treats it as its own root, leaving the workspace `Cargo.toml` untouched). Throwaway evidence; discard the worktree freely.

| File | Role |
| --- | --- |
| `spike/src/lib.rs` | `SandboxSpec`, `Outcome`, `Report` — the engine↔helper contract |
| `spike/src/bin/helper.rs` | The `giwri-sandbox-helper` prototype: stage 1 and stage 2, ~400 lines |
| `spike/src/bin/probe.rs` | Payload run inside the sandbox; reports what it can see, reach, and write |
| `spike/src/bin/harness.rs` | Engine simulator; drives one launch per criterion and prints measured evidence |

Reproduce with:

```sh
cd spike && cargo build --release
docker run --rm --privileged --security-opt systempaths=unconfined \
    -v "$PWD/target/release:/giwri-bin:ro" ubuntu:24.04 /giwri-bin/harness
```

---

## 11. Implementation checklist

This slice is a spike; its deliverable is this report, not code.

- [x] 1. Read `CLAUDE.md`, `docs/execution-sandbox-isolation.md`, `docs/storage-and-execution-view-semantics.md` §4–6, `docs/control-execution-semantics.md` § Minimal Waking lifecycle, workspace `Cargo.toml`.
- [x] 2. Probe host unprivileged user-namespace availability; identify the exact restriction mechanism from kernel audit records.
- [x] 3. Build the re-exec prototype in `spike/` with `forbid(unsafe_code)` at crate and package level.
- [x] 4. Verify every `nix`/`landlock` API used is a safe `pub fn` at the pinned version, by reading crate source.
- [x] 5. Exercise criteria 3–10 with measured evidence; record commands and observed output.
- [x] 6. Measure per-child overhead against an unsandboxed baseline.
- [x] 7. Determine host-configuration remedies; sketch the AppArmor profile route.
- [x] 8. Specify the `sandbox_unavailable` classification path and its probe.
- [x] 9. Record the dependency set, rejected alternatives, and design changes for S12.
- [x] 10. Write this report and Preserve it alone on `feat/m2-s11-sandbox-spike`, leaving `spike/` untracked.

### Follow-on work for S12 (not done here)

- [ ] Validate the AppArmor profile sketch in §4.2 on a real Ubuntu host, especially the `ix`-on-self requirement from §6.1.
- [ ] Re-validate criteria 3–10 **natively**, unprivileged, once the host permits it — the container evidence is not host evidence.
- [ ] Design the graduated network grant (§5 criterion 5, §6.5).
- [ ] Correct `docs/execution-sandbox-isolation.md`: replace the `clone(2)` + `pre_exec` composition with the two-stage re-exec composition, and record the `/proc`-before-`pivot_root` and read-only-remount constraints.
