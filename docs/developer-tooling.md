# `giwri-dev` — repository self-inspection and maintenance interface

`giwri-dev` is the stable human-facing command surface for maintaining the **GIWRI codebase itself**.

It is intentionally separate from `giwri`, the product CLI. A workflow author should never need `giwri-dev`; a GIWRI contributor should not need to remember whether a repository maintenance action is currently implemented by Cargo, Bash, Git plumbing, `cargo-llvm-cov`, or another tool.

The principle is:

> **Developers invoke an intent. Tooling details remain replaceable.**

The current `scripts/` directory remains useful implementation plumbing, especially during bootstrap, but scripts are not intended to become the long-term user interface for repository maintenance.

## Repository-local implementation behind a stable command head

`giwri-dev` must not become a separately versioned installed implementation that can silently drift behind the checkout being maintained.

The intended architecture is:

```text
PATH
  `giwri-dev` launcher
          |
          | locate current GIWRI checkout
          v
cargo run -p giwri-dev -- <arguments>
          |
          v
repository-local crates/giwri-dev
```

The installed `giwri-dev` command is therefore a **tiny, deliberately boring launcher**. The real implementation lives in the current repository checkout and is compiled and executed through Cargo.

This gives the command a stable, memorable head:

```text
giwri-dev rules report
```

without requiring contributors to remember an implementation command such as:

```text
cargo run -p giwri-dev -- rules report
python3 scripts/giwri_dev.py rules report
<package-manager> run dev:rules -- report
```

### Why the launcher delegates through Cargo

A globally installed development binary has a dangerous failure mode:

```text
edit giwri-dev source
    -> invoke installed giwri-dev
    -> old binary runs
    -> old checker reports green
    -> contributor believes the new tool was exercised
```

That is exactly the kind of false-green state GIWRI's development tooling should avoid.

Cargo already knows whether the repository-local implementation and its dependencies need recompilation. The launcher should use that dependency knowledge rather than inventing its own source-staleness detector.

When nothing relevant changed, Cargo reuses the existing build. When `giwri-dev` source or one of its dependencies changed, Cargo incrementally rebuilds before execution. When a contributor changes worktrees, the launcher resolves and executes the implementation belonging to the worktree they are currently in.

The architectural law is:

> **`giwri-dev` resolves to the development tooling of the current checkout, not to a separately versioned installed implementation.**

The cost is occasional incremental compilation latency after the development tool changes. That is preferable to stale-tool ambiguity.

### Launcher responsibilities

The launcher should do as little as possible:

1. find the current Git repository root;
2. verify that it appears to be a GIWRI checkout;
3. invoke the repository-local `giwri-dev` crate through Cargo;
4. forward arguments, exit status, and signals faithfully.

Conceptually:

```bash
#!/usr/bin/env bash
set -euo pipefail

root="$(git rev-parse --show-toplevel 2>/dev/null)" || {
    echo "giwri-dev: not inside a Git repository" >&2
    exit 2
}

if [[ ! -f "${root}/crates/giwri-dev/Cargo.toml" ]]; then
    echo "giwri-dev: this does not appear to be a GIWRI checkout" >&2
    exit 2
fi

exec cargo run \
    --quiet \
    --manifest-path "${root}/Cargo.toml" \
    -p giwri-dev \
    -- "$@"
```

The exact launcher implementation may change for portability, but it should not accumulate repository-maintenance features. Those belong in the repository-local implementation.

> **The sign on the office is permanent. The bureaucracy behind it may be replaced without notice.**

## Initial command surface

The first useful command family is deliberately small:

```text
giwri-dev check
giwri-dev coverage
giwri-dev doctor
giwri-dev hooks install

giwri-dev rules check
giwri-dev rules challenge [RULE]
giwri-dev rules report
```

### `check`

Run the repository's authoritative local pre-merge checks: formatting, linting, repository rules, applicable architecture-conformance tests, and coverage.

The implementation may delegate to existing scripts while the project is young. Callers should not need to know that. `scripts/pre-commit.sh` -- the fast head of `scripts/check.sh` that `.githooks/pre-commit` runs (repository rules, the duplication check with its witness, `cargo fmt --check`) -- should be absorbed by `giwri-dev check` when it exists, so the hook and the gate keep one head. `scripts/ci-classify.sh` -- the docs-only/full-gate decision CI's `classify` job runs before the Rust jobs -- is exactly this kind of script-while-young: it belongs behind a future `giwri-dev` subcommand once the launcher exists, not as a permanent standalone entry point.

