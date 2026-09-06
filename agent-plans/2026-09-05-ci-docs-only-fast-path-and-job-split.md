# Plan: CI docs-only fast path, superseded-run cancellation, and job split

**Date:** 2026-09-05 (revised 2026-09-06 after review)
**Status:** Not Started
**Scope:** Reshape `.github/workflows/ci.yml` so that a change touching only prose runs only the checks that read prose; a re-push to a pull-request branch cancels the run it supersedes; and the one monolithic `quality` job is split so that the workspace test run stands beside the lint steps as its own job (`test`), next to the existing `coverage` job, so a formatting or vocabulary failure stops costing a full workspace test run. The set of checks that gate a code change does not shrink; what changes is which checks a *docs-only* change is subject to, and how quickly a superseded or doomed run releases the runner. Incremental (affected-crate) testing is designed only far enough to state its prerequisite and is deferred.
**Consumes:** `.github/workflows/ci.yml`; `scripts/check.sh` (the local aggregate the CI jobs mirror); `scripts/rules-check.sh` (whose scan globs are the closest existing statement of what "docs" means to the rules) and `scripts/alias-check.py` (manifest-only; see rule 3); `scripts/require-git-floor.sh`; `crates/giwri-definition/src/worked_example.rs` and `crates/giwri-core/src/record.rs` (the `include_str!` couplings rule 2 must respect); `docs/engineering-rules.md` §"Silence is not success", §"Checks need evidence that they bite", and §"Pre-record is a seatbelt; CI is authority"; `docs/packaging-and-host-integration.md` §"Construction runs on release refs, not on every change"; the `DEFERRED.md` entry template.
**Unblocks:** a usable queue on the two self-hosted runners during plan-heavy work; fail-fast lint signal; the affected-crate test slice.
**Does not implement:** affected-crate incremental tests; any change to the coverage contract (100% function, zero uncovered LCOV lines, ≥99% regions, workspace-wide); a GitHub merge queue; branch-protection changes (see rule 5 for the one hand-operated follow-up this plan names but does not perform); runner provisioning; changes to the `package` job's trigger conditions.

## Why

