# Coding agent rituals

Two bounded rituals run a coding agent as an ordinary GIWRI command. The
implementation loop runs Codex or Claude Code, chosen by its `harness`
argument; the review loop runs Codex only. They use a pinned
Nix package set and a separately declared network-enabled Runtime. GIWRI
supplies the Codex authentication file as a secret; it is copied only into
the Waking's private scratch directory. Claude's token is supplied as an
environment variable of its own Runtime. A run that ends without an accepted
change is a failure.

## The implementation loop

Each attempt goes through these steps, and is merged into the project only if it
passes them all:

1. **`codex` or `claude`** makes the change.
2. **`candidate`** formats it with `cargo fmt`, so no attempt is spent on
   formatting.
3. **`checks`** runs Clippy beside the build and tests. The first to fail stops
   the other, and its output goes to the next attempt.
4. **`review_codex` or `review_claude`** reads the change against the task. If it
   asks for changes, its notes go to the next attempt.

The agent keeps its session from one attempt to the next; the reviewer starts
afresh each time. `attempts` is one budget for both kinds of return. A check or a
review that crashes or runs out of time ends the run, because its result says
nothing about the change. An answer is tried for three times, a minute apart,
before a reviewer or the Claude agent counts as crashed. The check scripts come
from the original Capture, not the agent's modified work tree.

The reviewer is a language model, so its approval is not a deterministic
correctness check. Read the change before you keep it.

## What the run does to your project

An accepted change is merged into the project's own files. The merge compares
three states: the project the run started from, the accepted change, and the
project as it is now. Edits you made meanwhile stand, and files outside the
Capture grant are neither read nor changed. Start from a clean Git working tree,
so that `git diff` shows exactly what the run did.

When the attempts run out, a check or review crashes, or you and the agent
changed the same file, nothing in your files changes. The run fails and leaves two files in a new directory of
`giwri-results/unfinished`, named by the time and the change:

- **`change.patch`** is the last attempt, as a patch against the project the run
  started from.
- **`feedback.txt`** is what sent that attempt back: the end of the failing
  check's output, or the review. It is empty when a check or review crashed;
  `giwri why waking` on a crashed Claude review names its last answer. After a
  conflict it is the review that accepted the change.

To continue after the attempts ran out or something crashed, put the change in
the project and start another run with the feedback:

```sh
saved=giwri-results/unfinished/<name>
git apply "$saved"/change.patch
feedback=$(jq -Rs . "$saved"/feedback.txt)
```

Then repeat the original command with `--argument "feedback=$feedback"`. The new
run has a fresh budget and a fresh agent session. Its reviewer is told that part
of the change was already there. After a conflict, `git apply --3way` merges the
patch and marks what is left to resolve.

You can leave a saved change for later: other runs save theirs beside it. It is a
patch against the project as it was, so the more the project has moved on, the
more likely it needs `--3way`.

## Several runs at once

One project runs one Ritual at a time, and GIWRI refuses a second before it
starts. To work on several tasks at once, give each its own copy of the project,
such as a Git worktree with its own `giwri init` and Capture grant, and combine
the results with Git. Each run's checks saw only its own change, so run them again
on the combination. The copies share neither history nor build caches.

## Inputs and records

Each attempt receives its task, captured work, and any retry feedback as
GIWRI-declared inputs. The workflow has no mid-Waking steering channel: new
feedback is delivered through a later Waking. The implementation Waking
retains the output tree, the agent's final message, its session and its event
stream, each check retains its log, and a review retains its structured
assessment. None of these reproduce
nondeterministic responses.

## Choosing the harness

The loop's entry, `attempt`, turns the `harness` argument into an outcome, and
`codex` and `claude` each run only on their own. `candidate` joins the two
branches, so the checks, the next attempt and the delivery do not depend on which
ran. The same harness does the review. Only the chosen harness's secret is needed.

The two branches differ in what they are given:

- **Codex** comes from nixpkgs, with a Rust toolchain for focused checks.
- **Claude Code** runs the model named by the `claude_model` argument,
  `claude-haiku-5-5` by default. It is unfree, which a nixpkgs
  package list cannot select, so each visit downloads one pinned official
  x86-64 Linux build and checks its SHA-512. It has no Rust toolchain: that work
  is left to the later steps. The reviewer runs `claude_review_model`,
  `claude-opus-5-5` by default.

## The review loop

The review loop takes an explicit `review-input/change.diff` in the captured
project. Codex reviews the supplied change and current files, gives a
structured decision, and passes findings to a fixing agent before another
review. Exhaustion is not approval. This first example needs an externally
prepared diff: GIWRI does not yet provide a capture comparison command. The
reviewer is an LLM, so its approval is not a deterministic correctness check.
This loop does not run the checks. Use it for a change made elsewhere; the
implementation loop reviews its own.

## Prerequisites

Install GIWRI and its sandbox helper, Nix with flake support and access to the
pinned nixpkgs source and binary cache. Codex's ChatGPT authentication file
must be usable on the host. The first Nix realization and Rust dependency
build can take substantial time and disk space. Runtime network access is
needed both by Codex and by Cargo to obtain dependencies. The agent may use the
network; only its Runtime receives the credential. The network grant is not a
restriction on destinations.

