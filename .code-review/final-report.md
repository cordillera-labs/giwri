# Code Review — Final Report

**PR:** #40 by @AlexSCFraser
**Branch:** code-review-pr-40
**Reviewed:** 8f02d24964 (branch tip) against af99149d1f (merge base with origin/main)
**Merge Base:** `af99149d1f0ed047fe43c08d8c03e13f3285b3ac`
**Date:** 2026-08-30
**Files changed:** 164

## Executive Summary

This PR needs changes before merge. Validation confirmed 19 finding(s), including 1 critical and 13 major issue(s), so the risk is not limited to auditor noise.

Validation summary: 19 validated, 4 fallback redispatch, 5 review limitations.

Recommendation: needs changes before merge.

- **[SHI-S1]** A user-controlled helper can spoof the availability probe and bypass isolation (Sandbox and Host Integration) — Critical
- **[CWD-F1]** Event-stream write failures are silently ignored (CLI Workflows and Diagnostics) — Major
- **[CDD-F1]** Public canonical-object constructor permits duplicate members (Core Domain and Definitions) — Major
- **[CDD-F2]** Integral reader saturates large JSON numbers into a false i64 (Core Domain and Definitions) — Major
- **[DSH-F1]** Decoder accepts non-canonical control characters and negative zero (Durable Storage and History) — Major
- **[ERE-F2]** AttemptCoordinates permits contradictory first-attempt metadata (Execution and Recovery Engine) — Major
- **[ERE-F1]** Safe ambiguous retry can reuse the exhausted ordinal (Execution and Recovery Engine) — Major
- **[ERE-F3]** Harvested symlink evidence is stored in the file-content domain (Execution and Recovery Engine) — Major
- **[ERE-S1]** Terminal records can be admitted without an authorized Waking (Execution and Recovery Engine) — Major
- **[SHI-F2]** The Linux-only helper binary is still compiled on non-Linux targets (Sandbox and Host Integration) — Major
- **[SHI-F1]** Nested scopes can fail when a parent is mounted before its child (Sandbox and Host Integration) — Major
- **[SHI-S2]** Scope source validation and binding are vulnerable to path races (Sandbox and Host Integration) — Major
- **[WPV-M3]** Roadmap declares M2 implemented despite documented unfulfilled gates (Workspace Plans and Verification) — Major
- **[WPV-M2]** Architecture-check method exemption admits arbitrary local `commit` calls (Workspace Plans and Verification) — Major

**Validated findings by severity:**
- Critical: 1
- Major: 13
- Minor: 5
- Trivial: 0

## Review Limitations

> These are review-quality caveats, not code findings.

### Default pre-read omitted part of the subsystem context
- **Subsystem:** CLI Workflows and Diagnostics
- **Type:** default-pre-read-truncated
- **Mode:** default-pre-read
- **Details:** Merged pre-read was kept as the default cost tier; omitted files were not reviewed by read-on-demand tools.
- **Recommendation:** Rerun with --cascade-routing for broader auditor context

### Default pre-read omitted part of the subsystem context
- **Subsystem:** Core Domain and Definitions
- **Type:** default-pre-read-truncated
- **Mode:** default-pre-read
- **Details:** Merged pre-read was kept as the default cost tier; omitted files were not reviewed by read-on-demand tools.
- **Recommendation:** Rerun with --cascade-routing for broader auditor context

### Default pre-read omitted part of the subsystem context
- **Subsystem:** Durable Storage and History
- **Type:** default-pre-read-truncated
- **Mode:** default-pre-read
- **Details:** Merged pre-read was kept as the default cost tier; omitted files were not reviewed by read-on-demand tools.
- **Recommendation:** Rerun with --cascade-routing for broader auditor context

### Default pre-read omitted part of the subsystem context
- **Subsystem:** Execution and Recovery Engine
- **Type:** default-pre-read-truncated
- **Mode:** default-pre-read
- **Details:** Merged pre-read was kept as the default cost tier; omitted files were not reviewed by read-on-demand tools.
- **Recommendation:** Rerun with --cascade-routing for broader auditor context

