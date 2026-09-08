# Plan: M2 S12 — `giwri-sandbox`, kernel-enforced Waking isolation behind a replaceable boundary

**Date:** 2026-08-27
**Status:** Complete
**Scope:** A new `giwri-sandbox` crate implementing the two-stage re-exec isolation composition validated by the S11 spike, expressed as one replaceable `Sandbox` trait. The crate owns the engine↔helper protocol, the availability probe and its fail-closed classification, the terminal-outcome vocabulary, and a separate explicitly-constructed unsandboxed development implementation. Kernel manipulation lives in the `giwri-sandbox-helper` binary; everything the engine reasons about lives in the library and is unit-covered in-process.

**Consumes:** `agent-plans/2026-08-27-m2-sandbox-spike-report.md` (S11 evidence and recommendation), `docs/execution-sandbox-isolation.md` (isolation contract), `docs/storage-and-execution-view-semantics.md` §4–6, `crates/giwri-engine` execution views.
**Unblocks:** S13, which wires `Sandbox` into the Waking lifecycle and records `SandboxKind` on every Waking.
**Does not implement:** Waking records, seccomp BPF allowlists, cgroup v2 accounting, a macOS strategy, or any network grant finer than all-or-nothing.

---

## Design

### Why the library holds no syscalls

`scripts/coverage.sh` measures `--lib` only, and demands 100% lines and functions. Kernel behaviour cannot be exercised on an AppArmor-restricted host, so any `unshare`/`mount`/`pivot_root` call sited in the library would be permanently uncovered. The composition is therefore split exactly where the spike already split it:

- the **library** owns the contract — spec, protocol, stage/step vocabulary, outcome classification, the engine-side supervisor, and the probe — and reaches the kernel only through `std::process::Command` and `kill`;
- the **`giwri-sandbox-helper` binary** owns every namespace, mount, pivot, and Landlock call, and is not a coverage target.

The engine-side launcher takes the helper's path as ordinary configuration, so unit tests point it at scripted stand-in helpers and cover every branch of the report protocol without a test-only seam.

### Modules

| Module | Responsibility |
| --- | --- |
| `spec` | `SandboxSpec` and its vocabulary: scope grants and writability, network authority, ceilings, environment allowlist, output routing, and the refusals a spec can earn. |
| `failure` | `SetupStage`, `SetupStep`, `SandboxError`, and the `Unavailability` diagnosis with its host-configuration guidance. |
| `protocol` | The versioned engine→helper request and helper→engine report encodings, both directions, with malformed-input refusal. |
| `boundary` | The `Sandbox` trait, `SandboxKind`, `SandboxHandle`, and `TerminalOutcome`. |
| `supervision` | One canonical wait-with-timeout and process-group kill, used by both implementations. |
| `linux_namespaces` | The engine side of the real sandbox: launch the helper, supervise it, interpret its report. |
| `unsandboxed` | The separate, explicitly-constructed development implementation. |
| `availability` | The real-launch probe, its classification, and the once-per-process cache. |

---

## Implementation checklist

### 1. Tests first

- [x] `protocol`: round-trip every request field and every report variant; reject a missing header, a wrong protocol version, a foreign build fingerprint, an unknown field, a malformed field, a missing required field, and every bad escape sequence.
- [x] `failure`: every `SetupStep` maps to its stage and round-trips its keyword; every step classifies to the documented `UnavailableReason`; guidance text names the AppArmor remedy.
- [x] `spec`: writability follows `BindingKind`; network authority follows `Capability::Network`; refusals for a root-scope grant, duplicate scopes, a zero timeout, a non-UTF-8 path, and a malformed environment name.
- [x] `supervision`: exit status, signal, and timeout are distinguished; a timeout kills the whole process group.
- [x] `linux_namespaces`: a missing helper is `Unavailable(HelperMissing)`; a helper emitting each report variant produces the matching outcome or error; an unreadable report is `Unavailable(HelperProtocolMismatch)`.
- [x] `unsandboxed`: reports its kind, enforces the timeout, and kills the process group.
- [x] `availability`: each probe result classifies as documented; the cache probes once.

### 2. Crate and dependencies

- [x] Add `crates/giwri-sandbox` to the workspace with the spike's exact dependency set, Linux-gated.
- [x] Declare the `giwri-sandbox-helper` binary target.

### 3. Library

- [x] `failure`, `spec`, `protocol`, `boundary`, `supervision`, `linux_namespaces`, `unsandboxed`, `availability`.

