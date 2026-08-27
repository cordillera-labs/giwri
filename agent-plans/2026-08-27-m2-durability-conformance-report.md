# Plan: M2 S5 durability and crash conformance — evidence, gaps, and the device-level runbook

**Date:** 2026-08-27
**Status:** Complete
**Scope:** Prove the frozen local durability contract for the landed CAS and RecordRegistry adapters through in-process failpoint conformance and real process death, give later slices a reusable crash harness, and record exactly what those two tiers cannot establish together with the procedure that would establish it.
**Consumes:** `docs/crash-and-power-loss-durability-contract.md`, `docs/storage-validation-and-verification.md`, `docs/record-registry-semantics.md`, the `giwri-store` CAS, `RecordRegistry`, and `DurabilityObserver` substrate landed by S1 and S4.
**Unblocks:** S15, which re-runs the same matrix against real Waking and terminal execution records rather than content-opaque placeholder bodies.
**Does not implement:** execution records, repair tooling, cross-replica reconciliation, history record families, or any device-level durability harness.

---

## 1. What landed

| Piece | Where | Role |
| --- | --- | --- |
| `verify` | `crates/giwri-store/src/recovery.rs` | Exhaustive orchestrator over the ordinary trusted primitives |
| `RecoveryState` / `IntegrityFailureKind` / `Promised` | same | Recovery classification against what an interrupted operation promised |
| `run_crash_conformance` and `CrashProject` | `crates/giwri-store/src/crash_conformance.rs` | Tier 1: the in-process failpoint matrix, and the reusable harness under it |
| `tests/process_death.rs` | `crates/giwri-store/tests/` | Tier 2: real SIGKILL at each named boundary, then reopen and classify |

### The verifier keeps one trusted path per primitive

`verify` establishes nothing on its own. It enumerates admissions through
`RecordRegistry::enumerate`, loads each record body through `ContentStore::load`
— which is where digest verification already lives — and enumerates the content
namespace through each adapter's own `stored_identities`. It contains no digest
implementation, no decoder, no key-matching rule, and no record validator. What
it adds over an ordinary lookup is coverage and error collection: an independent
per-object fault is collected and the walk continues, and the faults it reports
carry the crate's ordinary `StoreErrorKind` values, so a machine consumer sees
one integrity taxonomy whether a fault was found by a read or by verification.

Two internal details are worth recording:

1. **Complete enumeration is an invariant, not a best effort.** A failed
   enumeration of either namespace is itself a finding, the report says the
   namespace was not seen whole, and it can never be `is_clean()`. Classification
   answers `IncompleteEnumeration` and claims nothing else about the store.
2. **The walk body is not generic.** `verify` and the classifier are thin generic
   wrappers over one non-generic body reached through two erased traits, for the
   same reason `conformance.rs` erases its adapter before its cases begin: a
   generic body is recompiled per adapter pair and each copy only executes the
   arms that pair reached, which hides an unexercised arm behind a copy that did
   reach it. Erasing keeps one body and one honest set of coverage figures.

### Residue is counted, not verified — deliberately

An object no admission names is unreachable residue: valid, reclaimable, and not
a fault. `verify` reports it and does not verify it, because verifying a stored
object under its content identity would require reversing the physical name back
into a `ContentDigest`, and the substrate maps logical identity to physical
identity in one direction only by design. Residue is also, definitionally,
content no acknowledgement promised anyone. Values that *were* promised reach the
walk two ways — as admission record bodies, and as `Promised::acknowledged_content`
— and both are loaded and verified through the one trusted read.

**Consequence to state plainly:** a preserved value that was acknowledged, was
never named by an admission, and has since been corrupted is not detected by
`verify` unless the caller names it in `Promised`. That is a real gap in the
verifier's reach, not a property of the contract.

### Classification taxonomy

`RecoveryState` classifies a reopened store against a `Promised` — the identities
an interrupted operation was working on, the groups that must be all-or-nothing,
and the acknowledgements that must have survived. The store cannot infer any of
those by inspection, and the contract requires identity-based recovery rather
than inferring an outcome from an interrupted call.

Valid:

- `UnreachableResidue` — nothing promised became authoritative; preserved content
  is reclaimable residue and proves no historical observation was recorded.
- `TruthfulPartial` — at least one promised observation is authoritative and every
  atomic group present is whole. A later optional observation may be absent. A
  fully recorded promise is the limiting case of the same state.

Invalid, all fail closed:

| Kind | The §9 state it names |
| --- | --- |
| `AdmissionBodyMissing` | registry admits `A7 -> X`; the CAS cannot provide `X` |
| `AdmissionBodyMismatched` | the body is present and does not verify |
| `PartiallyVisibleGroup` | only part of a semantically atomic transaction is visible |
| `AcknowledgedContentLost` | Preserve acknowledged; the value is gone or stopped verifying |
| `AcknowledgedAdmissionLost` | finalization acknowledged; the admission disappeared |
| `DivergentAdmission` | one identity naming two different record bodies |
| `IncompleteEnumeration` | a namespace could not be walked, so nothing is claimed |
| `UnreadableStorage` | storage could not answer; the state is unknown, not valid |

---

## 2. Tier 1 — in-process failpoint matrix

`run_crash_conformance` gives every case its own project directory, drives the
landed adapters to one named boundary, stops there with `Continue::Abort`,
reopens, and classifies. All 19 cases recover into a state the contract permits.

**CAS — all seven `FailPoint`s.** Every interruption leaves `UnreachableResidue`
with no admission verified. The body survives exactly when the interruption fell
at or after `AfterLogicalInstall`; before that the identity names nothing, and a
half-written object under a real identity is never reachable.

**Registry — all five `RegistryFailPoint`s**, over two durably preserved bodies.
`before_transaction`, `mid_transaction`, and `before_finalization_barrier` leave
zero admissions and two residue objects. `after_finalization_barrier` and
`before_registry_acknowledgement` leave the whole two-record group. There is no
boundary at which a subset is visible.

**Cross-layer — the seven sequences §10 lists.**

| Case | Recovered state | What it establishes |
| --- | --- | --- |
| `preserve_succeeded_record_absent` | `UnreachableResidue` | §4's valid state: CAS object present, admission absent |
| `record_finalized_external_action_not_started` | `TruthfulPartial` | §5 ordering: the authority is durable and the effect never began |
| `interrupted_while_preserving_group_bodies` | `UnreachableResidue` | one body installed, nothing authoritative |
| `interrupted_before_the_group_transaction` | `UnreachableResidue` | both bodies durable, transaction never opened |
| `interrupted_mid_group` | `UnreachableResidue` | an unfinalized group leaves nothing, never a subset |
| `finalization_succeeded_acknowledgement_lost` | `TruthfulPartial` | §1's asymmetry: the retry converges and admits no second history |
| `between_separately_finalized_primitives` | `TruthfulPartial` | §8: the earlier truthful observation stands alone |

**Mid-group interruption is unreachable in-process, and this is a property of the
design rather than a gap in the tests.** `DurableTransaction` stages its
admissions in memory; the backend transaction is opened, filled, and finalized
inside one `finalize` call with no durability boundary between two admissions.
There is therefore no moment at which one admission is durable and the next is
not. The matrix interrupts what it can — the second admission joining the staged
group, via an observer that counts arrivals — and the equivalent backend
boundary, the whole group staged into the backend transaction with nothing
finalized, is the `before_finalization_barrier` case.

The bodies are content-opaque placeholder bytes under Grimoire and
`RitualRevision` identities. S15 re-runs this matrix by handing the same harness
a workload built from real execution records; the harness pieces are public for
that reason.

---

## 3. Tier 2 — real process death

`tests/process_death.rs` re-executes the test binary as its own crash subject,
drives it to a named boundary via `GIWRI_CRASH_AT`, and kills it with
`Child::kill` (SIGKILL on Unix) only after the child announces it has reached the
boundary and parked. The kill is therefore ordered after the state the boundary
describes rather than racing it. The parent then reopens the project directory
and runs the same `verify` and `RecoveryState` the in-process matrix uses. It
runs under plain `cargo test`.