### Default pre-read omitted part of the subsystem context
- **Subsystem:** Sandbox and Host Integration
- **Type:** default-pre-read-truncated
- **Mode:** default-pre-read
- **Details:** Merged pre-read was kept as the default cost tier; omitted files were not reviewed by read-on-demand tools.
- **Recommendation:** Rerun with --cascade-routing for broader auditor context

---

## Core Domain and Definitions (CDD)

Foundational identities, principals, records, time, trees, and authored document/graph definitions. These files establish the domain types and normalization rules consumed by storage, history, execution, and CLI layers.

### Validated Findings

**[CDD-F1] Public canonical-object constructor permits duplicate members** — Major
- **Location:** crates/giwri-definition/src/canonical_json.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

CanonicalJson::object_of_distinct_members is public in crates/giwri-definition/src/canonical_json.rs, accepts an arbitrary Vec<(String, Self)>, and only sorts the members; it does not check for duplicate names. The internal Value::Object can therefore contain repeated keys, and to_canonical_bytes() writes every pair verbatim. This violates the module's documented invariant that object member names are distinct and allows callers to produce bytes such as {"a":1,"a":2}, even though parse() rejects duplicate-key JSON through CanonicalJson::object. Because CanonicalJson is a foundational identity-bearing type and the public infallible constructor bypasses the invariant, major severity is appropriate. The constructor should remain crate-private/internal or become fallible and delegate to CanonicalJson::object; any infallible helper should not be exposed as a public construction boundary.

**[CDD-F2] Integral reader saturates large JSON numbers into a false i64** — Major
- **Location:** crates/giwri-definition/src/canonical_json.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

CanonicalJson::integral in crates/giwri-definition/src/canonical_json.rs checks only whether the stored f64 has zero fractional part, then casts it directly to i64. Rust's float-to-integer cast saturates out-of-range finite values, so an integral value such as 1e20 is returned as Some(i64::MAX), while a sufficiently negative value is returned as Some(i64::MIN), rather than being rejected or reported as unavailable. The parser reaches this state because exponent-form JSON is passed to CanonicalJson::number, which accepts any finite f64 without an i64-range check. Thus authored JSON can silently change a numeric field when callers use integral(). The major severity is appropriate because this is a lossy, silent value interpretation at a shared canonical-value boundary. integral() should perform a checked range conversion and return None (or expose a typed conversion error), with boundary tests around both i64 limits and large exponent values.

**[CDD-F3] Pre-epoch millisecond conversion misses i64::MIN** — Minor
- **Location:** crates/giwri-core/src/time.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The pre-epoch conversion in crates/giwri-core/src/time.rs is off by one at the negative bound. utc_millis first saturates any Duration whose millisecond magnitude exceeds i64::MAX to i64::MAX, then the Before branch computes -magnitude. Consequently, an offset of i64::MAX + 1 milliseconds (which is representable as a Duration/SystemTime offset) returns -i64::MAX instead of the mathematically correct saturated i64::MIN. The After branch is correctly saturated, but the signed range is asymmetric. Handle the Before case explicitly by returning i64::MIN when the millisecond magnitude exceeds i64::MAX, and add a regression test for an offset of i64::MAX as u64 + 1 milliseconds. Minor severity is appropriate because this affects only an extreme pre-epoch timestamp and does not cause ordinary conversions to fail.

