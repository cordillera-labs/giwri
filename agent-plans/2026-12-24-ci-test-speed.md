# Plan: Faster CI tests

**Date:** 2026-12-24
**Status:** In Progress
**Scope:** Cut CI time with two small changes: keep the coverage job's test files in memory, so a runner with slow disk syncs no longer takes 40 minutes; and compile the two crates behind the slowest compute-bound tests with light optimization.

**Does not implement:** splitting or reorganizing workspace crates; new runners or runner scheduling; skipping, sampling or weakening any test; any change to the coverage thresholds, or to how the engine syncs data outside tests.

## What was measured (2026-12-24)

**Compilation is a small part of CI.** Compiling takes 1.5 to 4 minutes per job. On the four busy runs examined, the slowest chain of jobs spent 58 to 121 minutes waiting for runners or job starts, and 22 to 51 minutes running. On a quiet day the whole run took 26 minutes. Shorter jobs also shorten the queue, because they free runners sooner.

**Coverage is slow on one runner.** Over 34 recent successful coverage jobs:

| Runner | Jobs | Mean |
|---|---|---|
| mercury | 4 | 7.4 min |
| zebes | 12 | 8.8 min |
| phobos | 18 | 40.9 min |

The gap is in the crates whose tests write to disk. `giwri-cli`'s library tests take 1,668 s on phobos and 135 s on zebes; `giwri-store`'s take 46 s and 0.2 s. Most crates that do not write to disk take the same time on both.

Slow disk syncs are the likely cause. `giwri-lore`'s 54 tests make about 3,100 sync calls, and take 59 s on phobos against 0.5 s on zebes. Sync speed on phobos itself has not been measured.

**The tests work in memory.** On the development host (Linux 6.8), the library tests of `giwri-lore`, `giwri-store` and `giwri-engine` gave the same results with `TMPDIR` on `/dev/shm` as on disk, and ran 1.5 to 3 times faster. In both places the same 19 engine tests failed, because the test binary was run without Cargo's environment. Step 1 repeats this through Cargo.

**Some tests are compute-bound and unoptimized.** Compiling `giwri-ritual` and `giwri-grammar` at `opt-level = 1`:

| `giwri-ritual` library tests | Now | `opt-level = 1` |
|---|---|---|
| CPU time to run | 470 s | 165 s |
| CPU time to compile | 81 s | 166 s |

The host was busy, so the ratio is more reliable than the seconds. Three slow `giwri-cli` graph tests run the same code and should gain too; that was not measured.

## Design

### Coverage test files in memory

`scripts/coverage.sh` gains a small helper, `scripts/test-tmpdir.sh`. It creates a private directory under `/dev/shm`, and `coverage.sh` exports it as `TMPDIR` and removes it on exit. Build output stays on disk.

The helper uses memory only when all of these hold; otherwise it keeps the ordinary temporary directory and prints why:

- `/dev/shm` is a writable tmpfs with enough free space. The minimum is set from the peak measured in step 1. Containers often get only 64 MB.
- It accepts `user.*` extended attributes, which the cache tests need. Older kernels refuse them on tmpfs.
- It runs programs. Many tests write a stand-in program and run it, and mercury's container mounts `/dev/shm` with that forbidden.
- `TMPDIR` is not already set. A caller's choice wins.

A killed run cannot remove its directory, and CI kills superseded runs, so each run first removes directories whose owning process is gone.

A fallback is slower, never less strict: the same tests and the same gate run either way.

The `test` job is unchanged. It has only run on zebes, where syncs are fast, and it includes tests that need disk-backed storage. Keeping one full run on a real disk also preserves that evidence.

**If phobos cannot use memory,** the alternative is a runner label for fast syncs that the coverage job requires. That leaves two runners for coverage instead of three, and needs an owner to label them, so it is second choice.

### Light optimization

```toml
[profile.dev.package]
giwri-grammar.opt-level = 1
giwri-ritual.opt-level = 1

[profile.test.package]
giwri-grammar.opt-level = 1
giwri-ritual.opt-level = 1
```

Overflow checks and debug assertions stay on. The risk is coverage: optimization can change which regions LLVM reports. If the gate fails because of that, the coverage job keeps `opt-level = 0`, and the thresholds do not move.

This change stays only if it pays for itself: the `test` job must get faster by more than the extra compile time added to `smoke`.

## Checklist

### 1. Tests and baseline first

- [x] Add `scripts/test-tmpdir.test.sh`, failing before the helper exists. Cover: memory chosen when it qualifies; fallback with a printed reason when the space is too small, the directory is missing or unwritable, or extended attributes are refused; an existing `TMPDIR` kept; the directory removed on success and on failure.
- [x] Run the full coverage gate through Cargo with `TMPDIR` on `/dev/shm`. Record the result and peak memory use, and set the minimum free space from it.
  - **2026-12-24:** the gate passed on rustc 1.99.1, with zero uncovered lines and functions and regions at 99.10%. Peak use was 10 MB, sampled every two seconds. The `lore`, `store`, `engine` and `cli` library tests also ran inside a 48 MB tmpfs without running out of space. The minimum is 48 MB.

### 2. Coverage in memory

- [x] Add `scripts/test-tmpdir.sh` and use it in `scripts/coverage.sh`. Run its test in CI's preflight and in `scripts/check.sh`.
- [x] Confirm from CI logs that phobos used memory, and record its coverage time. Target: under 15 minutes. If it fell back or stayed slow, stop and bring the label option to the owner.
  - **2026-12-25:** phobos fell back to disk, because its `/dev/shm` refuses extended attributes, and coverage still took about 40 minutes. It took 6 to 7 minutes on mercury and zebes. mercury falls back too, because its `/dev/shm` does not run programs, but its disk is fast.
  - The owner chose the label. `coverage-library` now requires `fast-sync`, which zebes and mercury carry.

### 3. Light optimization

- [ ] Add the profile settings. Compare the coverage gate's uncovered lines, functions and regions before and after.
- [ ] Record `smoke`, `test` and coverage times on zebes before and after. Remove the settings if they do not pay for themselves.

### 4. Document and validate

- [ ] Describe both changes in `docs/engineering-rules.md`.
- [ ] Run the repository rules, architecture checks, formatting, pedantic Clippy with warnings denied, the full workspace tests, `scripts/coverage.sh`, `scripts/portable-check.sh` and `scripts/dylint.sh`. Fix any failures, then run `cargo clean`.

## Later, if still needed

- **Queueing** is the largest cost on busy days. Options are more runner capacity, or fewer jobs that each rebuild the workspace.
- **Splitting crates** is aimed at local rebuilds more than CI. `giwri-engine` is about 122,000 lines, and changing it also rebuilds `giwri-cli`. Measure incremental rebuild times before proposing a split.
