# Code Review — Dismissed Claims

**Branch:** code-review-pr-46
**Base:** e5724039ec on origin/feat/m2.1-integration
**Date:** 2026-08-31

2 of 26 auditor claims (8%) were dismissed during validation.

| Claim ID | Title | Reason dismissed |
|----------|-------|-----------------|
| SPEC-S3 | [New Dependency] OCI provider adds a large native transitive surface | The OCI composition does add a substantial dependency graph: the spike records about 175 transitive crates and native... |
| TOOL-S4 | [New Dependency] The runtime dependency surface expands substantially without per-dependency review metadata | The supplied change does expand the dependency graph, but the underlying concern that it lacks review metadata is not... |

---

## SPEC-S3: [New Dependency] OCI provider adds a large native transitive surface

**Original Severity:** Minor
**Location:** agent-plans/2026-08-28-m2.2-o0-oci-tooling-spike.md
**Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
**Validator Harness:** codex / gpt-5.6-luna (full-context)

**Auditor Claim:** The changed OCI plans introduce the selected `oci-client`/`ocirender` composition and explicitly report about 175 transitive crates, including native-code build dependencies such as `aws-lc-sys`, `lzma-sys`, `zstd-sys`, and `libbz2-rs-sys`. This is a material supply-chain and build surface increase. The plans acknowledge the cost, but the provider plan’s own completion gate does not make the license/advisory/source audit a prerequisite for accepting O1/O2, and the evidence supplied here does not bind the selected versions to a reviewed lockfile or an explicit exception policy. A dependency with a broad native transitive graph should not be treated as an implementation detail merely because the adapter is small.

**Validator Analysis:** The OCI composition does add a substantial dependency graph: the spike records about 175 transitive crates and native build crates including aws-lc-sys, lzma-sys, zstd-sys, and libbz2-rs-sys. However, the claimed absence of version binding and supply-chain governance does not hold. The selected direct versions and feature restriction are recorded in Cargo.toml (oci-client 0.17 with default-features = false and rustls-tls, plus ocirender 0.2.2), and Cargo.lock records the exact resolved versions and checksums for those crates and the native dependencies. The added deny.toml makes advisories/yanked crates, unapproved licenses, and non-crates.io sources fail, while duplicate versions are surfaced as warnings. The repository's .github/workflows/ci.yml installs cargo-deny and runs cargo deny check in the blocking quality job. The OCI plan and spike also explicitly document the graph cost and why the minimal feature selection was chosen. The O1/O2 checklist does not repeat cargo-deny as a slice-gate item, and an explicit native-code rollback policy could be useful, but those are documentation improvements rather than the asserted unreviewed-dependency gap; the actual repository acceptance path reviews the locked graph with advisory, license, and source checks.

---

## TOOL-S4: [New Dependency] The runtime dependency surface expands substantially without per-dependency review metadata

**Original Severity:** Minor
**Location:** Cargo.toml:39
**Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
**Validator Harness:** codex / gpt-5.6-luna (optimized)

**Auditor Claim:** The change introduces direct dependencies including `oci-client`, `ocirender`, `rustls`, `rustls-native-certs`, `sha2`, `tar`, and `tokio`, which add registry protocol, HTTP/QUIC, TLS, archive, decompression, and cryptographic transitive code to the application graph. The lockfile provides checksums and the root cargo-deny configuration provides useful baseline checks, but the new graph also contains multiple versions of core crates and several native/build-related paths. This is a materially larger supply-chain surface than the prior workspace and should be tracked as an explicit reviewed dependency set rather than treated as a routine lockfile refresh.

**Validator Analysis:** The supplied change does expand the dependency graph, but the underlying concern that it lacks review metadata is not supported. Cargo.toml contains explicit rationale and feature/platform notes for the OCI dependencies, including the deliberate rustls-tls feature selection and disabled default features, the test-only scope and features for rcgen, the direct sha2 justification, and the tokio runtime rationale (Cargo.toml:39-76). The lockfile records exact versions and checksums, and CI adds a cargo-deny supply-chain gate ("cargo deny check") plus generated third-party license attributions. Multiple versions and native/build-related crates are normal consequences of the selected OCI, TLS, and archive tooling; their presence alone does not establish a defect or missing review control. The suggestion to maintain additional per-dependency records may be a process preference, but this change already documents the intended dependency surface and applies automated supply-chain checks.

---