**[CDD-M1] Vocabulary tables are not actually exhaustive** — Minor
- **Location:** crates/giwri-definition/src/authority_envelope.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The concern is valid. In crates/giwri-definition/src/authority_envelope.rs, each vocabulary is represented by a fixed-size array, but Rust checks only the array's declared length; it does not verify that the entries correspond one-for-one with all variants of the associated enum. The keyword function searches the table and returns an empty string when the value is absent, so a newly added ClockQuality, PrincipalKind, SelectionSource, Assurance, or Interface variant could compile without a table update and be serialized as an empty vocabulary string. The current every_vocabulary_variant_has_a_spelling test iterates the tables themselves, so it would also pass while an enum variant is omitted. This can produce a canonical envelope containing an empty vocabulary value rather than failing at the extension point. The appropriate severity is minor because the issue is latent and requires adding a new enum variant, but it weakens a stated compile-time invariant and can affect canonical identity. Exhaustive match-based encoders, or generated enum/table definitions, should make omissions a compile error; at minimum, unmapped values should be represented by a typed encoding error and tests should enumerate the enum variants independently of the tables.

---

## Durable Storage and History (DSH)

Object storage, registries, durability and recovery semantics, historical records, lore persistence, and legacy migration. These files collectively define how records are encoded, persisted, validated, queried, and migrated across revisions.

### Validated Findings

**[DSH-F1] Decoder accepts non-canonical control characters and negative zero** — Major
- **Location:** crates/giwri-history/src/record_body.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The concern is valid. In crates/giwri-history/src/record_body.rs, Scanner::string handles every unescaped character other than quote and backslash with `value.push(other)`, and it has no rejection for U+0000..U+001F. Consequently raw tab and newline bytes inside a JSON string are accepted and decoded directly, even though BodyWriter's CanonicalJson encoder emits them as \t and \n. This permits a non-canonical body spelling to reach typed consumers, including the optional authority message field. Scanner::whole_number likewise accepts an optional minus followed by digits and parses the complete spelling as i64; there is no special case for `-0`, so it is admitted as zero despite the writer emitting `0`. Because BodyReader::body and the higher-level history decoding use this scanner, these alternate spellings can be accepted as valid record bytes and undermine the canonical-byte/CAS and auditability invariant. The appropriate fix is to reject raw control characters in string scanning and reject the exact negative-zero spelling before parsing, with regression tests for raw tab/newline and `-0` plus canonical forms. Major severity is appropriate because this affects the integrity of the persisted canonical representation rather than merely diagnostics or presentation.

---

## Execution and Recovery Engine (ERE)

Capture, activation, scheduling, waking, execution records, input resolution, materialization, projections, publishing, terminal state, and execution-view assembly. The grouped plans and semantics documentation describe the behavioral changes implemented by this crate.

### Validated Findings

**[ERE-F2] AttemptCoordinates permits contradictory first-attempt metadata** — Major
- **Location:** crates/giwri-exec/src/activation.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

AttemptCoordinates::after in crates/giwri-exec/src/activation.rs accepts any u32 ordinal while always setting previous to Some(previous). Therefore AttemptCoordinates::after(0, waking) constructs a state that simultaneously identifies ordinal zero and follows another Waking. ActivationPlan::at then copies that unchecked value into the plan without validation. The existing tests cover only the valid ordinal-one case and do not enforce the invariant. This allows malformed first-attempt metadata to reach Waking construction/encoding; the coordinate API should enforce that ordinal zero has no predecessor and that every nonzero ordinal has one, preferably through a checked constructor or validation in the plan boundary and decode path. The issue is major because it can persist contradictory retry relationships in durable execution history and impair reconstruction.

**[ERE-F1] Safe ambiguous retry can reuse the exhausted ordinal** — Major
- **Location:** crates/giwri-exec/src/ambiguous.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The concern is valid. In crates/giwri-exec/src/ambiguous.rs, ReplayDecision::of maps every AmbiguousRetry::Safe value to ReplayPermission::Fenced and computes the successor ordinal with saturating_add(1). For an ambiguous Waking at ordinal u32::MAX, the returned permission is therefore Fenced(AttemptCoordinates::after(u32::MAX, waking_id)), and both replays() and fencing() continue to indicate that automatic replay is allowed. The test the_successor_follows_the_recorded_attempt_ordinal explicitly exercises this boundary and asserts the saturated ordinal, but does not assert that replay stops; its comment describes stopping while the implementation still authorizes a successor. The successor may have a distinct previous_waking ID, but it has no strictly greater representable ordinal, so repeated recovery can produce a chain of attempts sharing the exhausted ordinal and violates the stated ordinal progression invariant. Overflow should be handled as an exhausted/blocked decision, for example by using checked_add(1) and returning a non-replaying permission when it yields None, with a test asserting replays() is false at u32::MAX.

