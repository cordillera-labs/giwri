# Plan: CI docs-only fast path, superseded-run cancellation, and job split

**Date:** 2026-09-05
**Status:** Not Started
**Scope:** Reshape `.github/workflows/ci.yml` so that a change touching only prose runs only the checks that read prose; a re-push to a branch cancels the run it supersedes; and the one monolithic `quality` job becomes three (`lint`, `test`, `coverage`) so a formatting or vocabulary failure stops costing a full workspace build and test run. The set of checks that gate a code change does not shrink; what changes is which checks a *docs-only* change is subject to, and how quickly a superseded or doomed run releases the runner. Incremental (affected-crate) testing is designed only far enough to state its prerequisite and is deferred.
**Consumes:** `.github/workflows/ci.yml`; `scripts/check.sh` (the local aggregate the CI jobs mirror); `scripts/rules-check.sh` and `scripts/alias-check.py` (whose scan globs define what "docs" means to the rules); `docs/engineering-rules.md` §"Silence is not success" and §"Pre-record is a seatbelt; CI is authority"; `docs/packaging-and-host-integration.md` §"Construction runs on release refs, not on every change".
**Unblocks:** a usable queue on the two self-hosted runners during plan-heavy work; fail-fast lint signal; the affected-crate test slice, which becomes worthwhile now that two runners are live.
**Does not implement:** affected-crate incremental tests; any change to the coverage contract (100% function, zero uncovered LCOV lines, ≥99% regions, workspace-wide); a GitHub merge queue; runner provisioning fixes for `phobos`; changes to the `package-deb` job's trigger.

## Why