There is no `src/bin/` harness target. A bin would put a crash subject on the
crate's ordinary surface — buildable, installable, documented as a program the
project ships — for a program whose only purpose is to be killed. Re-execution
keeps the subject exactly as test-only as the assertions around it, and keeps it
out of the `--lib` coverage run. Every classification path it exercises is
independently covered in-process by tier 1.

**What tier 2 adds that tier 1 cannot.** Tier 1's abort returns through Rust's
own unwinding and through redb's transaction-abort path: an interrupted
`WriteTransaction` is dropped cleanly and redb rolls it back while the process is
still alive to do so. SIGKILL removes that. The recovery exercised at
`before_finalization_barrier` and `after_finalization_barrier` is redb's own
open-time recovery of a file abandoned mid-transaction by a process that never
ran another instruction, and the recovery exercised at `after_logical_install`
and `before_durability_barrier` is an object layout abandoned between the
`hard_link` and the directory barrier. Neither backend recovery path executes at
all in tier 1. Both are green.

No new failure was found. That is the expected result and is reported as such:
tier 2's value here is that it exercises code tier 1 does not, not that it caught
a defect.

---

## 4. Tier 3 — device-level durability validation: NOT RUN

**Nothing in tiers 1 and 2 is evidence about power loss.** Killing a process
leaves the operating system's page cache intact, so every write the child issued
is still visible to the next reader whether or not it ever reached the device. A
backend that never called `fsync` at all would pass every case in this slice.
The contract's §10 says this explicitly, and the two tiers must never be
presented as satisfying its second half.

Unprivileged tier-3 work that could be run tonight: **none.** Every mechanism
capable of dropping or reordering un-flushed writes — `dm-log-writes`,
`dm-flakey`, loop devices, a VM with a resettable virtual disk — requires root,
and this host has no root or sudo available. Nothing meaningful was implemented
in its place, and no partial substitute was invented that would look like
evidence without being any.

### fsync-assumption analysis

**The local object adapter (`local_objects.rs`).** The insertion sequence is:
write bytes into `store/incoming/<pid>-<n>`, `sync_all` that file, `hard_link`
the staged file to its identity path, remove the staging file, `sync_all` the
*containing directory*, then acknowledge. The assumptions are: (a) `fsync` on the
staged file makes its contents durable; (b) `fsync` on the directory makes the
new link durable; (c) a link either exists whole or does not exist, and never
appears before the data it points to when both barriers ran in that order. On
**ext4** with the default `data=ordered`, all three hold: data blocks are written
before the metadata transaction that references them, and `fsync` on a directory
forces the directory's journal transaction. On **btrfs**, all three hold through
the log tree; `fsync` on a directory logs the new entry. The converging-writer
path also crosses the directory barrier, because the writer that installed the
name may itself have died between its link and its barrier, so the entry is not
known to be durable to anyone else — that is a correctness decision, and it is
exactly the assumption a power-loss harness would test.

Known weak points to target: neither barrier is checked for `EIO` beyond the
first return, so a "fsync error is only reported once" kernel behaviour would be
invisible; and no barrier is issued on the *parent* directories created by
`create_dir_all` when a shard directory is new, so a power cut could in principle
leave the shard directory itself unrecorded while its child entry was synced.

**The registry (`durable_registry.rs`, redb).** GIWRI issues no barrier of its
own here; the whole assumption is that redb's default durability level returns
from transaction finalization only once the change is persistent, which redb
implements with its own `fsync` of the data file plus a two-phase superblock
write. GIWRI's contribution is ordering: every record body is durably preserved
before the transaction that names it is opened, and the adapter re-asks the
content store for the presence of every staged body immediately before the
finalization barrier.

Both assumptions are conditional in exactly the way §12 permits: they hold if
the storage stack honours the primitives the adapters rely on. Neither has been
tested against a stack that does not.

### Runbook: the procedure to run when a privileged host is available

Root, a spare block device or a file-backed loop device, and `dmsetup` are
required. Run each backend separately.

**A. `dm-log-writes` — replay-and-check (the strong test).**

