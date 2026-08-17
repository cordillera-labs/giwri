# `giwri-dev` — repository self-inspection and maintenance interface

`giwri-dev` is the stable human-facing command surface for maintaining the **GIWRI codebase itself**.

It is intentionally separate from `giwri`, the product CLI. A workflow author should never need `giwri-dev`; a GIWRI contributor should not need to remember whether a repository maintenance action is currently implemented by Cargo, Bash, Git plumbing, `cargo-llvm-cov`, or another tool.

The principle is:

> **Developers invoke an intent. Tooling details remain replaceable.**

The current `scripts/` directory remains useful implementation plumbing, especially during bootstrap, but scripts are not intended to become the long-term user interface for repository maintenance.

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

Run the repository's authoritative local pre-merge checks: formatting, linting, architecture constraints, tests, and coverage.

The implementation may delegate to existing scripts while the project is young. Callers should not need to know that.

### `coverage`

Run the 100% line/function/region coverage gate and present the same semantics as CI.

### `doctor`

Inspect the local development environment and explain missing or incompatible prerequisites. A missing checker should be distinguishable from a clean checker result.

### `hooks install`

Install or repair repository Git hooks. Hooks are local feedback machinery; CI remains merge authority.

### `rules check`

Run repository-specific executable engineering rules, including architectural constraints that are too project-specific for ordinary Clippy lints.

### `rules challenge`

Exercise a rule against its representative valid and forbidden fixtures. A rule that has only ever been observed green has weak evidence that it still recognizes the condition it claims to prohibit.

### `rules report`

Summarize the repository's Rule Witness Ledger: challenge witnesses, field witnesses, relevant exposures, waivers/variances, false-positive evidence, age, and other evidence useful for deciding whether an engineering rule still deserves authority.

The command is intentionally named for inspection rather than enforcement. The ledger should preserve evidence; policy decides what to do with it.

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

The live ledger should not be committed as ordinary source state. A Git-common-dir location is attractive because multiple worktrees can contribute to one local history without manufacturing merge conflicts. CI may later emit equivalent evidence as artifacts or into a dedicated evidence store.

No single "rule vitality score" is required. A rule that has zero field witnesses may be an excellent deterrent, irrelevant, or broken. The purpose of the ledger is to preserve enough evidence to distinguish those possibilities later.

## Design rule

`giwri-dev` should simplify contributor memory, not become a new junk drawer. New subcommands need a coherent repository-maintenance responsibility and should compose existing mechanisms rather than merely alias every script that happens to exist.