### 4. Helper binary

- [x] Stage 1: PDEATHSIG, unshare, `setgroups` denial, id maps, re-exec.
- [x] Stage 2: PDEATHSIG, private root, tmpfs, read-only remount pass, writable binds, minimal `/dev`, `/proc` before `pivot_root`, `pivot_root`, Landlock, ceilings, hostname, payload, reap and report.

### 5. Integration tests

- [x] The ten spike criteria as host-aware kernel tests that skip with a reason when the host refuses, and assert the fail-closed classification when it does.

### 6. Documentation

- [x] Correct `docs/execution-sandbox-isolation.md` to the two-stage re-exec composition.
- [x] Add the three `DEFERRED.md` entries: seccomp and cgroups, the graduated network grant, and the GIWRI AppArmor profile.

### 7. Validation

- [x] `scripts/architecture-check.sh`, `scripts/architecture-check.test.sh`, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace`, `scripts/coverage.sh`.

---

## Validation result

| Gate | Result |
| --- | --- |
| `scripts/architecture-check.sh` | passed |
| `scripts/architecture-check.test.sh` | passed |
| `cargo fmt --all --check` | clean |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | clean |
| `cargo test --workspace` | 747 passed, 0 failed, 1 pre-existing ignored |
| `scripts/coverage.sh` | 100.00% lines, 100.00% functions, 99.44% regions |

## What the host could and could not prove

This host is the S11 host: Ubuntu 24.04, kernel 6.8.0-138, `AppArmor` enforcing,
`kernel.apparmor_restrict_unprivileged_userns=1`. It therefore proved the
fail-closed half natively — the probe classifies as `userns_denied` at
`namespace-creation/setgroups-deny`, and the kernel-behaviour criteria skip with
that reason printed.

All ten criteria were then measured green against a real kernel in a privileged
`ubuntu:24.04` container, exactly as S11 did and for the same reason. Median
sandboxed launch 12.8ms, against the spike's 9.6ms. Criterion 2 reports
`this host provides unprivileged kernel-enforced isolation` there.

Container evidence is mechanism evidence, not host evidence. Re-validating
natively and unprivileged remains open, and depends on the `AppArmor` profile
recorded in `DEFERRED.md`.

---

## Follow-up: `ETXTBSY` flake, and the misclassification behind it (2026-08-27)

Repeated whole-workspace runs on the integration branch flaked roughly one run
in three, in two `giwri-sandbox` library tests. Both were the same condition:
a test writes a stand-in helper and executes it while other test threads are
forking, and between another thread's `fork` and its `exec` the writable
descriptor is still transiently held, so the kernel refuses the execute with
`ETXTBSY`.

The flake was the symptom. The defect it exposed was a **wrong classification**:
`launch` mapped every spawn failure to
`Unavailable { reason: HelperMissing }`, so a helper that was present and
momentarily busy was reported as one that had never been installed. That would
send an operator to check an installation that is fine.

Both halves are fixed, and the product half is the one that mattered:

- `SandboxError::unstartable` now distinguishes them. `ErrorKind::ExecutableFileBusy`
  becomes `SpawnFailed` carrying the errno the kernel gave; everything else —
  absent, unreadable, not executable — stays `HelperMissing`. Both
  implementations classify through it, so neither keeps its own opinion.
- `supervision::spawn_past_transient_busy` waits the race out with a bounded
  retry (25 attempts, 4ms apart) in the one primitive both implementations start
  children through. That is deliberately not at either call site: the engine can
  lose exactly the same race when it materializes a payload into an execution
  view, so a mitigation at one call site would leave the other exposed.
- The test fixture writes through an explicit `File`, flushes, and drops the
  handle before the path reaches any launcher, so a test thread is never itself
  the writer holding its own file open.

Both retry branches are covered deterministically rather than by hoping for a
race: holding a writer open reproduces `ETXTBSY` exactly, and dropping it from a
background thread after 20ms reproduces the transient case.

`SpawnFailed`'s rendering changed from `payload could not be started` to
`image could not be started`, since it now also covers a helper that is present
and unexecutable.

| Verification | Result |
| --- | --- |
| `cargo test -p giwri-sandbox --lib` x15, default parallelism | 15/15 ok, 68 tests each |
| `cargo test --workspace` x8, default parallelism | 8/8 ok |
| ten kernel criteria, privileged container | 11/11 ok, median launch 13.7ms |
| full gate | architecture, fmt, clippy, workspace tests, coverage all clean |