The runner log for 2026-09-05 shows the shape of the problem: a docs-only plan PR queues a full `quality` run (two Rust builds' worth of work: clippy and test) and a full `coverage` run (a third, instrumented build), and its merge to `main` queues both again. Two docs-only PRs in an hour, each re-pushed once after review, is eight full-gate runs of which the prose checks — `rules-check` and its witness — are the only ones that could have said anything about the change. A superseded run keeps the runner until it finishes, because the workflow declares no `concurrency` group. And a `cargo fmt` failure discovered at minute two still holds the runner while `clippy`, `test`, `portable-check`, `dylint`, and `deny` run to completion behind it.

None of this weakens any gate on code. `docs/engineering-rules.md` §"Pre-record is a seatbelt; CI is authority" is preserved: CI remains the merge authority for every code change, with the same checks. What a docs-only change is *subject to* is narrowed to the checks whose inputs it can affect, which is a statement about the checks' domains, not about their authority.

## Vocabulary: job ids and job names

GitHub Actions has two names per job and they are used for different things. The job **id** is the YAML key (`quality`, `coverage`, `package`) and is what `needs:` and `needs.<id>.result` refer to. The job **name** is the `name:` field (`quality`, `coverage-library`, `package-deb`) and is what branch protection's required-status-check list matches. This plan writes ids in code font when discussing `needs`/`if` wiring and names when discussing required checks, and says which where it could be read either way.

## Settled design choices

1. **Docs-only is decided by a job, not by `paths-ignore`.** `on.pull_request.paths-ignore` skips the whole workflow, so required status checks never report and the PR cannot merge. A `classify` job computes the classification and the heavy jobs consult it; a job skipped by `if:` still reports (as skipped) and satisfies a required check. `docs/engineering-rules.md` §"Silence is not success" asks that a skipped check be visibly distinct from a passed one; a skipped job is exactly that in the GitHub UI, and the `classify` job's log states the classification and why.

2. **"Docs" is a pattern list owned by `scripts/ci-classify.sh`, minus anything the workspace compiles in.** A change is docs-only when every changed path matches `docs/**`, `agent-plans/**`, or a top-level `*.md` (`README.md`, `DEFERRED.md`, `FUTURE_SCALING_CONCERNS.md`, `CLAUDE.md`), **and** none of those paths is the argument of an `include_str!`/`include_bytes!` anywhere under `crates/**/*.rs`. The second clause exists because `crates/giwri-definition/src/worked_example.rs:170` compiles `docs/authored-surface-schema.md` into a library test and asserts against it: an edit to that one file is a code change in every sense that matters (it can fail the instrumented build, not just a test), and a pattern list alone would wave it through. The exclusion is derived mechanically — the script greps the `include_str!`/`include_bytes!` arguments across the crates, resolves each relative to its source file, and treats any that lands under a docs pattern as code — so a coupling introduced later is caught without anyone remembering to edit a list. (`crates/giwri-core/src/record.rs:425` includes a sibling `.rs`; `crates/giwri-definition/tests/boundary_summon_example.rs:9` includes `examples/boundary-summons/ritual.toml`, which is already code by the pattern list. Both are exercised as witness cases so the resolver's answer for them is pinned.)

   Nothing else qualifies: `scripts/**` are executable and carry `.test.sh` witnesses; `.github/**` is the workflow itself; `Cargo.*`, `deny.toml`, `crates/**`, `examples/**`, `lints/**`, `tools/**` are code or its inputs; a top-level file that is not `.md` (`Cargo.toml`, `Cargo.lock`, `deny.toml`, `package.json`, `package-lock.json`) is code.

   The docs class is deliberately **broader** than what `rules-check.sh` scans today. Its VCS-verb globs are `README.md`, `DEFERRED.md`, `docs/*.md` (single level), `crates/**/*.rs`, `scripts/*.sh`. So `CLAUDE.md`, `FUTURE_SCALING_CONCERNS.md`, any future `docs/<sub>/*.md`, and `agent-plans/**` are docs to the fast path but invisible to the one check the fast path runs. This plan closes that gap for the first three by widening `rules-check.sh`'s glob (checklist §2); `agent-plans/**` stays unscanned deliberately, because plans quote the tools they discuss — including the banned verb — and a plan cannot change any code check's inputs.

3. **On a docs-only change, exactly the prose checks run.** The Repository-rules step: `alias-check.test.sh`, `rules-check.test.sh`, `rules-check.sh`, and the new `ci-classify.test.sh`. `alias-check.test.sh` is currently run by `scripts/check.sh` but **not** by the CI step (the step runs only the `rules-check` pair); this plan adds it, so the witness for a CI-blocking check actually runs in CI, matching the argument the duplication step's comment already makes. `alias-check.py` reads only `Cargo.toml` (its usage line is `alias-check.py <path-to-Cargo.toml>`); it is run here because it is cheap and its witness belongs with the other witnesses, not because docs can affect it. The Rust steps of the lint job, the `test` job, and the `coverage` job are skipped. `duplication` and `complexity` are report-only and read Rust; skipped too.

4. **A re-push to a pull-request branch cancels the run it supersedes; release refs, tags, and `main` are never self-cancelled.** Workflow-level:

   ```yaml
   concurrency:
     group: ci-${{ github.workflow }}-${{ github.ref }}
     cancel-in-progress: ${{ !startsWith(github.ref, 'refs/tags/') && !startsWith(github.ref, 'refs/heads/release/') && github.ref != 'refs/heads/main' }}
   ```

   Grouping by ref means a PR push never cancels a `main` run and vice versa. Cancellation is switched off for the three ref classes where an interrupted run loses something: a `release/**` or `v*` run is building and uploading the package artifact, and a second push to `release/latest` (the default channel) must not cancel an in-flight upload; a `main` run is the authority for what `main` is (rule 8), and letting a second merge cancel the first would leave a merged tree with no green run of its own, which is the outcome rule 8 exists to prevent. On those refs runs queue behind one another instead.

5. **`quality` keeps its name and sheds its test step; `test` is new; `coverage` stays.** The lint job keeps id `quality` and name `quality`, so the existing required-status-check entry keeps matching. Renaming it to `lint` would leave that required check permanently pending and wedge every merge until branch protection was edited, and branch-protection changes are a non-goal. `quality`: Repository rules, duplication (report-only), fmt, clippy, portable-check, dylint, cargo-deny ×3, complexity (report-only). `test` (id and name `test`): `require-git-floor.sh`, then `cargo +stable test --workspace --all-features`. The git-floor preflight moves in front of `test` as well as `coverage` because the fourteen provenance tests `scripts/require-git-floor.sh` describes run under `cargo test` too, and `docs/engineering-rules.md` §"Silence is not success" wants that host refused legibly, not through opaque test failures. `coverage`: unchanged. `package` (`needs: [quality, test, coverage]`): see rule 6. Each job installs only what it needs (`test` and `coverage` need no node, python, dylint, or deny).

   Both self-hosted runners (`zebes`, `phobos`) are live and both meet the git ≥ 2.43 floor (phobos verified 2026-09-06), so any job may land on either. The workflow carries no per-runner label — `runs-on: [self-hosted, linux]` on every job — and this plan adds none.

   The new `test` job is **additive**: it is not in the required-check set until someone adds it by hand. Until then a red `test` does not block a merge on its own — though `package` still requires it, and a red `test` is plainly visible on the PR. Adding `test` to the required checks is the one hand-operated branch-protection step this plan names (checklist §4) and does not perform.

6. **A release ref never takes the fast path, and the `package` guard is spelled out.** `ci-classify.sh` reports `docs_only=false` unconditionally for `refs/heads/release/**`, `refs/tags/v*`, and any `workflow_dispatch`, so a release build always sits on a full gate. Independently, `package`'s `if:` today has no status function, so `success()` is implied and a *skipped* need makes it false — a docs-only release push would silently skip the package build. Rather than discover whether GitHub's skipped-dependency semantics bite, the guard is written to say exactly what it requires:

   ```yaml
   if: >-
     !cancelled() &&
     needs.quality.result == 'success' &&
     needs.test.result == 'success' &&
     needs.coverage.result == 'success' &&
     (github.event_name == 'workflow_dispatch' ||
      (github.event_name == 'push' &&
       (startsWith(github.ref, 'refs/heads/release/') || startsWith(github.ref, 'refs/tags/v'))))
   ```

   With the classification forced to `false` on those refs, all three needs run and `== 'success'` is the right demand; the explicit form means a future change to the classification cannot quietly turn the package job off.

7. **The split trades duplicate builds for fail-fast, and that trade is measured, not assumed.** A self-hosted runner keeps a per-repository work directory, so `target/` persists across jobs and runs *on that runner*. Build reuse between `quality` and `test` therefore obtains only when they land on the same runner — which is exactly the case with no parallelism between them. When they land on different runners the workspace is built twice. Each runner executes one job at a time, so `classify` + `quality` + `test` + `coverage` is four jobs over two runners: the win is that `coverage` (the long pole) can start without waiting behind clippy and dylint, and that a red `fmt` releases its runner at minute two instead of minute twenty; the cost is more total CPU and disk work, which matters on hosts CLAUDE.md already describes as disk-limited. Checklist §6 measures wall-clock and per-job duration on the plan branch before and after, and the plan's PR body reports the numbers; if the split does not improve wall-clock for the code-change case, the `test` job is kept for its fail-fast value but the measurement is recorded honestly. No cache action is added: `actions/cache` would upload gigabytes to GitHub for a runner that already has the directory.

   `classify` itself has a cost: it runs before every other job, on a runner slot, and must see enough history to diff. A `fetch-depth: 0` clone in front of every code run would be the wrong shape for the common case. Instead `classify` checks out shallowly (`fetch-depth: 1`) and deepens with `git fetch --deepen=<n>` in a loop until the base ref resolves, capped at a stated number of rounds; if the cap is hit the base is unresolvable and the script answers `false` (rule 8). On the persistent work directory the history is usually already present and the loop runs zero times.

8. **`main` push runs are kept, and the diff is of the change's own content.** A `pull_request` run tests the merge revision as of the run's start; a stale merge revision is possible when `main` moved after the last PR run. The `main` push run catches that skew and is the authority for what `main` actually is. The docs-only classification applies to `main` pushes too (comparing against the previous `main` head), which removes the doubled cost for the docs-only case.

   For a `pull_request` event the script diffs the merge base of `base.sha` and `head.sha` against `head.sha` (the three-dot form), not `base.sha..head.sha` two-dot: the two-dot diff reports everything that landed on `main` since the fork point as if the PR had changed it, which classifies as code whenever `main` has moved — that is, nearly always — and silently defeats the fast path. For a `push` event it diffs `github.event.before` against `github.sha`. **Any** base that does not resolve is treated the same as the null SHA: the all-zero `before` of a branch creation, a `before` that exists but is unreachable after a force-push (a non-zero SHA the clone does not have, so `git diff` errors rather than returning a sentinel), and a merge base that cannot be computed. In every such case the answer is `docs_only=false`, the log says why, and the change gets the full gate. Unclassifiable never means fast.

9. **Incremental tests are deferred, with one prerequisite list.** Affected-crate `cargo test -p` on PRs is straightforward (`cargo metadata` gives the crate graph; changed paths → owning crates → reverse-dependency closure). What blocks it is the coverage gate: it asserts a workspace-wide invariant and cannot run on a subset without changing what it asserts, so an incremental PR path still needs the full `coverage` run and saves only the `test` job's time. With both runners live that trade is now worth taking, and soon: an incremental `test` job frees a runner for `coverage`, which is the long pole. Its prerequisites, stated once here and referenced from `DEFERRED.md`: (a) this plan complete and its measurement (rule 7) recorded, so the incremental path has a baseline; (b) its own classification (changed paths → owning crates → reverse-dependency closure) with the same "unclassifiable means full" law as rule 8; (c) its own `.test.sh` witnesses. Longer term the natural home is a GIWRI Ritual — per-crate test Wakings with exact-reuse substitution is precisely this incrementality — and that is the EAGE dogfooding story, not a CI-YAML one.

## Non-goals

- Weakening or narrowing any check for a change that touches code. A change touching both docs and code is a code change.
- Changing what `scripts/check.sh` runs locally; it stays the full aggregate. (A `scripts/check.sh --docs` convenience is a nice-to-have and is not in this plan.)
- Changing the coverage contract or splitting coverage per crate.
- A merge queue, runner-count changes, or runner labels.
- Branch-protection changes. The one this plan makes desirable (requiring the new `test` check) is named in §4 as a hand step for the repository owner and is not performed by the plan.
- `package` trigger changes (already settled: `release/**`, `v*`, dispatch). The `if:` rewrite in rule 6 changes the guard's *form* and adds the needs-result checks; it does not change which refs build.

## Prose discipline for the new script

`rules-check.sh` scans `scripts/*.sh` for the banned VCS persistence verb, case-insensitively, and exempts only `commitment(s)`, `pre-` + the verb (Git's hook name), `.<verb>(`, and the uppercase SQL keyword inside a string. A script whose whole subject is diffing two revisions will use the word by reflex. `scripts/ci-classify.sh` and `scripts/ci-classify.test.sh` therefore say **revision**, **SHA**, or **ref** — never the verb — in every comment, variable name, log line, and fixture; `scripts/rules-check.test.sh:47-49` shows the pattern for a fixture that must *contain* the verb (built from fragments), which the classify test does not need.

## Implementation checklist

### 1. Tests first (red)

The workflow has no unit-test harness; the "tests" are witnesses in the sense of `docs/engineering-rules.md` §"Checks need evidence that they bite": a fixture that must classify one way, a fixture that must classify the other, and the expected diagnosis in the log.

- [ ] `scripts/ci-classify.test.sh`, written before the script, builds a synthetic repository (the way `rules-check.test.sh` does) and asserts each case below, reading the script's stdout for `docs_only=` and the deciding path. Every path is passed NUL-delimited (`git diff --name-only -z`) so a space or a non-ASCII byte in a path cannot split into two tokens or quote itself into a mismatch:
  - docs-only diff under `docs/` → `true`
  - diff touching only `agent-plans/*.md` → `true`
  - diff touching only `CLAUDE.md` / `FUTURE_SCALING_CONCERNS.md` → `true`
  - renamed doc (`docs/a.md` → `docs/b.md`) → `true`
  - **mixed** diff (one doc plus one `crates/**/*.rs` line) → `false`, naming the `.rs` path — this is the non-goal's headline law
  - diff adding one `crates/**/*.rs` line → `false` naming that path
  - deleted `.rs` file → `false`
  - diff touching `scripts/rules-check.sh` → `false` (scripts are not docs)
  - diff touching `.github/workflows/ci.yml` → `false`
  - top-level non-`.md` file (`Cargo.toml`, `deny.toml`, `package-lock.json`) → `false`
  - `examples/**` → `false`
  - a docs path containing a space and one containing a non-ASCII byte, each the only change → `true` (and the same paths beside a `.rs` change → `false`), so the NUL handling is pinned in both directions
  - `docs/authored-surface-schema.md` alone → `false`, with the log naming `crates/giwri-definition/src/worked_example.rs` as the `include_str!` site (rule 2's mechanical exclusion); the fixture plants the `include_str!` line so the test does not depend on the real crate
  - an `include_str!` of a sibling `.rs` (the `record.rs` shape) and of an `examples/**` file (the `boundary_summon_example.rs` shape) do not add anything to the docs exclusion, and a docs-only diff beside them → `true`
  - empty diff → `false`
  - null-SHA base → `false`, log says "base ref unresolvable"
  - **unresolvable non-null base** (a well-formed SHA absent from the repository, the force-push shape) → `false`, same diagnosis
  - a `pull_request`-shaped invocation where the base branch has advanced since the fork point → the classification is of the PR's own changes only (three-dot / merge-base), so a docs-only PR over a moved `main` → `true`
  - a ref argument of `refs/heads/release/x`, `refs/tags/v1.2.3`, or an event name of `workflow_dispatch` → `false` regardless of the diff, log says "release ref: full gate"
- [ ] the witness is wired into `scripts/check.sh` beside the other `.test.sh` pairs
- [ ] `scripts/ci-classify.sh` is written to make the witness pass: a standalone script (testable outside Actions) taking the event name, the ref, a base ref, and a head ref; printing `docs_only=true|false` and the deciding path or reason; the pattern list declared once at the top with a comment citing this plan's rule 2 and `rules-check.sh`'s globs; the `include_str!`/`include_bytes!` resolver beside it
- [ ] `rules-check.sh` passes over both new scripts (the `scripts/*.sh` glob applies; see "Prose discipline" above)

### 2. Rules-check glob widening

- [ ] `scripts/rules-check.test.sh` first: a fixture with the banned verb in `CLAUDE.md`, in `FUTURE_SCALING_CONCERNS.md`, and in `docs/sub/x.md` each fails; the same verb in `agent-plans/x.md` passes (deliberately unscanned, rule 2)
- [ ] `scripts/rules-check.sh`: the VCS-verb glob list gains `CLAUDE.md`, `FUTURE_SCALING_CONCERNS.md`, and `docs/**/*.md` replaces `docs/*.md`; the existing `docs/git-interoperability-and-lifecycle-hooks.md` exclusion is kept
- [ ] confirm the widened scan passes over the current tree (or fix what it finds, in the same change)

### 3. Classification job and concurrency

- [ ] `classify` job: `actions/checkout@v7` with `fetch-depth: 1`, then a deepen loop (`git fetch --deepen=50`, at most N rounds, N stated in a comment) until the base ref resolves or the cap is hit; runs `scripts/ci-classify.sh` with `github.event_name`, `github.ref`, and the PR base/head SHAs or push `before`/`sha`; exposes `docs_only` as a job output; its log states the classification and the deciding path or reason
- [ ] workflow-level `concurrency` block exactly as rule 4 writes it, commented with rule 4's reasoning (why tags, `release/**`, and `main` are excluded from cancellation)
- [ ] verify by pushing twice in quick succession to the plan's own branch that the first run shows `cancelled` and the second completes

### 4. Job split

- [ ] `quality` job (id and name unchanged): `needs: classify`; Repository-rules step always runs and now reads `alias-check.test.sh`, `rules-check.test.sh`, `rules-check.sh`, `ci-classify.test.sh`; every later step carries `if: needs.classify.outputs.docs_only != 'true'`; provisioning steps for python/node run unconditionally (rules need them), Rust/dylint/deny provisioning is conditional
- [ ] `test` job (id and name `test`): `needs: classify`, `if: needs.classify.outputs.docs_only != 'true'`; checkout, rustup, `bash ./scripts/require-git-floor.sh`, `cargo +stable test --workspace --all-features`; carries the existing comment that coverage is `--lib` and cannot stand in for integration tests and doctests
- [ ] `coverage` job (id `coverage`, name `coverage-library`): `needs: classify`, `if: needs.classify.outputs.docs_only != 'true'`; otherwise unchanged (git floor preflight, llvm-cov pin, `coverage.sh`)
- [ ] `package` job (id `package`, name `package-deb`): `needs: [quality, test, coverage]`; `if:` rewritten exactly as rule 6 writes it, with a comment explaining the `!cancelled()` and per-need `== 'success'` form and why the classification never sends a release ref down the fast path
- [ ] update every comment that says "the quality job" where it now means the test job (the coverage and package jobs' toolchain comments reference it)
- [ ] record the current required-status-check set (job **names**) in the PR body before the change lands, and confirm after landing that `quality` and `coverage-library` still report; note in the PR body that adding `test` to the required set is a branch-protection step for the repository owner

### 5. Documentation

- [ ] `docs/engineering-rules.md`, a short subsection under §"Pre-record is a seatbelt; CI is authority": the docs-only rule (rule 2's pattern list by reference to the script, the `include_str!` exclusion and why, the "a change touching code is a code change" law, and that a skipped job is the visible form of "did not need to run" per §"Silence is not success"); a sentence on `concurrency` cancellation and the three ref classes exempt from it; a sentence that the local `scripts/check.sh` remains the full aggregate; and, in the same subsection, the affected-crate incremental test path with rule 9's prerequisite list (this is CI topology, not a measured ratchet, so it does not go under §"Future ratchets")
- [ ] `DEFERRED.md`, in the file's template:
  - `## Affected-crate incremental tests on pull requests`
  - `**Deferred from:**` this plan (`agent-plans/2026-09-05-ci-docs-only-fast-path-and-job-split.md`, rule 9)
  - `**What remains:**` a `test` job that runs `cargo test -p` over the reverse-dependency closure of the crates owning the changed paths, with its own classification and witnesses; prerequisites per rule 9 (this plan complete with its measurement recorded; own classification with the unclassifiable-means-full law; own `.test.sh` witnesses)
  - `**Why deferred:**` the coverage gate is workspace-wide, so the incremental path saves only the `test` job's time; this plan's relief should land and be measured first
  - `**Status:** Pending`
- [ ] `docs/developer-tooling.md`: one sentence noting `ci-classify` as a future `giwri-dev` subcommand (the document is a design argument for the launcher, not a script inventory, so there is no list to join)

### 6. Validation

- [ ] baseline first: record wall-clock and per-job durations for the last three green `main` runs before the change (from the Actions UI), in the PR body
- [ ] `scripts/check.sh` (alias/rules/ci-classify witnesses, duplication ratchet, fmt, pedantic clippy `-D warnings`, workspace tests, `scripts/coverage.sh` — the Rust gates are unaffected by this change but the aggregate must still pass, and `ci-classify.test.sh` and the widened rules-check now run inside it)
- [ ] `scripts/rules-check.sh` over the edited docs and both new scripts
- [ ] live verification on the plan branch, recorded in the PR body: (a) a docs-only push shows `classify` → `true`, `quality` running only Repository rules, `test`/`coverage` skipped; (b) a push adding a code change shows `false` and all jobs running; (c) a rapid second push cancels the first run; (d) a push editing only `docs/authored-surface-schema.md` classifies `false`; (e) a `workflow_dispatch` against the plan branch classifies `false` and reaches `package` with all three needs `success`
- [ ] after-measurement: wall-clock and per-job durations for the code-change run in (b), beside the baseline, with rule 7's honest reading of whether the split improved the code-change case
- [ ] `cargo clean` in the worktree after the gate
