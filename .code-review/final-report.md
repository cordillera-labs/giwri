# Code Review — Final Report

**PR:** #46 by @AlexSCFraser
**Branch:** code-review-pr-46
**Reviewed:** d8f1e386a6 (branch tip) against e5724039ec (merge base with origin/feat/m2.1-integration)
**Merge Base:** `e5724039ec382e4bbfedaf288f20b223552bb1f1`
**Date:** 2026-08-31
**Files changed:** 166

## Executive Summary

This PR needs changes before merge. Validation confirmed 24 finding(s), including 0 critical and 14 major issue(s), so the risk is not limited to auditor noise.

Validation summary: 24 validated, 2 dismissed, 4 fallback redispatch, 3 review limitations. Dismissed claims were excluded from the final findings and should not drive the merge recommendation.

Recommendation: needs changes before merge.

- **[CLI-M1]** Renaming the event-stream code breaks the stable machine-error contract (CLI Commands and User-Facing Execution) — Major
- **[CLI-S1]** init can follow a dangling or raced giwri.toml symlink (CLI Commands and User-Facing Execution) — Major
- **[EXEC-F1]** Blob publication accepts an unverified existing destination (Execution and Runtime Providers) — Major
- **[EXEC-S1]** Materialized-root availability follows a cache symlink (Execution and Runtime Providers) — Major
- **[SBOX-S1]** Runtime projection can import device and IPC special files (Sandbox Isolation and Least Authority) — Major
- **[SBOX-F2]** Whole-tree projection bypasses nested scope validation (Sandbox Isolation and Least Authority) — Major
- **[SBOX-F1]** Overlapping Runtime projections are accepted but cannot both be realized (Sandbox Isolation and Least Authority) — Major
- **[SPEC-S1]** Payload ownership invariant contradicts the documented /dev exception (Specifications, Plans, and Example Workflows) — Major
- **[SPEC-S2]** Trusted review verifier has no resource bounds for PR-controlled history (Specifications, Plans, and Example Workflows) — Major
- **[SPEC-F1]** No-source Runtime is documented as inherently unsandboxed (Specifications, Plans, and Example Workflows) — Major
- **[TOOL-S3]** [New Dependency] CI installs floating tool versions on the runner (Workspace, Supply Chain, and Developer Tooling) — Major
- **[TOOL-F1]** Package artifacts are uploaded without passing quality gates (Workspace, Supply Chain, and Developer Tooling) — Major
- **[TOOL-S1]** The package job executes untrusted pull-request code on a self-hosted runner (Workspace, Supply Chain, and Developer Tooling) — Major
- **[TOOL-S2]** The cargo-deny gate does not cover the isolated lint workspace (Workspace, Supply Chain, and Developer Tooling) — Major

**Validated findings by severity:**
- Critical: 0
- Major: 14
- Minor: 10
- Trivial: 0

## Review Limitations

> These are review-quality caveats, not code findings.

### Default pre-read omitted part of the subsystem context
- **Subsystem:** CLI Commands and User-Facing Execution
- **Type:** default-pre-read-truncated
- **Mode:** default-pre-read
- **Details:** Merged pre-read was kept as the default cost tier; omitted files were not reviewed by read-on-demand tools.
- **Recommendation:** Rerun with --cascade-routing for broader auditor context

### Default pre-read omitted part of the subsystem context
- **Subsystem:** Execution and Runtime Providers
- **Type:** default-pre-read-truncated
- **Mode:** default-pre-read
- **Details:** Merged pre-read was kept as the default cost tier; omitted files were not reviewed by read-on-demand tools.
- **Recommendation:** Rerun with --cascade-routing for broader auditor context

### Default pre-read omitted part of the subsystem context
- **Subsystem:** Specifications, Plans, and Example Workflows
- **Type:** default-pre-read-truncated
- **Mode:** default-pre-read
- **Details:** Merged pre-read was kept as the default cost tier; omitted files were not reviewed by read-on-demand tools.
- **Recommendation:** Rerun with --cascade-routing for broader auditor context

---

## CLI Commands and User-Facing Execution (CLI)

Command-line parsing, project/document resolution, initialization, execution, identity payloads, diagnostics, and CLI integration tests.

### Validated Findings