The runner log for 2026-09-05 shows the shape of the problem: a docs-only plan PR queues a full `quality` run (two Rust builds' worth of work: clippy and test) and a full `coverage` run (a third, instrumented build), and its merge to `main` queues both again. Two docs-only PRs in an hour, each re-pushed once after review, is eight full-gate runs of which the prose checks — `rules-check`, `alias-check` — are the only ones that could have said anything about the change. A superseded run keeps the runner until it finishes, because the workflow declares no `concurrency` group. And a `cargo fmt` failure discovered at minute two still holds the runner while `clippy`, `test`, `portable-check`, `dylint`, and `deny` run to completion behind it.

None of this weakens any gate on code. `docs/engineering-rules.md` §"Pre-record is a seatbelt; CI is authority" is preserved: CI remains the merge authority for every code change, with the same checks. What a docs-only change is *subject to* is narrowed to the checks whose inputs it can affect, which is a statement about the checks' domains, not about their authority.

## Settled design choices

1. **Docs-only is decided by a job, not by `paths-ignore`.** `on.pull_request.paths-ignore` skips the whole workflow, so required status checks never report and the PR cannot merge. A `classify` job computes the classification and the heavy jobs consult it; a job skipped by `if:` still reports (as skipped) and satisfies a required check. `docs/engineering-rules.md` §"Silence is not success" asks that a skipped check be visibly distinct from a passed one; a skipped job is exactly that in the GitHub UI, and the `classify` job's log states the classification and why.
2. **"Docs" is defined by what the rules scan.** A change is docs-only when every changed path matches `docs/**`, `agent-plans/**`, or a top-level `*.md` (`README.md`, `DEFERRED.md`, `FUTURE_SCALING_CONCERNS.md`, `CLAUDE.md`). Nothing else qualifies: `scripts/**` are executable and carry `.test.sh` witnesses; `.github/**` is the workflow itself; `Cargo.*`, `crates/**`, `examples/**`, `lints/**`, `tools/**`, `deny.toml` are code or its inputs. The pattern list lives in one place in the workflow with a comment naming this rule, and the same list is what `rules-check.sh`'s prose globs cover (`README.md`, `DEFERRED.md`, `docs/*.md`); `agent-plans/**` is included as docs even though `rules-check` does not scan it, because a plan cannot change any code check's inputs.
3. **On a docs-only change, exactly the prose checks run.** `rules-check.test.sh`, `rules-check.sh`, `alias-check.test.sh` (reachable through the Repository-rules step; alias-check reads `Cargo.toml` workspace metadata and docs). `lint`'s Rust steps, `test`, and `coverage` are skipped. `duplication` and `complexity` are report-only and read Rust; skipped too.
4. **A re-push cancels the run it supersedes.** `concurrency: { group: ci-${{ github.workflow }}-${{ github.ref }}, cancel-in-progress: true }` at workflow level. A push to `main` gets its own group per ref, so a `main` run is never cancelled by a PR push, and two rapid merges to `main` cancel the earlier `main` run — acceptable, because the later tree contains the earlier one and is the one that must be green. Release refs and tags are in their own groups by construction.
5. **`quality` splits into `lint` and `test`; `coverage` stays.** `lint`: Repository rules, duplication (report-only), fmt, clippy, portable-check, dylint, cargo-deny ×3, complexity (report-only). `test`: `cargo test --workspace --all-features`. `coverage`: unchanged. `package-deb`'s `needs` becomes `[lint, test, coverage]`. Each job installs only what it needs (`test` and `coverage` need no node, python, dylint, or deny). Two self-hosted runners are live as of 2026-09-05 (`zebes` and `phobos`; phobos is taking `quality` jobs), so the three jobs draw both, and a failing `lint` no longer blocks a `test` result or vice versa. Whether phobos clears `coverage`'s git ≥ 2.43 preflight is unverified — its only `coverage` draw so far was cancelled — so until it does, `coverage` effectively pins to zebes and the split's parallelism is `lint`/`test` on one runner against `coverage` on the other.
6. **Build reuse across the split is the runner's, not the workflow's.** Self-hosted runners keep a per-repository work directory, so `target/` persists across jobs and runs on one runner; splitting jobs does not by itself repeat builds on that runner. `coverage` already uses its own instrumented profile. No cache action is added: `actions/cache` would upload gigabytes to GitHub for a runner that already has the directory.
7. **`main` push runs are kept.** A `pull_request` run tests the merge commit as of the run's start; a stale merge commit is possible when `main` moved after the last PR run. The `main` push run catches that skew and is the authority for what `main` actually is. The docs-only classification applies to `main` pushes too (comparing against the previous `main` head), which removes the doubled cost for the docs-only case. A merge queue would make the `main` run redundant and is the eventual answer; it is not adopted here.
8. **Incremental tests are deferred, with the prerequisite named.** Affected-crate `cargo test -p` on PRs is straightforward (`cargo metadata` gives the crate graph; changed paths → owning crates → reverse-dependency closure). What blocks it is the coverage gate: it asserts a workspace-wide invariant and cannot run on a subset without changing what it asserts, so an incremental PR path still needs the full `coverage` run and saves only the `test` job's time. With both runners live that trade is now worth taking, and soon: an incremental `test` job frees a runner for `coverage`, which is the long pole. It is still deferred from *this* plan because it needs its own classification (changed paths → owning crates → reverse-dependency closure, with the same "unclassifiable means full" law as rule 1) and its own witnesses, and stacking it here would delay the relief the first three changes give. Longer term the natural home is a GIWRI Ritual — per-crate test Wakings with exact-reuse substitution is precisely this incrementality — and that is the EAGE dogfooding story, not a CI-YAML one.

## Non-goals

- Weakening or narrowing any check for a change that touches code. A change touching both docs and code is a code change.
- Changing what `scripts/check.sh` runs locally; it stays the full aggregate. (A `scripts/check.sh --docs` convenience is a nice-to-have and is not in this plan.)
- Changing the coverage contract or splitting coverage per crate.
- A merge queue, branch-protection changes, or runner-count changes.
- `package-deb` trigger changes (already settled: `release/**`, `v*`, dispatch).

## Implementation checklist

### 1. Tests first (red)

The workflow has no unit-test harness; the "tests" are witnesses in the sense of `docs/engineering-rules.md` §"Checks need evidence that they bite": a fixture that must classify one way, a fixture that must classify the other, and the expected diagnosis in the log.

- [ ] `scripts/ci-classify.sh` is written as a standalone script (so it is testable outside Actions) taking a base ref and a head ref, printing `docs_only=true|false` and the first non-docs path that decided it
- [ ] `scripts/ci-classify.test.sh`: a synthetic repository with a docs-only diff → `true`; a diff adding one `crates/**/*.rs` line → `false` naming that path; a diff touching `scripts/rules-check.sh` → `false` (scripts are not docs); a diff touching `.github/workflows/ci.yml` → `false`; a diff touching `agent-plans/*.md` only → `true`; an empty diff → `false` (an unclassifiable change gets the full gate, never the fast path); a renamed doc → `true`; a deleted `.rs` file → `false`
- [ ] the witness test is wired into `scripts/check.sh` beside the other `.test.sh` pairs and runs in the `lint` job's Repository-rules step
- [ ] `rules-check.sh` passes over `scripts/ci-classify.sh` (the `scripts/*.sh` glob applies — no VCS persistence verb in its prose)

### 2. Classification job

- [ ] `classify` job: `actions/checkout@v7` with `fetch-depth: 0` (the diff needs both refs), runs `scripts/ci-classify.sh` against `github.event.pull_request.base.sha`/`head.sha` for PRs and `github.event.before`/`github.sha` for pushes; exposes `docs_only` as a job output; its log states the classification and the deciding path
- [ ] for a `push` whose `before` is the null SHA (branch creation, force-push to a new ref) the script reports `false`, so a new ref always gets the full gate
- [ ] the pattern list is declared once, in the script, with a comment citing this plan's rule 2 and `rules-check.sh`'s globs

### 3. Concurrency

- [ ] workflow-level `concurrency` group `ci-${{ github.workflow }}-${{ github.ref }}` with `cancel-in-progress: true`, commented with rule 4's reasoning including the `main`-cancels-`main` consequence
- [ ] verify by pushing twice in quick succession to the plan's own branch that the first run shows `cancelled` and the second completes

### 4. Job split

- [ ] `lint` job (renamed from `quality`): needs `classify`; Repository-rules step always runs; every later step carries `if: needs.classify.outputs.docs_only != 'true'`; provisioning steps for python/node run unconditionally (rules need them), Rust/dylint/deny provisioning is conditional
- [ ] `test` job: `if: needs.classify.outputs.docs_only != 'true'`; checkout, rustup, `cargo +stable test --workspace --all-features`; keeps the existing comment that coverage is `--lib` and cannot stand in for integration tests and doctests
- [ ] `coverage` job: `needs: classify`, `if: needs.classify.outputs.docs_only != 'true'`; otherwise unchanged (git floor preflight, llvm-cov pin, `coverage.sh`)
- [ ] `package-deb`: `needs: [lint, test, coverage]`; its `if:` stays as it is (release refs and dispatch), and because it `needs` jobs that may be skipped, add `!cancelled() && !failure()`-style guarding only if GitHub's skipped-dependency semantics would otherwise skip a release build — verify on a `workflow_dispatch` against the plan branch and record the result in the job comment
- [ ] update every comment that says "the quality job" to name `lint` or `test` as appropriate (the coverage and package jobs' toolchain comments reference it)

### 5. Documentation

- [ ] `docs/engineering-rules.md`: a short subsection under §"Pre-record is a seatbelt; CI is authority" stating the docs-only rule (rule 2's pattern list by reference to the script, the "a change touching code is a code change" law, and that a skipped job is the visible form of "did not need to run" per §"Silence is not success"); a sentence on `concurrency` cancellation; a sentence that the local `scripts/check.sh` remains the full aggregate
- [ ] `docs/engineering-rules.md` §"Future ratchets": the affected-crate incremental test path, its coverage-gate prerequisite, and the two-runner condition, per rule 8
- [ ] `DEFERRED.md`: entry "Affected-crate incremental tests on pull requests (2026-09-05)" — what (rule 8's shape), why deferred (coverage gate is workspace-wide, so it saves only the `test` job; this plan's relief should land first), prerequisite (this plan complete; `phobos` verified green on `coverage`, i.e. git ≥ 2.43), and this plan as context
- [ ] `docs/developer-tooling.md`: `scripts/ci-classify.sh` listed with the other repository scripts and its intended `giwri-dev` home noted, matching how `rules-check` is presented

### 6. Validation

- [ ] `scripts/check.sh` (alias/rules with witnesses, duplication ratchet, fmt, pedantic clippy `-D warnings`, workspace tests, `scripts/coverage.sh` — the Rust gates are unaffected by this change but the aggregate must still pass, and `ci-classify.test.sh` now runs inside it)
- [ ] `scripts/rules-check.sh` over the edited docs and the new script
- [ ] live verification on the plan branch, recorded in the PR body: (a) a docs-only push shows `classify` → `true`, `lint` running only Repository rules, `test`/`coverage` skipped; (b) a push adding a code change shows `false` and all jobs running; (c) a rapid second push cancels the first run; (d) a `workflow_dispatch` reaches `package-deb` with `needs` satisfied
- [ ] `cargo clean` in the worktree after the gate