**[ERE-F3] Harvested symlink evidence is stored in the file-content domain** — Major
- **Location:** crates/giwri-exec/src/exec_records.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The issue is present in `crates/giwri-exec/src/exec_records.rs`. `harvest_evidence` preserves every non-directory candidate through `preserve_leaf`, and `preserve_leaf` always calls `store.preserve(DigestDomain::FileContent, &bytes)`. However, symlink entries are read by `leaf_content` as their raw unresolved target bytes and are classified as `TreeEntryKind::Symlink`; the capture-side identity contract uses the entry kind's child domain for such values. Consequently, a harvested symlink is recorded with kind `Symlink` but its value digest is in the file-content domain rather than the symlink-target domain. Since the digest domain is part of content identity, the harvested value does not match the identity expected for a symlink and can be rejected or misinterpreted by consumers that use the entry kind to materialize or validate it. The existing test checks the symlink target bytes but not the digest domain. `preserve_leaf` should select the domain from the observed entry kind, using the symlink-target domain for symlinks and the appropriate file/executable domain for other leaf kinds, with a regression assertion for a harvested symlink's domain. The major severity is appropriate because this can make changed symlink evidence unusable despite successful harvesting and recording.

**[ERE-S1] Terminal records can be admitted without an authorized Waking** — Major
- **Location:** crates/giwri-exec/src/exec_records.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (full-context)

The issue exists in crates/giwri-exec/src/exec_records.rs:1573-1610. record_terminal checks only result/fate consistency, referenced-content presence, and then admits the WakingResult and optional fate; it never looks up result.waking() or requires proof that the corresponding Waking record was admitted. WakingResult::new is public and accepts arbitrary WakingId and ActivationId (lines 842-868), while ActivationResolution::new and TerminalDisposition::new are also public. The module's own test at lines 2327-2342 constructs a result with a freshly generated WakingId, does not call record_waking, and successfully records a resolved terminal group, demonstrating that the registry accepts the impossible history. The generic RecordRegistry admission layer only enforces preserved bodies and RecordId-to-digest integrity, not relationships between record families. Full frontier reconstruction does later detect a missing Waking in instance_recovery.rs:610-623 and returns UnauthorizedExecution, so this is not silently accepted by that particular recovery path; however, the invalid records have already become authoritative and lower-level readers such as recorded_family can expose them. The authorization invariant should be enforced at record_terminal by requiring an admitted Waking or registry-backed authorization proof and checking its WakingId, ActivationId, and attempt coordinates against the result. Major severity is appropriate because this permits durable forged execution history and bypasses the stated launch-authorization boundary.

**[ERE-M1] [New Dependency] Additions expand the crate dependency surface** — Minor
- **Location:** crates/giwri-exec/Cargo.toml
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The concern is valid. crates/giwri-exec/Cargo.toml adds tempfile.workspace = true under [dev-dependencies], making tempfile a direct external dependency for this crate's test/build surface. Because it is a dev-dependency, it does not enter production artifacts, and the internal workspace dependencies are implementation edges rather than the newly introduced external supply-chain edge. The addition is reasonable if the filesystem and materialization tests require isolated temporary directories, but it should still be included in dependency review and covered by the workspace lockfile and CI policy. The original minor severity is appropriate.

---

## Sandbox and Host Integration (SHI)

Sandbox availability, namespace isolation, helper protocol and supervision, installation and packaging, unsandboxed fallback, kernel/package tests, and host integration policy.

### Validated Findings