**[CLI-M1] Renaming the event-stream code breaks the stable machine-error contract** — Major
- **Location:** crates/giwri-cli/src/error_code.rs:186
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The stable machine error-code contract is broken in crates/giwri-cli/src/error_code.rs:186. The existing ExecErrorKind::EventStream variant previously mapped to the externally visible code `event_stream_failed`, but this change maps the same variant to `event_stream_unwritable`. The module documentation explicitly says callers may branch on these codes and that codes must not shift silently when diagnostic wording changes. Because the variant and failure path remain the same, already-deployed JSON consumers that recognize `event_stream_failed` will stop matching failures from the event stream. Updating the local expected test value only validates the new behavior and does not preserve compatibility. This is a major compatibility issue for machine consumers. Keep `event_stream_failed` for the existing variant, or introduce a versioned/new variant with an explicit migration or alias policy if a distinct machine code is required.

**[CLI-S1] init can follow a dangling or raced giwri.toml symlink** — Major
- **Location:** crates/giwri-cli/src/init_command.rs:112
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The concern is valid. In crates/giwri-cli/src/init_command.rs:112-123, init checks configuration.exists() and then separately calls std::fs::write(&configuration, ...). Path::exists follows symlinks, so a dangling giwri.toml symlink makes the check return false; std::fs::write then follows the symlink and can create or truncate the symlink target outside the requested project root. The separate check and write also permit a time-of-check/time-of-use race in which another process replaces the path with a symlink after exists() succeeds, causing the write to be redirected and violating the documented promise that init never overwrites an existing configuration. The file should be created atomically with OpenOptions::create_new(true), treating AlreadyExists as ProjectAlreadyInitialized; no-follow handling or symlink metadata checks may provide additional platform-specific protection. The major severity is appropriate because the behavior can modify an attacker-selected external path and breaks the command's safety guarantee.

**[CLI-F1] init does not escape the derived project name before writing TOML** — Minor
- **Location:** crates/giwri-cli/src/init_command.rs:57
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

`implied_name` converts the directory basename directly to a String with `to_string_lossy`, and `starter_configuration` interpolates that value into `name = "{name}"` without TOML string escaping. A directory name containing a quote, backslash, or newline therefore changes the generated TOML or makes it invalid, while `run` still writes the file and returns success. This can leave the initialization marker present but unparsable by later project-state commands, violating the stated guarantee that init writes a usable starter configuration. The appropriate fix is to serialize the project name as a TOML string (or reject names that cannot be represented), with tests covering the relevant path-component cases. Minor severity is appropriate because it requires an unusual but legal filesystem name and affects initialization usability rather than causing broader data loss or privilege impact.

---

## Execution and Runtime Providers (EXEC)

Execution orchestration, runtime resolution and realization, activation, scheduling, capture/publish flows, environment and secret handling, recovery, waking, and hermetic provider, registry fixture, blob cache, and conformance machinery.

### Validated Findings

**[EXEC-F1] Blob publication accepts an unverified existing destination** — Major
- **Location:** crates/giwri-exec/src/hermetic_blob_cache.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

BlobCache::store validates and hashes the incoming bytes before writing its private temporary, but publication is not integrity-safe when the destination already exists. fs::hard_link(&partial, &published) returns AlreadyExists for any existing filesystem object at the digest path, including a directory or a regular file containing different or corrupted bytes. already_published converts that error directly into success, and store returns published without reading, checking its type, or re-hashing its contents. Thus a destination that appears after a cache-miss check, or stale/external state already occupying the digest name, can cause acquisition to report success while returning a path that does not contain bytes matching the requested digest. The held method's re-hash does not fix this publication path because store itself returns success and the returned path can be consumed without a subsequent held call. This violates the module's stated convergence and trusted-after-re-hashing guarantees and can produce invalid layer materialization or, where local cache contents are trusted, integrity-impacting execution. The issue is major because it can bypass content-addressed cache integrity under a realistic publication race or cache tampering scenario. On AlreadyExists, validate that the destination is a regular file whose complete contents hash to the requested digest before converging; otherwise return an integrity error or safely remove/quarantine the invalid object and retry according to a race-safe policy.

**[EXEC-S1] Materialized-root availability follows a cache symlink** — Major
- **Location:** crates/giwri-exec/src/hermetic_blob_cache.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