### `coverage`

Run the 100% line/function/region coverage gate and present the same semantics as CI.

### `doctor`

Inspect the local development environment and explain missing or incompatible prerequisites. A missing checker should be distinguishable from a clean checker result.

`doctor` should also make the checkout identity visible when useful: repository path, revision, dirty state, Rust/tool availability, hook status, and other facts that help explain which development environment is actually being exercised.

### `hooks install`

Install or repair repository Git hooks and the stable `giwri-dev` launcher when appropriate. Hooks are local feedback machinery; CI remains merge authority.

### `rules check`

Run repository-specific executable engineering rules, including architectural constraints that are too project-specific for ordinary Clippy lints.

### `rules challenge`

Exercise a rule against its representative valid and forbidden fixtures. A rule that has only ever been observed green has weak evidence that it still recognizes the condition it claims to prohibit.

### `rules report`

Summarize the repository's Rule Witness Ledger: challenge witnesses, field witnesses, relevant exposures, waivers/variances, false-positive evidence, age, and other evidence useful for deciding whether an engineering rule still deserves authority.

The command is intentionally named for inspection rather than enforcement. The ledger should preserve evidence; policy decides what to do with it.

### Repository rules are not the architecture-conformance suite

The `rules` command family owns mechanically recognized repository/source constraints and their challenge witnesses. It does not become a universal runner for GIWRI's architecture contracts.

Architecture conformance may require ordinary Rust behavior tests, restart/failpoint tests, real-kernel specimens, cross-provider suites, replica/history scenarios, or external durability validation. Those should use the mechanism appropriate to the claim. `giwri-dev check` may invoke the merge-gated subset, but the existence of a `rules check` surface must never imply that all architecture evidence is reducible to a static rule.

See [`architecture-test-contract-assessment.md`](architecture-test-contract-assessment.md).

## Why this is one command

Repository maintenance tends to accrete commands by implementation mechanism:

```text
cargo ...
./scripts/...
git ...
<package-manager> check ...
<package-manager> run ...
```

That is convenient when each mechanism is introduced and increasingly unpleasant when the codebase has dozens of them. It exposes incidental tooling choices as permanent contributor memory.

`giwri-dev` instead provides a discoverable namespace:

```text
giwri-dev --help
giwri-dev rules --help
```

Periodic repository-maintenance operations may also live here when they belong to GIWRI development but do not naturally fit build/test/package-manager conventions. The command surface should be organized by engineering intent, not by which executable happens to implement the action today.

This includes unusual but legitimate development operations that might otherwise become memorable one-off scripts. `giwri-dev` should provide a coherent home when such an operation belongs to maintaining or provisioning GIWRI itself. It should not absorb arbitrary operational tooling merely because the command name is convenient.

## Boundary with the product

`giwri-dev` is **not** a workflow node type, GIWRI execution primitive, or stable API for downstream workflow authors. It is repository tooling for developing GIWRI.

That distinction matters. GIWRI's product ontology should remain generic and small even if the repository develops sophisticated self-inspection machinery.

## Rule-witness integration

An early implementation of `giwri-dev rules report` can be intentionally modest. Repository-specific checks can emit append-only local events such as:

```text
challenge_witness
field_witness
exposure
variance
false_positive
rule_changed
rule_retired
```

The live ledger should not be recorded as ordinary source state. A Git-common-dir location is attractive because multiple worktrees can contribute to one local history without manufacturing merge conflicts. CI may later emit equivalent evidence as artifacts or into a dedicated evidence store.

No single "rule vitality score" is required. A rule that has zero field witnesses may be an excellent deterrent, irrelevant, or broken. The purpose of the ledger is to preserve enough evidence to distinguish those possibilities later.

## Implementation staging

The command surface should be stable before all implementation moves behind it.

A reasonable migration is:

```text
existing scripts
    -> giwri-dev subcommands delegate to scripts
    -> logic migrates into tested Rust modules where useful
    -> obsolete scripts disappear
```

Contributor muscle memory does not change during that migration.

The `giwri-dev` crate enters the same testing discipline as the rest of the workspace. Executable Rust added to it is subject to GIWRI's 100% line/function/region coverage requirement. The launcher itself should be small enough to test directly as shell plumbing and stable enough that it rarely changes.

## Design rule

`giwri-dev` should simplify contributor memory, not become a new junk drawer. New subcommands need a coherent repository-maintenance responsibility and should compose existing mechanisms rather than merely alias every script that happens to exist.
