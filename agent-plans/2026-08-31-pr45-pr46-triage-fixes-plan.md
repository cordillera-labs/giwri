# Plan: Third-round PR #45 and #46 review triage and fixes

**Date:** 2026-08-31
**Status:** Complete
**Scope:** Adjudicate the twenty validated findings of the cascade-routed third review round against the code, then close the confirmed set. The work splits by the layer that owns each defect: authored-surface environment validation and secret-delivery provenance on `feat/m2.1-integration`, sandbox projection ordering and the supply-chain/documentation gaps on `feat/m2.2-integration`. Where a finding describes a coupling that holds today but nothing enforces, the remedy is an invariant assertion test rather than an unreachable error arm.

**Consumes:** `.code-review/final-report.md` for PR #46 and its PR #45 predecessor (both saved under `~/.cache/`), `docs/runtime-environment-and-secret-semantics.md`, `docs/oci-runtime-cache-integrity.md`, `docs/packaging-and-host-integration.md`, `docs/waking-host-filesystem-boundary.md`.
**Unblocks:** landing PR #45 and PR #46 onto `main`.
**Does not implement:** secret-value zeroization (deferred, needs a supply-chain decision on a zeroizing dependency), and any change to the record-decoding layer, whose distinctness guarantee is already canonical.

## Adjudication

Confirmed and fixed (14):

| ID | Severity | Verdict |
|----|----------|---------|
| RPR-S1 | Major | authored `env` keys are taken verbatim; a key containing `=` collides at the OS level with an engine-named variable and evades the literal-string duplicate check |
| WEX-F1 | Major | `AttemptedOutcome::undelivered` records an empty `SecretDeliveryProvenance` where its `unresolved` sibling records the failing requirement |
| SBX-M1 | Major | the packaging document describes a 1→2 protocol bump and denies a version 3 the code ships |
| DPE-F1 | Major | §4.2 still states the cache-verification rule its own superseding document corrects |
| RPR-S2 | Minor | `UserspaceProjection::new` checks absoluteness only, so a `..` component reaches the helper's `root.join` |
| RPR-M2 | Minor | no regression test covers malformed authored env-var names |
| SEC-M1 | Minor | the two delivery adapters duplicate destination-insertion with no shared invariant |
| SHI-M1 | Minor | `project()`'s read-only remount is recursive where the scope path's is deliberately not — the difference is correct and was unstated |
| CWD-F1 | Minor | the least-authority README shows a non-runnable `--events ...` |
| CDD-F1 | Minor | `OciTag` and repository components accept unbounded length |
| BTI-F2 | Minor | the coverage line gate's `DA` regex misses checksum-bearing lcov records |
| BTI-M1 | Minor | `tools/complexity` sits outside the supply-chain policy that now covers `lints/giwri_lints` |
| WEX-F2 | Trivial | the cleanup-outcome coupling holds but nothing enforces it |
| BTI-F1 | Trivial | `scripts/complexity.sh` discards the build's failure output |

Dismissed (6):

- **SHI-F1 (the Critical)** — the arrangement it describes is unreachable, and the auditor and validator both reasoned from the helper binary without reading the library that feeds it. `expand` drops every reserved name — `/proc`, `/dev`, `/tmp`, and the secret facility's first component — when it turns a whole-tree projection into top-level entries, so a realization shipping `/dev` never yields a projected entry for it; `SandboxSpec::validate_runtime` refuses an explicit projection that covers a facility, lies beneath one, or has a scope declared under it, each with a stated reason, before anything is bound. Verified empirically as well as by reading: a realization shipping `/dev` and `/run`, with a secret facility and a writable scope, launches and binds all three — measured in a privileged container, since this host's AppArmor configuration denies unprivileged user namespaces. The regression test is kept, as what pins that arrangement.

- **RPR-F1** — a duplicate member cannot reach `ProviderFacts::decode`. `CanonicalJson::object` returns `DuplicateMember`, `object_of_distinct_members` asserts distinctness, and `parse` rejects a repeated name. A decode-side check would be unreachable code that fails the coverage gate, and re-deciding record validity locally is what the repository's DRY verification law forbids.
- **RPR-M1, REP-M1, SHI-S1** and the remaining `[New Dependency]` notes — informational, already mechanized by `cargo-deny`.
- **SEC-S1** — real but narrow; zeroization needs a dependency decision. Deferred with an entry in `DEFERRED.md`.

## Implementation checklist

### 1. Tests first — `feat/m2.1-integration`

- [x] `ritual.rs`: authored `env` keys containing `=`, a NUL byte, or an empty name are refused at parse (happy path unchanged for ordinary names).
- [x] `ritual.rs`: a crafted `GIWRI_SECRET_FILE_<REF>=…` key is refused rather than passing the literal-name duplicate check.
- [x] `process_environment.rs`: the composition rule's determinism claim now states the parse boundary it rests on (the existing conflict-rule tests already cover well-formed composition, so no redundant test was added).
- [x] `runtime_realization.rs`: `UserspaceProjection::new` refuses a target carrying `..` or `.` components, and still accepts an ordinary absolute target.
- [x] `waking.rs`: a resolved secret whose delivery is refused records one `SecretProvenance` naming the failing requirement.
- [x] `secret_resolution.rs` invariant: no `ResolvedSecrets` needing no ephemeral directory can make `deliver_secrets` fail (WEX-F2).
- [x] `secret_resolution.rs` invariant: parse-level destination uniqueness means neither adapter can clobber a delivery destination (SEC-M1).

### 2. Implementation — `feat/m2.1-integration`

- [x] Refuse malformed authored environment names at the authored-surface parse boundary.
- [x] Constrain `UserspaceProjection::new` to traversal-free targets.
- [x] Carry the failing requirement into `AttemptedOutcome::undelivered` so delivery refusal keeps its provenance.
- [x] Correct the protocol-version narrative in `docs/packaging-and-host-integration.md`.
- [x] Record the deferred secret-value zeroization in `DEFERRED.md`.

### 3. Tests first — `feat/m2.2-integration`

- [x] `tests/kernel_isolation.rs`: a realization fixture shipping top-level `/dev` and `/run` alongside a secret facility and a writable scope launches successfully (passes unfixed — it pins the exclusion and refusal rules rather than a repair).
- [x] `runtime_source.rs`: an over-long tag and an over-long repository component are refused; boundary-length values are accepted.

### 4. Implementation — `feat/m2.2-integration`

- [x] ~~Split projection into a binding pass and a sealing pass~~ — not implemented: SHI-F1 is a false positive (see the adjudication). `project()`'s recursive remount is instead documented against the scope path's deliberately non-recursive one (SHI-M1).
- [x] Bound `OciTag` and repository component length to the distribution specification.
- [x] State why `project()`'s remount is recursive where `bind_scope`'s is not (SHI-M1).
- [x] Correct §4.2 of `docs/runtime-environment-and-secret-semantics.md`.
- [x] Fix the least-authority README's `--events` invocation.
- [x] Make the coverage line gate accept checksum-bearing `DA` records.
- [x] Bring `tools/complexity` under the supply-chain policy and surface `scripts/complexity.sh`'s build failures.

### 5. Validation

- [x] `feat/m2.1-integration`: architecture checks, `cargo fmt --check`, pedantic Clippy denied, the workspace test suite, and `scripts/coverage.sh`.
- [x] Cascade to `feat/m2.2-integration` and repeat the full gate there, plus dylint and all three `cargo deny` policies.
- [ ] Push both branches and confirm CI is green on each.