BlobCache::materialized constructs the digest-named root path and checks it with path.is_dir(), then calls fs::read_dir(&path). Both operations follow a symlink. Consequently, replacing roots/<flattened-manifest-digest> with a symlink to a non-empty directory makes materialized return true even though the cache entry itself is not a provider-published directory. publish also uses this check after a failed rename, so it can treat such a symlink as a concurrently published winner. The returned digest path is subsequently used as the realization's userspace projection, allowing the sandbox payload to observe the symlink target and potentially use an unintended host directory as its root. Atomic rename protects initial publication but does not prevent later replacement of the published name. The availability check should use symlink_metadata and require the entry itself to be a real directory; if cache-root tampering is in scope, additional ownership/integrity validation is warranted. The impact is a major trust-boundary violation because a cache-name replacement can redirect a trusted manifest realization to arbitrary host content.

**[EXEC-M1] [New Dependency] OCI provider and archive dependencies added to giwri-exec** — Minor
- **Location:** crates/giwri-exec/Cargo.toml
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

crates/giwri-exec/Cargo.toml adds four new Linux-targeted production dependencies (oci-client, ocirender, sha2, and tokio) and two Linux-targeted test dependencies (serde_json and tar). These are direct dependencies of giwri-exec and therefore expand its Linux compile and supply-chain surface, even where some crates may already occur elsewhere in the workspace. The target-specific declarations are aligned with the stated Linux-only hermetic_provider module boundary, so the finding is not evidence of a current non-Linux portability failure or a vulnerability. The concern is a legitimate minor maintainability/dependency-boundary consideration: the dependency gating and workspace ownership need to remain synchronized as the provider evolves. Keeping the target-specific declarations and documenting or CI-checking the intended non-Linux boundary would mitigate the risk.

---

## Sandbox Isolation and Least Authority (SBOX)

Sandbox helper process, wire protocol, failure handling, runtime projection, sandbox specifications, unsandboxed mode, and kernel, network, and least-authority conformance tests.

### Validated Findings

**[SBOX-S1] Runtime projection can import device and IPC special files** — Major
- **Location:** crates/giwri-sandbox/src/runtime_projection.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The concern is present in crates/giwri-sandbox/src/runtime_projection.rs. classify recognizes symlinks, then treats directories specially and maps every other symlink_metadata result to ProjectedEntry::File; it never checks file_type().is_file() or rejects device nodes, FIFOs, sockets, and other non-regular entries. For a whole-tree projection, expand validates and classifies only the source tree's top-level names. A top-level directory is emitted as ProjectedEntry::Directory without recursively inspecting its contents, so the helper's recursive bind of that directory can carry nested special files into the sandbox. A read-only bind restricts filesystem writes but does not turn device nodes into ordinary files or otherwise provide the required least-authority guarantee. The implementation should reject non-regular, non-symlink entries and recursively validate directory contents (and account for nested submounts) before applying recursive binds. The major severity is appropriate because a realization containing a host-backed device or other special filesystem object can expand the sandbox's accessible authority beyond controlled userspace.

**[SBOX-F2] Whole-tree projection bypasses nested scope validation** — Major
- **Location:** crates/giwri-sandbox/src/spec.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The concern is valid. In crates/giwri-sandbox/src/spec.rs, validate_runtime iterates over each projection and immediately continues when projection.is_whole_tree() is true. Consequently, the scope-overlap check that rejects a scope beneath a read-only runtime projection is never performed for a whole-tree projection. The whole-tree projection is subsequently expanded into top-level entries, so a declared nested scope such as /usr/local/bin can require creation of its target below a read-only projected /usr or equivalent userspace mount. Since bind_scope must create the target before binding, this can fail during root construction with BindTarget/EROFS when the nested path is absent, while succeeding or behaving differently when incidental directories already exist. Validation should account for the expanded top-level projection entries, or prepare all nested scope mount points before remounting the projected userspace; otherwise it should refuse the incompatible scope during validation. Major severity is appropriate because valid-looking sandbox specifications can fail at launch and the outcome depends on realization contents.

**[SBOX-F1] Overlapping Runtime projections are accepted but cannot both be realized** — Major
- **Location:** crates/giwri-sandbox/src/spec.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

SandboxSpec::validate_runtime checks each runtime projection against GIWRI facilities and against scopes beneath that projection, and rejects exact duplicate target strings, but it never compares one runtime projection target with another. Consequently, distinct overlapping targets such as /usr and /usr/local, or textual aliases such as /opt and /opt/, pass validation. The runtime vector is retained in authored order by projecting(), and the documented mount order means these projections cannot both reliably survive setup: applying the ancestor projection first leaves the descendant mount point under a recursively read-only projected tree, while applying the descendant first allows the later ancestor mount to hide it. Thus an accepted specification can fail during setup or expose less of the authorized runtime userspace than specified. The concern is major because it makes valid-looking authorization input non-realizable or silently changes the effective payload view. Validation should normalize target paths by components and reject ancestor/descendant overlap among non-whole-tree projections, including trailing-slash aliases, or construct a complete mount plan with explicit precedence before remounting projections read-only.

