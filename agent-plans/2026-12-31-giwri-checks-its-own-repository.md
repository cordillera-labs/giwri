# Plan: Try GIWRI on its own repository's checks

**Date:** 2026-12-31
**Status:** In Progress
**Scope:** The device links a sandboxed step is missing, one Ritual that runs this repository's static checks, and a CI job that runs it beside the existing checks without deciding anything.
**Consumes:** `2026-12-31-shared-memory-in-the-sandbox.md`, for how a change to what a step can see is recorded and tested.
**Does not implement:** replacing any existing check, self-hosted runners, sandboxes inside sandboxes, or running the smoke, test, coverage and desktop jobs through GIWRI.

## Why

GIWRI's first users will want it for CI. Its own repository is the nearest real case, and trying it finds gaps early: the first attempt found one (below). It is not expected to be faster at first. What has to be measured is whether skipping unchanged checks saves more than loading the saved results costs.

## What a trial run showed

In the development container, with this repository's own tree:

- **`scripts/rules-check.sh` cannot run in a sandboxed step.** Bash's `<(...)` opens `/dev/fd/63`, and the sandbox's `/dev` holds only `full`, `null`, `random`, `shm`, `urandom` and `zero`. `/dev/stdout` and `/dev/stderr` are missing too. A step cannot add them, because `/dev` is not writable.
- **`.git` is never captured**, by design, and the script asks Git for the file list. Running `git init` and `git add -A` in a scratch copy is meant to stand in; the script stopped at the missing `/dev/fd` before proving it. (With step 2 in place, the unmodified script passes this way.)
- **The official Rust image has no rustfmt or Clippy.**
- With the published 0.2.1 and `buildpack-deps:bookworm-scm`, the failing run took 8.8s the first time and 2.0s the second. `.giwri` was then 550 MB, of which the prepared image was 488 MB.
- **A step with network access cannot use `reuse = "exact"`.** Clippy and the dependency checks download things, so skipping them needs the download in a step of its own.

The smoke, test and coverage jobs stay out because their tests start sandboxes, and a sandboxed step may not create one.

## Decisions

1. **Add `/dev/fd`, `/dev/stdin`, `/dev/stdout` and `/dev/stderr`** as links to `/proc/self/fd` and its first three entries, as container runtimes provide. They name only files the process already holds. Building it showed the links alone are not enough: a step's streams are the engine's files outside its root, and Landlock refuses to open them again. Each stream gets its own rule, write-only for output and read-only for input.
2. **This changes what a step can see**, so the exact-reuse key layout moves again and older results are not reused.
3. **The trial uses a published GIWRI release**, pinned by version and checksum, so a broken change is not judged by itself.
4. **The job reports and never blocks.** `quality` does not depend on it.
5. **Nothing is replaced** until step 5's numbers are in and the owner decides.

## Implementation checklist

### 1. Tests first

- [x] Sandbox: Bash process substitution works; writing to `/dev/stdout` and `/dev/stderr` reaches the captured streams, whether captured, discarded or limited; reading `/dev/stdin` gives the declared input. For both payload identities.
- [x] Sandbox: `/dev` stays unwritable, the links cannot be replaced, and `/dev/fd` shows only the process's own files.
- [x] Reuse: a result recorded under the previous layout is not substituted.
- [x] CI graph: the trial job runs on GitHub's machines, and `quality` and `package` do not depend on it.

### 2. The missing device links

- [x] Create the links in the sandbox helper, reported at the existing `device-nodes` setup step.
- [x] Move the exact-reuse key layout and its pinned keys.
- [x] Update `docs/execution-sandbox-isolation.md`, `docs/using-giwri.md` and `CHANGELOG.md`.
- [x] Release it, since the trial uses a published version.

### 3. The Ritual

- [x] Add a Ritual with one independent step per check: repository rules, formatting, duplication, Clippy and dependency checks. Pin its image by digest.
- [x] Choose how rustfmt and Clippy reach the steps: install them in a networked step with a `cache`, or build a project image. Prefer the first, which publishes nothing.
- [x] Give the steps without network `reuse = "exact"` and only the paths they read, so a documentation change does not run Clippy again.
- [x] Put downloads in their own networked step whose output is the same for the same lock files (`cargo vendor --locked`), and show that a second run reuses Clippy's result.
- [x] Prove each step can fail: break one file for each check and see that step, and only that step, go red.
- [x] Say in `CONTRIBUTING.md` how to run it locally.

What building it showed, on the development container's four cores with the image already loaded:

| Run | Time |
|---|---|
| every check runs | 102s |
| nothing changed | 42s |
| one document changed | 44s |

- Most of the 42s is downloads. A step with network access never reuses a result, so the tools and crates are fetched every time.
- Breaking one file for each check turned that step red and no other.
- rustfmt and Clippy are downloaded and checked against pinned hashes in a networked step of their own. A `cache` was not needed: together they are 8 MB.
- One image serves every step. With a second one for Node, `.giwri` was 3.4 GB before any result was saved. The image's 0.6 GB of download blobs are not needed once it is unpacked.
- **Gaps found in GIWRI:** an authored Capture cannot start at the project root, so a step copies the files each check reads; `giwri report` does not say which steps were skipped (fixed in 0.3.2, by `2026-12-31-say-which-steps-were-reused.md`; every run after #240 installs that release, and `scripts/checks-trial.py` gets every step from one `giwri show --latest --json`); and `rust-toolchain.toml` makes rustup try to change an image that cannot be written, so the Ritual names the toolchain.

### 4. The trial job

- [x] Add a job that installs the pinned release, restores `.giwri`, runs the Ritual and saves `.giwri`. It is its own workflow, `.github/workflows/giwri-trial.yml`. GitHub keeps a pull request's cache away from `main`.
- [x] Prune what is not needed before saving, and record the saved size. Only `.giwri/store` is saved, 125 MB compressed: the image downloads again as fast as a saved copy would. It is saved from `main` only, because a pull request can read `main`'s results but not another pull request's, and dropped when it passes 2 GB. GitHub allows 10 GB per repository.

### 5. Measure and decide

- [ ] Over at least ten pull request runs, record the time to restore, run and save; how many steps were skipped; and any disagreement with the existing checks.
- [ ] Record the numbers here and recommend one: replace the matching checks, keep it for local use only, or remove the job.

Runs so far. Only pull requests count toward the ten:

| Run | Restore | Checks | Save | Whole job | Skipped | Agreed with the existing checks |
|---|---|---|---|---|---|---|
| #238, nothing saved yet | 1s | 154s | none | 2m 53s | 0 of 9 | yes, all passed |
| `main` after #238, nothing saved yet | 0s | 146s | 3s, 119 MB | about 2m 45s | 0 of 9 | yes, all passed |
| #239, `main`'s results restored | 3s, 533 MB | 136s | none | 2m 40s | 0 of 9 | yes, all passed |
| #240, scripts and documents changed | 538 MB | 57s | none | 1m 23s | 2 of 9, `format` and `clippy` | yes, all passed |
| #241, scripts and documents changed, first with 0.3.2 | 542 MB | 63s | none | 1m 19s | 2 of 9, `format` and `clippy` | yes, all passed |

Only `rules`, `format`, `clippy` and `duplication` can be reused, so at most 4 of 9. #239 changed files that all four read, so it could reuse none.

### 6. Validation

- [ ] Architecture checks, formatting, pedantic Clippy, the complete workspace tests, and `scripts/coverage.sh`.