**[SHI-S1] A user-controlled helper can spoof the availability probe and bypass isolation** — Critical
- **Location:** crates/giwri-sandbox/src/installation.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (full-context)

The concern is valid and remains critical. HelperSearch::resolve in crates/giwri-sandbox/src/installation.rs:355-381 accepts any absolute existing regular file supplied through GIWRI_SANDBOX_HELPER and any existing helper in the development layout, recording the result as Override or Development. HelperOrigin::is_confinable() correctly reports that those origins are not confinable, but that metadata is not enforced: crates/giwri-cli/src/awaken_command.rs:135-146 ignores the origin and constructs LinuxNamespaceSandbox from only installed.path(). The CLI then selects that sandbox based only on the probe result. availability.rs:92-96 treats a successful SandboxHandle::wait with TerminalOutcome::Exited { code: 0 } as Available. boundary.rs:164-169 decodes the helper's stdout and converts a readable Exited report into a terminal outcome without checking that the helper actually performed namespace setup or even that its process exit status agrees with the report. Thus an executable override or writable development-layout replacement can emit the expected protocol header and an Exited 0 report during the no-payload probe, causing the CLI to select it as LinuxNamespaces; the same malicious helper can then execute the requested payload without creating the kernel boundary. The build fingerprint protects protocol compatibility, not executable authenticity. A writable helper can also be replaced between probing and a later launch, so a successful probe does not bind the later execution to the profiled packaged binary. Production selection should require the fixed packaged path or authenticate a root-owned, non-user-writable helper and reject mutable or symlinked overrides. Development helpers should be an explicit insecure mode that cannot satisfy the production availability gate, and the probe should run only after helper provenance has been authenticated.

**[SHI-F2] The Linux-only helper binary is still compiled on non-Linux targets** — Major
- **Location:** crates/giwri-sandbox/Cargo.toml:11
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The concern is valid. crates/giwri-sandbox/Cargo.toml declares giwri-sandbox-helper as an unconditional [[bin]] target, while landlock and nix are available only under target.'cfg(target_os = "linux")'. The helper implementation uses those Linux-only crates unconditionally, so compiling the binary on a non-Linux target cannot resolve its imports. The cfg-gated library modules do not affect separately declared binary targets. This contradicts the manifest comment promising that non-Linux workspace builds can compile the crate's portable isolation vocabulary. The issue is major because commands such as cargo check --workspace --all-targets fail on non-Linux hosts; the helper target or implementation needs matching target gating, such as a Linux-only implementation plus a non-Linux stub or an appropriately gated Cargo target.

**[SHI-F1] Nested scopes can fail when a parent is mounted before its child** — Major
- **Location:** crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (full-context)

The helper has an order-dependent mount construction bug in crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs. build iterates spec.scopes() in the supplied order (lines 269-271), and bind_scope immediately creates the target path, performs the bind, and remounts read-only (lines 305-349). If an existing directory scope such as /app is mounted read-only before a nested scope /app/out whose target directory is not already present in the parent source, the child’s create_dir_all/File::create at lines 315-321 runs through the read-only mount and can fail with EROFS. SandboxSpec::validate (lines 420-442) rejects duplicate/root scopes but does not reject nested scopes, so this is a valid specification rather than an invalid-input case. The issue is also relevant to the execution-view contract: view assembly explicitly permits settled nested refinements and sorts scopes broadest-first at crates/giwri-exec/src/view_assembly.rs:509, and waking conversion preserves that order at crates/giwri-exec/src/waking.rs:119. The concrete auditor example is imprecise: the current kernel test uses /in and /out, while the /app nesting appears in view-assembly tests, and assembled fresh child directories may already exist in the parent source. That does not remove the helper defect, because independently valid ScopeGrant values can use distinct existing host paths for a parent and nested view path, leaving the child target absent after the parent bind. Mount-point creation should be made independent of read-only remounts: pre-create all required target nodes before binding/remounting, or perform the bind topology in a safe depth-aware phase and apply read-only remounts only after all targets are materialized. This is a major correctness issue because a valid nested authorization can fail during sandbox setup based on scope order.