**[SBOX-M1] [New Dependency] Add three external TLS/conformance crates to the sandbox package** — Minor
- **Location:** crates/giwri-sandbox/Cargo.toml
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The three crates are newly added under [dev-dependencies] in crates/giwri-sandbox/Cargo.toml and are used only by the network conformance test, so the change does not expand the shipped runtime dependency set. However, dev-dependencies still expand the dependency graph downloaded and compiled for sandbox tests and add license, advisory, and reproducibility surface for CI and contributors. The file explicitly documents the test-only purpose and uses workspace versions, which mitigates the concern but does not eliminate that maintenance cost. Minor severity is appropriate; the repository should ensure these workspace dependencies comply with its dependency policy and retain the explicit test-only scope, or reuse an approved equivalent if one exists.

**[SBOX-F3] Least-authority conformance silently accepts any unavailable probe** — Minor
- **Location:** crates/giwri-sandbox/tests/least_authority_conformance.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The concern is present in crates/giwri-sandbox/tests/least_authority_conformance.rs. The kernel-dependent tests all return early when kernel_sandbox observes Availability::Unavailable, while availability_is_measured handles both Availability variants only by printing messages. It does not assert that an unavailable result has an expected refusal reason, a non-empty diagnosis, or valid probe/protocol failure semantics. Thus this integration binary can pass with all substantive authority tests skipped, and a regression producing an unexpected unavailable result would not fail the suite. The module documentation claims that availability_is_measured always asserts the precise refusal, but the implementation contains no assertion. This is a test-coverage/diagnostic weakness rather than a production security bypass, so minor severity is appropriate. The test should validate the documented refusal variants and required diagnostic information, while continuing to allow known host limitations to skip the kernel-dependent cases; unexpected probe failures should fail the test.

---

## Workspace, Supply Chain, and Developer Tooling (TOOL)

Workspace/build configuration, dependency locks, CI, ignore files, lint crate and UI corpus, complexity tooling, quality scripts, dependency policy, and packaging metadata.

### Validated Findings

**[TOOL-S3] [New Dependency] CI installs floating tool versions on the runner** — Major
- **Location:** .github/workflows/ci.yml:36-59 and 88-93
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The CI workflow adds executable third-party tooling whose versions are not fixed. The dylint step runs `cargo install cargo-dylint dylint-link` without either an exact version or `--locked`; the cargo-deny, rust-code-analysis-cli, and cargo-deb commands use `--locked` but do not constrain the tool release itself. `--locked` only reproduces the dependency resolution for whichever tool version Cargo selects, so a fresh or changed self-hosted runner can download a different executable and produce different lint, policy, complexity, or package results, while also expanding the supply-chain exposure between identical commits. The cargo-about command is correctly pinned and does not remove the issue in the other installs. Pin each tool to an explicitly reviewed version, retain `--locked`, and consider a checked-in tool manifest or verified preinstalled toolchain. Major severity is appropriate because these downloaded binaries execute in CI and can affect both security gates and build artifacts.

**[TOOL-F1] Package artifacts are uploaded without passing quality gates** — Major
- **Location:** .github/workflows/ci.yml:66
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The package job in .github/workflows/ci.yml constructs and uploads the .deb, but it has no needs relationship to either the quality or coverage job. GitHub Actions therefore schedules it independently and does not prevent the upload when quality checks such as clippy, portable compilation, dylint, cargo-deny, or the 100% coverage requirement fail. The package job's own successful build only proves that packaging succeeded; it does not establish that the repository-wide quality and supply-chain gates passed. This permits an artifact to be made available from a workflow whose required checks are failing, so packaging should depend on the required gates (for example, needs: [quality, coverage]) or be promoted through an equivalent gated job. The major severity is appropriate because this affects the trustworthiness of artifacts consumed from CI, although the current workflow uploads a CI artifact rather than directly publishing a release.

