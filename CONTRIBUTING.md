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

## Local setup

```bash
./scripts/bootstrap-dev.sh
```

This installs the repository Git hook path, ensures the required Rust components are present, and installs `cargo-llvm-cov` if needed.

The pre-commit hook runs:

1. `cargo fmt --all --check`
2. `cargo clippy --workspace --all-targets --all-features -- -D warnings`
3. the 100% coverage gate

Run all checks manually with:

```bash
./scripts/check.sh
```

## Architectural discipline

The technical specification is intentionally broader than the current implementation. Do not pull post-V1 features into an early milestone solely because their future shape is documented.

In particular:

- GIWRI does not encode experiment-specific roles such as candidate, evaluator, scorer, worker, or winner.
- Workflows never receive physical CAS, authoritative provenance, retention-root, or reclamation access.
- Planning, workflow execution, and historical reclamation remain separate authorities.
- Later capabilities should fit the reserved identity and authority model rather than bypassing it.

## Contributions and license

Unless explicitly stated otherwise, intentionally submitted contributions are provided under the repository's Apache-2.0 license, consistent with Section 5 of that license.