**[SHI-S2] Scope source validation and binding are vulnerable to path races** — Major
- **Location:** crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The concern is valid. In crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs, bind_scope first resolves and inspects the source with fs::metadata(source), which follows symlinks, but later passes the original source path to mount. The target type and preparation are also based on that earlier metadata result: directories get a directory target and non-directories get a file target. Between metadata, target creation, and the mount call, an attacker able to modify the source path or its symlink components can replace the resolved object or redirect traversal. The bind can therefore attach an object different from the one inspected and authorized, including a path outside the intended scope. The comment explicitly chooses symlink-following semantics but does not stabilize the resolution or revalidate the object. The issue is a major sandbox boundary problem because it can turn an authorized scope grant into unintended host reachability. Remediation should use stable descriptor/openat-style resolution and a descriptor-based bind where supported, or otherwise enforce a clear symlink policy with canonicalization and immediate revalidation, together with a race-focused test.

**[SHI-M1] [New Dependency] Adds direct landlock and nix dependencies** — Minor
- **Location:** crates/giwri-sandbox/Cargo.toml:20
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The new crate declares direct dependencies on the external `landlock` and `nix` crates in `crates/giwri-sandbox/Cargo.toml:20-21`. Although both entries correctly use workspace-managed versions and are gated to Linux, they still expand the workspace's dependency, supply-chain, version-resolution, and maintenance surface for Linux builds. The target gating limits non-Linux compilation impact but does not remove the need to review the selected versions/features against the workspace MSRV and supported Linux kernels, or to ensure CI covers both the Linux implementation and non-Linux target gating. This is a real maintainability concern, appropriately assessed as minor rather than a functional defect.

---

## CLI Workflows and Diagnostics (CWD)

Command-line parsing, execution and document loading, capture/publish/awaken/ritual/why workflows, identity and provenance presentation, error codes, and user-facing warning/error reports.

### Validated Findings

**[CWD-F1] Event-stream write failures are silently ignored** — Major
- **Location:** crates/giwri-cli/src/awaken_command.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The concern is present in crates/giwri-cli/src/awaken_command.rs: write_event constructs the NDJSON envelope and executes writeln!(out, "{rendered}") through `let _ =`, discarding any io::Error. Both ActivationDecider::decide and skip call write_event and then return Ok, so a failed event write cannot reach traverse or run_observed as an execution error. Traversal may therefore continue to later Summons, render its terminal payload, and return success even though the requested event stream was only partially delivered. This is a major reliability issue for the --events contract because downstream consumers cannot distinguish a complete authoritative stream from one truncated by a broken pipe or other output failure. The write result should be propagated through write_event, decide, and skip, with the top-level command reporting the failure; if broken pipes are intentionally tolerated, that policy should be explicit rather than silently producing success.

---

## Workspace Plans and Verification (WPV)

Workspace metadata, dependency wiring, deferred decisions, cross-cutting implementation plans, engineering guidance, roadmap, and architecture-check scripts.

### Validated Findings

**[WPV-M3] Roadmap declares M2 implemented despite documented unfulfilled gates** — Major
- **Location:** docs/roadmap.md:2
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (full-context)

The completion wording is materially overbroad. `docs/roadmap.md:96` states that the rest of the original M2 list is implemented, including sandboxed execution and the execution guarantees, while the same roadmap requires basic resource/concurrency ceilings for V1 (`docs/roadmap.md:32`). The frozen execution document records that the sandbox has a real `setrlimit` seam but the executor currently supplies no ceilings, so only the wall-clock timeout is enforced. The coordination wrap-up independently lists the resource-ceiling seam, native sandbox validation blocked by `apparmor_restrict_unprivileged_userns`, and tier-3 power-loss validation as known gaps. The reviewed tree also preserves these as pending in `DEFERRED.md`: device-level power-loss validation and clean-host AppArmor kernel-behavior validation. The implementation code and lower-level tests may therefore be present, but the promised resource enforcement and the required durability/sandbox validation are not complete or established. Because these are explicit V1/M2 correctness, resource-safety, isolation, and durability commitments, leaving the authoritative milestone statement unqualified can cause an incorrect release-readiness interpretation; major severity is appropriate. The roadmap should distinguish implemented code from validated/available guarantees, link the pending gates, and avoid presenting M2 as fully complete until those gates are satisfied or explicitly removed from scope.