**[TOOL-S1] The package job executes untrusted pull-request code on a self-hosted runner** — Major
- **Location:** .github/workflows/ci.yml:66
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The package job is enabled for the workflow's pull_request trigger, runs on [self-hosted, linux], checks out the pull-request revision, and then executes repository-controlled shell scripts and Cargo operations. In particular, cargo +stable build --release --workspace --target "$GIWRI_TARGET" can execute build scripts and procedural macros from the checked-out workspace and its dependency graph; cargo-deb, cargo-about, and scripts/attributions.sh also process repository-controlled project data or code. A pull request can therefore cause arbitrary command execution in the persistent self-hosted runner's security context, including access to files, credentials, caches, and network resources available to that runner. The comments limiting the job to package construction do not isolate the build process or remove this execution risk. The concern is therefore valid at major severity. The package construction path should use a GitHub-hosted or disposable isolated runner without sensitive credentials and with appropriate network restrictions; any trusted packaging or privileged validation should be a separate job triggered only from protected refs after checks pass, without using pull_request_target to build untrusted source.

**[TOOL-S2] The cargo-deny gate does not cover the isolated lint workspace** — Major
- **Location:** Cargo.toml:15; lints/giwri_lints/Cargo.toml:10-11; .github/workflows/ci.yml:36-45
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (full-context)

The supply-chain coverage gap is real. Cargo.toml explicitly excludes lints/giwri_lints from the root workspace (lines 15-17), and lints/giwri_lints/Cargo.toml declares its own workspace (line 24). The standalone manifest directly depends on clippy_utils from rust-lang/rust-clippy at revision 9fca3bc9fc2bc83c60bde26d18ed68f11564b228 (line 13); the separate lint Cargo.lock records that package with a git source, while the root Cargo.lock contains no lint graph. deny.toml denies unknown git sources, but CI invokes cargo deny check only from the repository root (.github/workflows/ci.yml lines 40-43), so the excluded dependency graph is outside that cargo-deny run. It is nevertheless downloaded and built as CI tooling: scripts/dylint.sh runs cargo dylint --all from the root workspace metadata, and CI runs that step before cargo-deny. The pinned revision reduces moving-target risk but does not cause the root advisory, license, or source policies to apply to this separate graph. A separate cargo-deny invocation/configuration for the lint workspace, with an explicit reviewed policy for the pinned Clippy source, would close the gap. Major severity is appropriate because CI executes code from an unscanned dependency graph, although the pinned revision limits exploitability compared with an unpinned git dependency.

**[TOOL-M1] Packaging and cargo-deny license allowlists are not kept in lockstep** — Minor
- **Location:** deny.toml:14-28; packaging/about/about.toml:7-25
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (full-context)

The license policies are not actually in lockstep. `deny.toml:17-28` allows ten license identifiers, whereas `packaging/about/about.toml:10-27` repeats those entries and additionally accepts `Apache-2.0 WITH LLVM-exception`, `BSL-1.0`, and `MIT-0`. The attribution script invokes cargo-about with only `packaging/about/about.toml` (`scripts/attributions.sh:19-22`), so a dependency whose applicable license is one of those additional identifiers can pass attribution generation while remaining disallowed by cargo-deny. The CI jobs are independent: `cargo deny check` is in `quality` (`.github/workflows/ci.yml:40-43`), while attribution generation and package upload are in `package` (`.github/workflows/ci.yml:68-101`), with no `needs: quality` dependency. This is a real maintainability and supply-chain policy mismatch, though its impact is minor because it requires a future dependency/license change to surface. The lists should share a canonical source or be made identical; if the extra cargo-about entries are intentional, that distinction should be documented and package promotion should depend on the cargo-deny result.

**[TOOL-S5] The advisory policy does not explicitly deny unmaintained crates** — Minor
- **Location:** deny.toml:7
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (full-context)

`deny.toml` documents an intent to fail on unmaintained crates, but its `[advisories]` section only sets `version = 2` and `yanked = "deny"`; it does not declare an unmaintained-crate policy. Current cargo-deny versions default unmaintained advisories to errors, so this is not an immediate enforcement failure with the current tool behavior. Nevertheless, `.github/workflows/ci.yml` installs cargo-deny without a version pin, so enforcement relies on a tool default rather than the repository's declared policy and could change if cargo-deny changes that default. Adding `unmaintained = "all"` (or the intended narrower mode) and pinning the cargo-deny version would make the supply-chain gate deterministic. The impact is limited to policy drift and possible future CI weakening, so minor severity is appropriate.

