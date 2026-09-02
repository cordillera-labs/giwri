# Plan: duplication gate — jscpd ceiling and one-way ratchet over production clones

**Date:** 2026-09-01 (revised 2026-09-02 after adversarial plan review)
**Status:** Complete
**Scope:** Add copy-paste detection as a repository check: jscpd 5 (Rust engine) scanning `crates/`, judged against two lines — a ceiling, and a recorded baseline that turns any rise into a warned, deliberate decision (a one-way ratchet). The check binds the **production** duplication percentage; clones whose both sides sit inside test-gated code are measured and reported but not gated, because parallel test-fixture spellings are often the readable choice in this workspace and a check that fights them would fight the repository's own test style. The verdict lives in a named, separately invocable judge fed by paths, testable against synthetic fixtures without running a scan. Per `docs/engineering-rules.md`'s heuristics posture, the check enters CI **report-only** and earns blocking authority in a follow-up once field evidence exists.
**Consumes:** corpbook's `app/scripts/check-duplication.mjs` design (ceiling + baseline ratchet, noise floor, unrounded-ceiling comparison, refuse-to-record-invalid-baseline, stale-report deletion); the 2026-09-01 spike scans of this workspace, re-measured 2026-09-02 with the corrected classifier of §1.2: 1.91% total duplicated lines (2,151 of 112,652; 168 clones at 8-line/60-token mild sensitivity), splitting into 1,723 test-clone lines and 428 production-clone lines — **≈0.81% of the ~52,800 production (non-test) lines**; the 2026-09-02 plan review's twelve findings, all folded in below.
**Unblocks:** a measured answer to "did this change add copy-paste?" in every PR; the follow-up decision to grant blocking authority with the evidence package `docs/engineering-rules.md` requires.
**Does not implement:** any refactoring of the ~428 existing production clone lines (the check measures; extraction remains judgment per finding); a ceiling or ratchet on test clones; vendored jscpd binaries (npm's platform packages are the distribution, pinned by lockfile); PR-comment automation (the CI log and the job summary the check itself writes carry the verdict); blocking CI authority (a named follow-up, not this plan); any change to `tools/complexity` or its report-only posture.

## 1. Why this design

### 1.1 Two lines, not one

A ceiling alone lets duplication creep toward it one commit at a time with nobody ever saying yes. Corpbook's gate proved the fix: a recorded baseline makes any **rise** a visible warning even far under the ceiling, a **fall** asks to be locked in, and the ratchet turns one way — `--update` refuses to write an over-ceiling number, because a baseline records a state the check accepts. The rise-warns-rather-than-fails choice is deliberate and carries over: two sites that read similarly today may diverge tomorrow, and a check that forces premature abstraction is worse than the duplication. This matches `docs/engineering-rules.md`'s stated preference: freeze new violations, burn the baseline down.

**Invariant: the ceiling binds whether or not a baseline exists.** The over-ceiling comparison runs before the baseline branch, so a missing baseline disables only the ratchet, never the ceiling. §3.1 tests this explicitly.

### 1.2 The production split, and the classifier that earns it

Four fifths of this workspace's duplicated mass is test-gated fixture prose — record-construction scaffolding whose parallel spelling is what makes each test readable on its own. Gating the total would either force fixture abstraction the repository does not want or demand a ceiling so slack it catches nothing. So the ceiling binds production clones only, under a classifier the plan review showed must be sharper than "first `#[cfg(test)]` in the file" (which misclassified in both directions: early `#[cfg(test)]` helper items poisoned the production remainder of ten files, and parent-gated fixture modules with no attribute of their own counted as production):

- A **test gate** is any `#[cfg(...)]` attribute whose predicate carries a bare `test` token — `#[cfg(test)]` and `#[cfg(all(test, target_os = "linux"))]` alike.
- A file's **test extent** begins at the test gate attached to its `mod tests` module (attribute line, not module line), not at the file's first test-gated item. A test-gated helper item earlier in the file does not reclassify the production code after it.
- A **whole file is test code** when a parent module (`lib.rs`/`mod.rs`) declares it behind a test gate (`#[cfg(test)] mod runtime_fixture;` and kin) or it lives under a `tests/` tree. The judge derives this list from the parent declarations; it is not a hand-kept path list.
- **Loud-side default:** a clone is a test clone only when *both* sides are test code; one production side makes it a production clone. A file the classifier cannot read counts as production — the failure mode is loud, never a quiet exemption.
- The total percentage, clone count, and test-clone mass are always printed for the record.

### 1.3 Mechanics carried over from corpbook verbatim

- **Noise floor 0.05:** a delta smaller than rounding is "steady", not nagging.
- **Ceiling judged unrounded:** the displayed number rounds to two decimals, but the ceiling compares the raw percentage, so 1.504% cannot present as 1.5% and pass a 1.5% ceiling.
- **Stale reports cannot be judged:** the previous report is deleted before the scan, so a scanner crash fails with "nothing to judge" instead of silently judging the prior tree.
- **The verdict is one of** {no-baseline, steady, rose, fell, over-ceiling}; over-ceiling is the only non-zero exit from the judge.

### 1.4 Tooling, pinning, and thresholds

- **jscpd 5.1.1, lockfile-pinned.** The Rust engine ships as prebuilt platform binaries behind an npm launcher. This is the repository's first npm dependency, so it arrives the way the Rust graph's tools do — pinned and reproducible, not fetched fresh per run: a minimal committed `package.json` + `package-lock.json` at the repository root, installed with `npm ci --ignore-scripts`, invoking the local binary. Bare `npx --yes jscpd@X` is refused: it resolves the transitive tree and platform binary from the network at check time with no integrity record. Supply-chain stance: the npm graph is tiny (jscpd plus its platform binary) and carries no analogue of `cargo deny`; `docs/engineering-rules.md` records this as an explicit, justified exemption with the lockfile as the integrity boundary, to be revisited if the npm graph grows.
- **Sensitivity matches corpbook** so the two repositories' numbers stay comparable: `--min-lines 8 --min-tokens 60 --mode mild --format rust`, scanning `crates/` only. The flags live in exactly one place — the wrapper script — and §4's documentation names comparability as a manual invariant to hold when touching them. The scan report is written to a `mktemp -d` working directory and never lands in the tree.
- **Sanctioned exceptions:** genuinely parallel-by-design production code (conformance harnesses are the plausible case) can be exempted via the config's ignore list, each entry carrying a justification comment — the same greppable, justified, in-place shape the dylint corpus uses. Raising the ceiling to pass is not an exit; §4 documents that explicitly.
- **Ceiling: 1.5% of production lines.** The denominator is **production (non-test) lines**, not total scanned lines: a whole-tree denominator would let fixture growth silently dilute the production number and loosen the ratchet, and it does not decompose if §1.5's per-crate split ever happens. Today's corrected number is ≈0.81% of ≈52,800 production lines, so the ceiling is roughly double the current state — room for honest growth, red before creep doubles the codebase's copy-paste.
- **Initial baseline: recorded from `main` at `49fb716` or later** (PR #50's merge — its review fixes extracted several of the largest production clones, and the ratchet starts from the better number).
- **Cost:** the scan itself measured ~0.3s on this tree; `npm ci` from a warm cache is seconds. The check's steady-state cost is negligible next to the existing quality job.

### 1.5 Forward note: interface crates may deserve their own line

If the workspace grows a TUI or GUI crate, its code will likely carry more duplication naturally — widget layout, event plumbing, and per-view wiring repeat by the nature of interface code, the way test fixtures do. When that point comes, consider splitting the ceiling per crate class (a separate, looser line for the interface crate) rather than loosening the workspace production ceiling. The judge already classifies clones by file path and the production-lines denominator decomposes per crate, so a per-crate split is an extension of the existing classification, not a redesign. Re-examine the ceiling too if the test/production line ratio moves materially for any other reason.

## 2. Interface

```text
scripts/duplication.sh              scan, judge, warn on a rise, non-zero over the ceiling
scripts/duplication.sh --update     rewrite scripts/duplication-baseline.json from this run
scripts/duplication-judge.py        the pure verdict stage: REPORT= BASELINE= CEILING= SOURCE_ROOT= …
scripts/duplication.test.sh         judge tests over synthetic fixtures under a scratch SOURCE_ROOT (no scan)
```

The judge is a separate file with an environment-driven interface — `REPORT` (a jscpd JSON report), `BASELINE`, `CEILING`, `SOURCE_ROOT` (the directory report paths resolve against, which is what lets tests feed it a scratch tree of synthetic `.rs` files), and `--update`. `scripts/duplication.sh` is the thin wrapper: preflight, `npm ci` state check, scan into a temp directory, delegate. `duplication-baseline.json` is kept in the tree and holds `{production_percentage, production_lines, production_denominator, test_lines, total_percentage, clones, recorded}`.

All script output, comments, and documentation spell the ratchet workflow in this repository's vocabulary — `scripts/architecture-check.sh` bans the VCS persistence verb corpbook's prose uses, and passing that check is a phase-2 acceptance condition, not a §5 afterthought.

## 3. Implementation checklist

### 1. Tests first (red)

- [x] `scripts/duplication.test.sh`: drive `duplication-judge.py` with fixture reports and a scratch `SOURCE_ROOT` of synthetic `.rs` files, asserting exit code and the operative output line for every verdict:
  - [x] no baseline present → reports the number, exit 0, says how the baseline gets recorded;
  - [x] **no baseline and over the ceiling → exit 1** (the §1.1 invariant);
  - [x] steady (delta within the 0.05 noise floor) → exit 0;
  - [x] rose under the ceiling → exit 0 with a warning naming the largest pairs;
  - [x] fell → exit 0, suggests `--update`;
  - [x] over the ceiling → exit 1; and the unrounded edge: raw 1.504% against a 1.5% ceiling fails even though it displays as 1.5%;
  - [x] `--update` writes the baseline and is refused (exit 1, baseline untouched) when over the ceiling;
  - [x] classification: both sides past their files' `mod tests` gate → test; an early test-gated *item* does **not** reclassify production code after it; a file declared behind a parent test gate is test throughout; a `#[cfg(all(test, …))]` gate counts; one production side → production; an unreadable file → production;
  - [x] a missing or empty report fails with "nothing to judge" rather than judging stale data.

### 2. The check (green)

- [x] `package.json` + `package-lock.json` pinning `jscpd@5.1.1`; the wrapper verifies the installed tree matches the lockfile (running `npm ci --ignore-scripts` when it does not) and invokes the local binary.
- [x] `scripts/duplication-judge.py`: the classifier of §1.2, the verdicts of §1.3, the `--update` ratchet, the production-lines denominator, prose in the repository's register.
- [x] `scripts/duplication.sh`: preflight in `scripts/dylint.sh`'s shape — a host missing node (or with a lockfile-divergent install and no network) fails with one line naming what to install, not npm noise; report deleted before the scan; scan into `mktemp -d`; delegate to the judge; write the verdict to `$GITHUB_STEP_SUMMARY` when that variable is present.
- [x] `bash scripts/architecture-check.sh` passes over the new scripts and prose (acceptance condition for this phase).
- [x] Record `scripts/duplication-baseline.json` from `main` at `49fb716` or later, and confirm the round trip: an `--update` run followed by a plain run reports "steady".

### 3. Wiring, local and CI in parity

- [x] Add `scripts/duplication.sh` to `scripts/check.sh` so the local aggregate and CI agree on what the check is.
- [x] Add node to `scripts/bootstrap-dev.sh` (and note it beside the other host requirements), rather than discovering its absence in CI.
- [x] Provision node on both self-hosted runners **before** the CI change lands; verify with a scratch-branch run, not the first real PR. — zebes provisioned (fnm's stable `aliases/default` bin on the runner service's PATH) and verified by CI run 33587912047; the second runner has taken no jobs across the preceding 40 runs and is out of service entirely, so it cannot produce the silent-red state this item guards against — its node install is tracked in `DEFERRED.md` for when it returns.
- [x] CI `quality` job: run `bash scripts/duplication.test.sh` immediately before `bash scripts/duplication.sh`, mirroring the `architecture-check.test.sh` / `architecture-check.sh` pair — a check whose witness test does not run in CI can silently stop recognizing its target.
- [x] The CI step is **report-only** (`continue-on-error: true`) for this plan. Granting blocking authority is a follow-up decision carrying the evidence package `docs/engineering-rules.md` requires for heuristics: failure classes observed in the field, false-positive boundaries (the §1.2 classifier's known edges), current hits, ratchet shape, and per-run cost.

### 4. Documentation

- [x] `docs/engineering-rules.md`: describe the check beside the complexity report's entry — the two lines, the production-only ceiling and its denominator, the classifier's shape and loud-side default, the ratchet workflow (`--update` after a deliberate keep), the ignore-list exception shape with its justification requirement, the npm lockfile-as-integrity-boundary exemption, the rule that raising the ceiling to pass defeats the point, and the report-only status with what evidence flips it to blocking.

### 5. Validation

- [x] `bash scripts/duplication.test.sh` green; `bash scripts/duplication.sh` clean end-to-end on the current tree; the baseline round-trip check of §3.2 holds; `bash scripts/architecture-check.sh` passes.
- [x] No Rust code changes in this plan, so the Rust gate list (fmt, clippy, workspace tests, `scripts/coverage.sh`) is not applicable — but the full CI `quality` job, with the new steps, goes green on a scratch branch before the change lands. — confirmed on PR #53's run 33587912047: the witness suite passed on the runner, `npm ci` installed from the lock, and the step reported its first genuine verdict, `production 0.81% … steady against the 0.81% baseline`.