**[WPV-M2] Architecture-check method exemption admits arbitrary local `commit` calls** — Major
- **Location:** scripts/architecture-check.sh:58
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The concern is valid. In scripts/architecture-check.sh, the sed rule `s/\.commit\(/.<exempt-method>(/gI` masks every case-insensitive textual `.commit(` occurrence before the remaining line is scanned. It does not establish that the receiver is a third-party backend object, so a GIWRI-local type or ordinary local value with a `commit` method call is exempted just like an approved adapter call. Consequently, the architecture check can pass source containing an in-repository `commit` method invocation even though the surrounding policy says this persistence terminology is forbidden. The existing residue scan prevents a second occurrence on the same line from being hidden, but it does not address this false negative. The severity is major because this is a direct bypass of a blocking architecture check. The exemption should be narrowed to explicitly approved call forms or locations, and the test fixtures should include a locally declared `commit` method and call that must fail.

**[WPV-M1] [New Dependency] Additions expand the workspace supply-chain and build surface** — Minor
- **Location:** Cargo.toml:33
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

Cargo.toml adds three new direct workspace dependencies: landlock, nix, and redb. The nix declaration also enables eight feature groups (sched, mount, process, resource, signal, user, hostname, and fs), and Cargo.lock records the associated transitive packages. These additions are used by the new giwri-sandbox and giwri-store crates, so the supply-chain and build surface genuinely grows even though workspace dependencies are not automatically compiled into every crate; individual members must opt into them. The dependency declarations provide version ranges but no local rationale for the selected nix capabilities or an explicit supported-platform boundary. A concise rationale and dependency/version review policy would improve future maintenance and make changes to this security- and persistence-sensitive surface visible. Minor severity is appropriate because the dependencies are needed by landed functionality and the issue is governance/documentation risk rather than a demonstrated runtime defect.

---

## Decomposition Strategy

The PR was split into 6 subsystem(s): **Core Domain and Definitions** (29 files), **Durable Storage and History** (49 files), **Execution and Recovery Engine** (28 files), **Sandbox and Host Integration** (25 files), **CLI Workflows and Diagnostics** (21 files), **Workspace Plans and Verification** (12 files).

The changes form six functional areas: domain definitions, persistence/history, execution, sandbox integration, CLI workflows, and workspace-level planning/tooling. The crate boundaries reinforce these groupings, while tightly coupled interfaces, implementations, tests, and relevant documentation are kept together; broad project plans and root configuration remain in a dedicated integration subsystem.

---

## Pipeline Details

**Validation mode:** pre-injected context
**Fallback re-dispatches:** 4 of 19 claims (21%)
**Auditor routing mode:** default merged pre-read
**Planner attempts:** 0
**Planner failures:** 0
**Planner terminal failures:** 0
**Routing branches:** merged-pre-read=6
**Merged RoD confidence:** high=0, medium=0, low=0
**Review limitations:** 5
**Recommendations:**
- Rerun with --cascade-routing for broader auditor context

| Phase      | Cost | Agents | Time    |
|------------|------|--------|---------|
| **Total**  | —    | 30     | 10m 54s |
|            |      |        |         |
| Surveyor   | —    | 1      | 1m 41s  |
| Auditors   | —    | 6      | 4m 15s  |
| Validators | —    | 23     | 4m 56s  |

*7,785,591 input + 100,439 output tokens, 6,337,792 cache read, 0 cache write*