```text
1.  losetup --find --show /path/to/data.img            -> /dev/loopA   (the data device)
    losetup --find --show /path/to/log.img             -> /dev/loopB   (the write log)
2.  dmsetup create giwri-log --table \
        "0 $(blockdev --getsz /dev/loopA) log-writes /dev/loopA /dev/loopB"
3.  mkfs.ext4 /dev/mapper/giwri-log        # repeat the whole run for btrfs
    mount /dev/mapper/giwri-log /mnt/giwri
4.  Run the tier-1 workload against a project under /mnt/giwri, with the
    crash-conformance harness driving each named boundary. Mark each boundary in
    the log:  dmsetup message giwri-log 0 mark <boundary-name>
5.  umount, then for every recorded flush/mark in the log:
        replay to that point with `replay-log --log /dev/loopB --replay /dev/loopA --limit N`
        mount the replayed image read-write, let the filesystem journal recover,
        run the ordinary verifier and RecoveryState::of over the project,
        assert the state is valid, and assert that every acknowledgement the
        workload had already received is still honoured.
6.  The assertion that matters: at every replay point at or after the
    acknowledgement of a Preserve or a finalization, that acknowledgement must
    still hold. Before it, either outcome is permitted.
```

`replay-log` ships with `xfstests`/`log-writes` tooling; the same harness pieces
(`CrashProject::recover`, `verify`, `RecoveryState::of`) are reused unchanged as
the per-replay checker.

**B. `dm-flakey` — barrier-dropping (the cheap test).**

```text
1.  dmsetup create giwri-flakey --table \
        "0 <sectors> flakey /dev/loopA 0 <up_secs> <down_secs> 1 drop_writes"
2.  mkfs + mount, run the workload to a named boundary,
3.  dmsetup suspend/resume into the "down" interval so writes issued after that
    point are silently discarded, then umount -l, reload the table clean,
    remount, and run the verifier.
4.  This does not prove ordering; it proves the backends fail closed rather than
    reporting a plausible wrong history when writes vanish.
```

**C. VM reset (the end-to-end sanity check).** Run the workload in a VM whose
virtual disk has its host-side write cache enabled and no flush passthrough,
issue a hard reset (`virsh destroy`, not shutdown) at a named boundary, boot,
and run the verifier. This is the weakest of the three and the easiest to
automate in CI once a privileged runner exists.

**Pass criterion for all three, and it is the same one:** for every injected
loss, the recovered state must be a valid `RecoveryState` or a correctly
surfaced integrity failure, and every acknowledgement the workload had already
received must still be honoured. It must never silently become a different
successful history.

---

## 5. Implementation checklist

### Step 1 — recovery-classification tests first

- [x] Each §9 valid recovered state produces its documented classification
- [x] Each §9 invalid recovered state fails closed with its documented kind
- [x] Incomplete enumeration of either namespace is itself a failure
- [x] The walk collects independent per-object faults and continues

### Step 2 — CAS failpoint matrix

- [x] All seven `FailPoint`s driven, reopened, and classified

### Step 3 — registry failpoint matrix

- [x] All five `RegistryFailPoint`s driven, reopened, and classified

### Step 4 — cross-layer matrix

- [x] The seven §10 cross-layer sequences, including the acknowledgement-lost retry
- [x] Mid-group unreachability documented and covered at the backend-transaction boundary

### Step 5 — implement `recovery::verify` and `RecoveryState`

- [x] Exhaustive orchestrator over the ordinary trusted primitives, no parallel validation path
- [x] `RecoveryState`, `IntegrityFailureKind`, and `Promised`

### Step 6 — process death

- [x] Crash subject as a re-executed test binary rather than an ordinary bin target
- [x] Every named boundary killed with SIGKILL, reopened, and classified under plain `cargo test`

### Step 7 — report and deferral

- [x] This report, including the tier-3 design and runbook
- [x] `DEFERRED.md` entry for executing tier 3, with the required environment

### Step 8 — validation

- [x] `scripts/architecture-check.sh`, `scripts/architecture-check.test.sh`
- [x] `cargo fmt --all --check`
- [x] `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- [x] `cargo test --workspace`, including the process-death tests
- [x] `scripts/coverage.sh`
