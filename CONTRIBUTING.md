# Contributing to GIWRI

GIWRI is correctness-sensitive infrastructure. Small, explicit changes with strong tests are preferred over broad speculative implementation.

## Coverage is a merge invariant

From the first executable line of Rust onward, GIWRI requires **100% line and function coverage** across the workspace. Region coverage is held at 99% because of a confirmed fault in the measuring tool.

The canonical local command is:

```bash
./scripts/coverage.sh
```

In CI this is the `coverage-library` job, and the `quality` status collects every job's result. A temporarily unavailable CI service is not a reason to weaken the threshold.

`cargo-llvm-cov` branch coverage is currently an unstable/nightly-only facility, so branch percentage is not part of the stable merge gate yet. Tests should nevertheless exercise meaningful conditional outcomes, and this policy may be strengthened when branch measurement is sufficiently reliable for the project.

Do not exclude ordinary executable source from coverage merely to satisfy the threshold. Coverage exclusions require an explicit technical reason documented in the pull request and should be extremely rare.

Coverage is the floor, not a claim of test quality. Tests should be capable of failing for the behavior they claim to constrain; see [`docs/engineering-rules.md`](docs/engineering-rules.md) for the repository's anti-vacuity and custom-gate policy.

## Local setup

```bash
./scripts/bootstrap-dev.sh
```

This installs the repository Git hook path, ensures the required Rust components are present, installs `cargo-llvm-cov` if needed, and installs the pinned node workspace with pnpm. It names the host requirements it cannot install for you: `rustup`, Node 22 with pnpm (the node graph is one pnpm workspace — the pinned jscpd behind the duplication check, and the desktop application under `apps/giwri-desktop`), a Git meeting the provenance floor, and, for the desktop application's Tauri host crate, the WebKitGTK development libraries:

```bash
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev
```

The pre-commit hook runs the aggregate repository check:

1. repository-rule challenge tests;
2. repository-specific rules;
3. `cargo fmt --all --check`;
4. `cargo clippy --workspace --all-targets --all-features -- -D warnings`;
5. the coverage gate.

Run all checks manually with:

```bash
./scripts/check.sh
```

That gate ends with the desktop leg:

```bash
./scripts/desktop-check.sh
```

`scripts/desktop-check.sh` is everything CI's `desktop` job runs — the pinned pnpm install, `svelte-check`, the lint, the production web build, `scripts/node-supply-chain.sh` (the node graph's analogue of `cargo deny`), and then the Tauri host crate's `cargo fmt`, clippy, tests, and `cargo deny` behind a preflight for the WebKitGTK libraries above. It can be run on its own while working on the desktop application, and `scripts/check.sh` runs it so the all-repository gate covers the desktop application too; see [`apps/giwri-desktop/README.md`](apps/giwri-desktop/README.md) for the day-to-day commands.

The rules, formatting, duplication, Clippy and dependency checks are also a Ritual, `scripts/checks.ritual.toml`, which is on trial and decides nothing. A second run reuses the results of checks whose files did not change. It needs an installed GIWRI 0.3.2 or later, and about 3 GB in `.giwri`:

```bash
giwri invoke scripts/checks.ritual.toml --unlinked --max-in-flight 4 \
    --entry sources --entry rules --entry rust-tools --entry node-tools --entry dependencies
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

## Releasing

1. In a pull request, set the new version in the workspace and desktop manifests, and add its section to `CHANGELOG.md`.
2. Once that is merged and `main` is green, move `release/latest` to the merged revision: `git push origin <revision>:release/latest`.

CI builds the package again and, once its checks pass, creates the `v<version>` tag and release with that changelog section as the notes. A version that already has a tag is never replaced: only the rolling `release-latest` package is updated.

## Contributions and license

Unless explicitly stated otherwise, intentionally submitted contributions are provided under the repository's Apache-2.0 license, consistent with Section 5 of that license.

## Supporting the project

Contributions are welcome from people and from AI agents alike. If you would like to help in another way, such as compute for large experiments, benchmarking, access to preview models or funding, write to info@cordilleralabs.ca.