Run these from an initialized GIWRI project on a disk-backed filesystem,
with enough free space for the build and parallel Wakings. GIWRI captures the
project and gives each Waking its own private working view. GIWRI stores each
Waking's private scratch under that project's `.giwri` directory; the
Waking's `/tmp` is backed by that scratch, so do not stage the project on a
memory-backed `/tmp`. Check the actual filesystem with `df -h <project>`;
raising a Ritual's scratch limit cannot increase the capacity of its backing
filesystem. The tests stage their temporary projects under the checkout's `target/real-codex-tests`; check that the checkout is disk-backed too. GIWRI
removes scratch at normal Waking termination and, before a subsequent Waking
in the project, sweeps leftover scratch that is not held by a live Waking.
An interrupted project that is never run again may retain scratch until it is
used again.

GIWRI's project Capture
excludes `.git`; commands that depend on repository history need explicit
inputs. Configure the project's `giwri.toml` Capture grant to include the
project source, the scripts in
`examples/real-codex`, and, for the review loop,
`review-input/change.diff`. Exclude build caches, credential files and
`giwri-results`. Inspect the grant with `giwri status` before starting: all
included files become durable captured content.

The review loop publishes an accepted tree to `giwri-results/reviewed`, and the
implementation loop saves an undelivered change under `giwri-results/unfinished`.
The first is create-only: move or remove the previous result before another
review, or the run cannot publish its own. GIWRI's standard secret diagnostics
policy discards unclaimed output from the credential-bearing commands; do not
put secrets in the task, source tree, or agent-produced artifacts.

## The gate's sandbox

The gate runs as an ordinary user, like the repository's own CI. The suite
expects an ordinary Linux layout, so the Summon fills `/bin` and `/usr/bin` from
its pinned Runtime and provides `/var/tmp`. `/bin/sh` is `dash`, because Nix's
`bash` finds no programs once a test clears its environment. Two tests need a
file owned by the host's root, which this sandbox cannot show, and
`test-gate.sh` skips them by name.

## The build caches

The build and test gate keeps its Cargo target, downloaded crates and a copy of
the source in the project's `real-codex-build` cache, and Clippy keeps its own in
`real-codex-clippy`, so a retry or a later run
does not start cold. `warm-sources.sh` keeps unchanged files' times, without
which Cargo would rebuild the whole workspace each time.

Compiling this repository for the gate, measured on 2026-12-24 on a shared
4-core machine, so the minutes are rough:

| | Compile time |
|---|---|
| No cache | 15 to 18 min |
| Cache, nothing changed | 4 s |
| Cache, one file edited in `giwri-engine` | 5 min |

Running the tests takes as long as before, and is now most of the gate: with
nothing changed, a passing gate compiled for 12 s of its 21 minutes. Three
costs come with the caches:

- **Disk.** Each run that uses the cache adds a generation, and old ones stay
  until removed. Seven runs took about 7 GB. `giwri cache list` shows the size
  and `giwri cache prune real-codex-build` removes the old generations.
- **Stopped checks.** A stopped check does not save its cache, so the next
  attempt starts from the last one saved.
- **Isolation.** The gate runs the candidate's own build scripts and tests, and
  they can write to the cache that later gates use. For a verdict that owes
  nothing to earlier candidates, run `giwri cache clear` on both caches first.

## Run

From the initialized project root, select credentials without printing them:

```sh
export GIWRI_CODEX_AUTH="$(cat "$HOME/.codex/auth.json")"
giwri --json invoke examples/real-codex/implement.ritual.toml --unlinked \
  --secret codex-auth=GIWRI_CODEX_AUTH \
  --argument 'task="Describe the approved implementation task here"'
```

For Claude, create a token once with `claude setup-token`, put it in
`GIWRI_CLAUDE_TOKEN`, and run:

```sh
giwri --json invoke examples/real-codex/implement.ritual.toml --unlinked \
  --secret claude-token=GIWRI_CLAUDE_TOKEN --argument 'harness="claude"' \
  --argument 'task="Describe the approved implementation task here"'
```

`harness` defaults to `codex`. For a harder task, add
`--argument 'claude_model="claude-opus-5-5"'`.

`attempts` defaults to five; set it using `--argument attempts=2`. The task
must respect the project's own instructions, including plan authorization.
The change reaches the project only after the checks pass and the reviewer
accepts. That does not prove the task was fulfilled and
does not replace the repository's other quality checks, such as coverage.

For review, place the patch to inspect at `review-input/change.diff` before
Capture, then run:

```sh
giwri --json invoke examples/real-codex/review.ritual.toml --unlinked \
  --secret codex-auth=GIWRI_CODEX_AUTH \
  --argument 'brief="Review this change for bugs and regressions"'
```

`rounds` defaults to three. An accepted work tree is published to
`giwri-results/reviewed`; the structured decision is recorded as the review
Summon's `assessment` slot. The supplied patch describes the original change;
subsequent rounds must also inspect the current files after fixes.

## Tests

```sh
python3 -m unittest discover -s examples/real-codex/tests
GIWRI_GRAPH_TESTS=1 python3 -m unittest discover -s examples/real-codex/tests
```

The second command replaces only the command bodies and Runtime with small,
deterministic stand-ins while preserving the production graph. It requires the
kernel sandbox and Nix, but no model credential. It checks what sends a change
back and that the agent receives it, stopping a check, delivery beside an edit
made during the run, a conflict, exhaustion, continuing from feedback, and
failure without delivery.
