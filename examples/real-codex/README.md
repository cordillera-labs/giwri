# Codex rituals

Two bounded rituals run Codex as an ordinary GIWRI command. They use a pinned
Nix package set and a separately declared network-enabled Runtime. GIWRI
supplies the Codex authentication file as a secret; it is copied only into
the Waking's private scratch directory. The implementation loop runs a
separate `cargo build --workspace --all-features` and `cargo test --workspace
--all-features` gate on a copy of each candidate. Cargo's output is fed to the
next attempt on failure. The gate script comes from the original Capture, not
the agent's modified work tree. Exhaustion and command failures remain failure
leaves; only a passing gate can publish a candidate.

Each attempt receives its task, captured work, and any retry feedback as
GIWRI-declared inputs. The workflow has no mid-Waking steering channel: new
feedback is delivered through a later Waking. The implementation Waking
retains the output tree and Codex's final message, and the test Waking retains its report; the review
Waking retains its structured assessment. Codex's interaction transcript is
not a declared output, so these artifacts do not explain every agent action
or reproduce nondeterministic responses.

The review loop takes an explicit `review-input/change.diff` in the captured
project. Codex reviews the supplied change and current files, gives a
structured decision, and passes findings to a fixing agent before another
review. Exhaustion is not approval. This first example needs an externally
prepared diff: GIWRI does not yet provide a capture comparison command. The
reviewer is an LLM, so its approval is not a deterministic correctness check.
The review loop does not run the build/test gate; compose it with the
implementation loop when that gate is required.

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
project source, `examples/real-codex/test-gate.sh`, and, for review,
`review-input/change.diff`. Exclude build caches, credential files and
`giwri-results`. Inspect the grant with `giwri status` before starting: all
included files become durable captured content.

The example publishes into new, create-only destinations under
`giwri-results/`; move or remove a previous result before another successful
run. The published result is a separate tree within the project; inspect and apply
it separately when ready. GIWRI's standard secret diagnostics
policy discards unclaimed output from the credential-bearing commands; do not
put secrets in the task, source tree, or agent-produced artifacts.

## Run

From the initialized project root, select credentials without printing them:

```sh
export GIWRI_CODEX_AUTH="$(cat "$HOME/.codex/auth.json")"
giwri --json invoke examples/real-codex/implement.ritual.toml --unlinked \
  --secret codex-auth=GIWRI_CODEX_AUTH \
  --argument 'task="Describe the approved implementation task here"'
```

`attempts` defaults to three; set it using `--argument attempts=2`. The task
must respect the project's own instructions, including plan authorization.
The output tree is `giwri-results/implemented` only after the build and suite
pass. These gates do not prove the task was fulfilled and do not replace the
repository's other quality checks, such as coverage.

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
kernel sandbox and Nix, but no model credential. It checks retry feedback,
exhaustion, failure without delivery, and a review/fix/review sequence.