**[TOOL-F3] The environment fallback lint misses a documented empty-value spelling** — Minor
- **Location:** lints/giwri_lints/src/lib.rs:262
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The concern is present in lints/giwri_lints/src/lib.rs. The documentation for is_empty_string_value lists Default::default() as a recognized empty-string spelling, but its ExprKind::Call implementation only accepts String::new() and OsString::new() by resolved path, or recursively examines a call with exactly one argument. Default::default() resolves to a zero-argument call and therefore returns false. As a result, std::env::var("KEY").unwrap_or(Default::default()) is not reported by ENV_EMPTY_FALLBACK, even though the fallback produces the type's empty default for String (and likewise for OsString). The issue is limited to a missed equivalent spelling rather than a failure of the existing named-constructor and unwrap_or_default checks, so minor severity is appropriate. The helper should identify the resolved Default::default implementation using type information (or an equivalent robust resolved-item/type check) and add a UI test covering the spelling.

**[TOOL-F2] The complexity report silently omits files and output failures** — Minor
- **Location:** tools/complexity/src/main.rs:158
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The concern is present in tools/complexity/src/main.rs. Directory traversal uses filter_map(Result::ok), so walkdir errors are discarded; read_to_string and syn::parse_file failures cause the Rust source file to be skipped; and each writeln! result is ignored. Consequently, the executable can exit successfully with an incomplete JSONL dataset or a truncated stream and provide no diagnostic. scripts/complexity.sh treats that stream as its base dataset and also documents that the report always exits 0, so the resulting report can silently undercount the workspace. This is an appropriate minor severity because the tool is explicitly report-only rather than a build gate, but traversal, input, parse, and output failures should be surfaced—at minimum by reporting skipped files and failing on an incomplete scan, with BrokenPipe handled separately only if opportunistic piping is intended.

---

## Specifications, Plans, and Example Workflows (SPEC)

Repository requirements, architecture and semantic specifications, roadmap and deferred concerns, milestone and process plans, and example projects demonstrating hermetic execution, least authority, and secret delivery.

### Validated Findings

**[SPEC-S1] Payload ownership invariant contradicts the documented /dev exception** — Major
- **Location:** agent-plans/2026-08-29-payload-user-identity-plan.md
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The plan contains a real contradiction in its security invariant. Section 3.1 states that every object GIWRI presents is owned by the payload's mapped uid, and the completion boundary repeats that ownership condition as the reason residual supplementary groups are permission-inert. The same section explicitly identifies the presented /dev nodes as root:root with mode 0666 and says they rely on the other permission class. For a final non-root payload, those nodes are therefore not owned by the payload uid, so the universal ownership premise is false even if their current mode makes supplementary groups irrelevant. The U1 class-exclusivity test also requires every presented object to be owned by the invoking uid and treats any exception as a finding, which conflicts with the documented /dev behavior. The invariant should be split by facility class: scopes, Runtime projections, and secret facilities should satisfy the owner-mapped or tested owner-only rule, while kernel-created facilities such as /dev and /proc should have an explicit group-independent access/device policy. U1/U5 and the completion boundary should require that class-specific proof. Major severity is appropriate because this affects the stated security proof and could admit a future group-sensitive facility without a clear acceptance criterion.

**[SPEC-S2] Trusted review verifier has no resource bounds for PR-controlled history** — Major
- **Location:** agent-plans/2026-08-29-plan-review-process-plan.md
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The proposed trusted verifier processes review histories supplied by the untrusted PR, but the plan specifies structural, hashing, citation, and shell-safety checks without specifying resource limits. The plan does impose a tentative maximum of 10 automated rounds before a Vigil/operator handoff and mentions a future max_review_rounds argument, but that limits recurrence policy rather than the size or complexity of each PR-controlled input. It does not bound the number or total bytes of round files, per-file JSON size, nesting depth, findings, evidence entries, or string lengths. The verifier is explicitly planned as shell plus jq and is required to reconstruct all rounds and validate complete JSON records, so a sufficiently large or deeply nested review directory can consume trusted runner CPU or memory and cause CI timeouts. Because this verifier is the merge-authority path under pull_request_target, the availability impact is material. The plan should define deterministic pre-parse and per-history limits, reject over-limit inputs with clear diagnostics, and ensure verification does not repeatedly reparse unbounded full history or recurse without a bound. Major severity is appropriate because an attacker-controlled PR can target the trusted validation job's availability.

