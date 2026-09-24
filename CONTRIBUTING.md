# Contributing to GIWRI

GIWRI is correctness-sensitive infrastructure. Small, explicit changes with strong tests are preferred over broad speculative implementation.

## Coverage is a merge invariant

From the first executable line of Rust onward, GIWRI requires **100% line, function, and region coverage** across the workspace.

The canonical local command is:

```bash
./scripts/coverage.sh
```

The canonical CI status is:

```text
coverage-100
```

Repository branch protection/rulesets should require that status before a pull request can merge. A temporarily unavailable CI service is not a reason to weaken the threshold; it means the required status cannot be produced yet.

`cargo-llvm-cov` branch coverage is currently an unstable/nightly-only facility, so branch percentage is not part of the stable merge gate yet. Tests should nevertheless exercise meaningful conditional outcomes, and this policy may be strengthened when branch measurement is sufficiently reliable for the project.

Do not exclude ordinary executable source from coverage merely to satisfy the threshold. Coverage exclusions require an explicit technical reason documented in the pull request and should be extremely rare.

Coverage is the floor, not a claim of test quality. Tests should be capable of failing for the behavior they claim to constrain; see [`docs/engineering-rules.md`](docs/engineering-rules.md) for the repository's anti-vacuity and custom-gate policy.

## Local setup

```bash
./scripts/bootstrap-dev.sh
```

This installs the repository Git hook path, ensures the required Rust components are present, and installs `cargo-llvm-cov` if needed.

The pre-commit hook runs the aggregate repository check:

1. repository-rule challenge tests;
2. repository-specific rules;
3. `cargo fmt --all --check`;
4. `cargo clippy --workspace --all-targets --all-features -- -D warnings`;
5. the 100% coverage gate.

Run all checks manually with:

```bash
./scripts/check.sh
```

The hook is a local feedback mechanism and can be bypassed. CI remains the merge authority.

## Architectural discipline

The technical specification is intentionally broader than the current implementation. Do not pull post-V1 features into an early milestone solely because their future shape is documented.

In particular:

- GIWRI does not encode experiment-specific roles such as candidate, evaluator, scorer, worker, or winner.
- Workflows never receive physical CAS, authoritative provenance, retention-root, or reclamation access.
- Planning, workflow execution, and historical reclamation remain separate authorities.
- Later capabilities should fit the reserved identity and authority model rather than bypassing it.
- Every module name states a coherent responsibility. Exact generic `util`, `utils`, `helper`, and `helpers` modules are rejected mechanically.

When adding a repository-specific check, prefer a narrow rule with representative valid and invalid fixtures over a broad heuristic that creates false confidence. Heuristics such as complexity and duplication should be measured and calibrated before becoming merge gates.

Repository rules and architecture tests are different obligations. A rule rejects a mechanically recognizable source/repository shape and should carry a challenge fixture proving it still bites. An architecture test demonstrates behavior required by a normative semantic document and must exercise the layer where that claim is made. A lower-level proxy is insufficient when the architecture makes a stronger claim: parser coverage does not prove restart semantics, process termination does not prove power-loss durability, and a serialized resource field does not prove the launched Waking was actually bounded.

Not every required architecture proof must run on every PR. Host-specific kernel or external durability evidence may be environment-qualified or periodic, but the gap must remain explicit rather than being represented as a green merge gate. The current assessment is [`docs/architecture-test-contract-assessment.md`](docs/architecture-test-contract-assessment.md).

## Reviewed implementation plans

An implementation plan under `agent-plans/` that a change claims as reviewed carries its review history beside it, as immutable round files in `agent-plans/<plan>.review/`, produced under [`workflows/plan-review/PROCESS.md`](workflows/plan-review/PROCESS.md). The claim is checked mechanically: the review directory's final state must pass the trusted verifier's equivalent of

```bash
scripts/verify-plan-review.sh --require-converged --require-ci-verifiable --require-current-plan agent-plans/<plan>.md
```

which is what the `plan-review` workflow runs (as `--all`) from the base branch over every review directory in a pull request. A line whose latest round is not `converged` is not a claim and only has to verify structurally; a plan that changed substantively after its converged round fails the freshness check and needs another round. Edits below the `## Review history` heading, such as the entry recording the converged round, and the `**Status:**` value are not substantive. Round files are never edited or reformatted: each is named by the SHA-256 of its exact bytes.

**A person can perform the whole process without any agent tooling.** The reviewer reads the plan and the snapshot, writes a candidate body by hand to `workflows/plan-review/round.v2.schema.json` (`plan-review-round/2`, the default; `round.schema.json` is the frozen `plan-review-round/1` shape, still accepted), and finalizes it with `scripts/plan-review-add-round.sh --plan <plan> --candidate <body.json> --git-revision <full 40-hex id>`; the verifier needs only bash, `jq`, `awk`, `git`, and `sha256sum`. Nothing in the contract depends on which reviewer — human, agent, or service — produced a round, and `reviewer.kind` records which it was.

## Contributions and license

Unless explicitly stated otherwise, intentionally submitted contributions are provided under the repository's Apache-2.0 license, consistent with Section 5 of that license.
