# Code Review — Dismissed Claims

**Branch:** code-review-pr-40
**Base:** af99149d1f on origin/main
**Date:** 2026-08-30

2 of 26 auditor claims (8%) were dismissed during validation.

| Claim ID | Title | Reason dismissed |
|----------|-------|-----------------|
| WPV-M1 | [New Dependency] Additions expand the workspace supply-chain and build surface | The dependencies do add the expected package and transitive dependency surface, but the asserted lack of rationale is... |
| WPV-M3 | Roadmap declares M2 implemented despite documented unfulfilled gates | The underlying concern does not hold because the M2 section explicitly distinguishes implemented code from validated ... |

---

## WPV-M1: [New Dependency] Additions expand the workspace supply-chain and build surface

**Original Severity:** Minor
**Location:** Cargo.toml:33
**Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
**Validator Harness:** codex / gpt-5.6-luna (full-context)

**Auditor Claim:** This change adds direct workspace dependencies on `landlock`, `nix`, and `redb`, with corresponding lockfile entries and transitive packages. These dependencies are presumably required by the sandbox and durable-registry implementations in other assigned subsystems, but they expand the workspace's dependency, version-resolution, and supply-chain surface. The selected `nix` feature set and supported-platform boundary are not justified in the workspace manifest, so future updates to this security- and persistence-sensitive surface can occur without a concise rationale in the project-level record.

**Validator Analysis:** The dependencies do add the expected package and transitive dependency surface, but the asserted lack of rationale is not present. The exact `nix` feature set is documented in `agent-plans/2026-08-27-m2-sandbox-spike-report.md:440-452`, with each feature mapped to the APIs used by the helper. The same report records the Linux mechanism and host/platform requirements, while `docs/execution-sandbox-isolation.md:60-63` documents the roles of `nix` and `landlock`, and `agent-plans/2026-08-27-m2-implementation-plan.md:1063-1067` records the Linux 5.13, hardened-host, and macOS boundaries. The `redb` choice is also justified against alternatives in `agent-plans/2026-08-27-m2-s4-registry-adapter-matrix.md:43-101`, and `crates/giwri-store/Cargo.toml:12-18` links that rationale from the member manifest. `crates/giwri-sandbox/Cargo.toml:17-24` additionally documents the target gating and portable-check CI coverage. Therefore, although the root workspace manifest itself is intentionally concise, future maintainers already have a project-level record explaining the versions, capabilities, and supported-platform boundary; adding another governance note or dependency-update policy is optional maintenance improvement rather than a defect in this change.

---

## WPV-M3: Roadmap declares M2 implemented despite documented unfulfilled gates

**Original Severity:** Major
**Location:** docs/roadmap.md:2
**Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
**Validator Harness:** codex / gpt-5.6-luna (optimized)

**Auditor Claim:** The roadmap's broad completion wording includes sandboxed execution and M2 execution guarantees, while the planning records explicitly say that the resource-ceiling seam is unpopulated, native AppArmor sandbox validation is blocked, and tier-3 power-loss validation is deferred. These are explicit resource-safety, isolation, and durability gates rather than optional polish. Leaving the authoritative milestone statement unqualified makes release and review status materially ambiguous and can cause consumers to treat unvalidated guarantees as complete.

**Validator Analysis:** The underlying concern does not hold because the M2 section explicitly distinguishes implemented code from validated guarantees and documents the three open gates. It states that resource and concurrency ceilings are not wired, native unprivileged sandbox operation remains unvalidated, and device-level power-loss validation remains open. It then directs readers to DEFERRED.md and says to treat M2 as implemented-and-unit-covered rather than fully validated until those gaps are closed or removed from scope. The roadmap therefore does not present the unvalidated guarantees as complete; its wording qualifies implementation status and identifies the release-readiness limitations directly.

---