**[SPEC-F1] No-source Runtime is documented as inherently unsandboxed** — Major
- **Location:** docs/authored-surface-schema.md
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The Runtime definition in docs/authored-surface-schema.md says that a Runtime without source means the "unsandboxed bootstrap/host realization". That wording makes the absence of a provider source appear to select both the userspace realization and the confinement mode. The same document separately describes payload paths under two execution contexts—"inside a kernel sandbox" and "under the unsandboxed bootstrap"—but does not define a source-less Runtime as compatible with either independently selected confinement mode. Consequently, an author or implementer can reasonably interpret a source-less Runtime as bypassing the kernel sandbox even when invocation or execution mode requests confinement. This conflates provider/userspace selection with kernel confinement and can change the filesystem and security boundary without an explicit authored or invocation-level indication. The severity is major because the ambiguity affects whether payloads execute inside the documented sandbox. The wording should identify the source-less case as the weak bootstrap/host userspace realization and state separately that confinement is selected by execution mode; a small matrix for source-less versus OCI-backed Runtimes and sandboxed versus --unsandboxed execution would make the contract unambiguous, including the OCI-under---unsandboxed refusal rule if that is the settled behavior.

**[SPEC-M1] Coverage policy has conflicting region requirements** — Minor
- **Location:** CLAUDE.md: Repository authority; README.md: Development; agent-plans/2026-08-27-m2.2-oci-runtime-provider-plan.md: O8
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The repository documentation presents incompatible coverage contracts. CLAUDE.md describes a 100% line/function gate with a documented temporary region threshold of 99% due to an LLVM instrumentation artifact, and the OCI runtime provider plan reports 99.28% regions as green. README.md's development instructions still state that 100% line, function, and region coverage is required, which would classify the same 99.28% result as failing. Contributors consulting these locations can therefore reach different conclusions about whether the reported gate passes. The underlying issue is a documentation inconsistency rather than a code defect, so minor severity is appropriate. The README and plan should explicitly use the same authoritative threshold and document the temporary exception and restoration condition if it remains intentional.

**[SPEC-M2] New deferred-work entry is missing the required status field** — Minor
- **Location:** DEFERRED.md: Cast-escape-hatch justification-audit lint
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The new `## Cast-escape-hatch justification-audit lint (2026-08-30)` entry in `DEFERRED.md` includes `Deferred from`, `What`, `Why deferred`, and `Prerequisite`, but it has no `- **Status:** ...` line. The file's format comment explicitly requires every deferred entry to include `Status: Pending | Completed | Cancelled`, and the preceding entries follow that structure. Because the new entry is currently an open deferred item, `- **Status:** Pending` is the appropriate addition. The omission is introduced by this change and is a minor documentation/schema consistency issue that can impede simple automated parsing and status review.

---

## Decomposition Strategy

The PR was split into 6 subsystem(s): **CLI Commands and User-Facing Execution** (21 files), **Definition Model and Runtime Source** (16 files), **Execution and Runtime Providers** (27 files), **Sandbox Isolation and Least Authority** (12 files), **Workspace, Supply Chain, and Developer Tooling** (37 files), **Specifications, Plans, and Example Workflows** (53 files).

Decomposed the 166-file change by runtime responsibility and consumer-facing boundaries: CLI, definition/modeling, execution/runtime realization, sandbox isolation, and engineering/tooling infrastructure. Documentation, plans, and examples remain together as the cross-cutting specification and validation surface; workspace-only manifests are grouped with build tooling.

---

## Pipeline Details

**Validation mode:** pre-injected context
**Fallback re-dispatches:** 4 of 26 claims (15%)
**Auditor routing mode:** default merged pre-read
**Planner attempts:** 0
**Planner failures:** 0
**Planner terminal failures:** 0
**Routing branches:** merged-pre-read=6
**Merged RoD confidence:** high=0, medium=0, low=0
**Review limitations:** 3
**Recommendations:**
- Rerun with --cascade-routing for broader auditor context
**Dismissed claims:** 2 of 26 (8%) — see dismissed-claims.md for details

| Phase      | Cost | Agents | Time  |
|------------|------|--------|-------|
| **Total**  | —    | 30     | 4m 5s |
|            |      |        |       |
| Validators | —    | 30     | 4m 5s |

*2,773,726 input + 33,993 output tokens, 2,076,160 cache read, 0 cache write*
