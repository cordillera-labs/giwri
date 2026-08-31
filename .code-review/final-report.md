# Code Review — Final Report

**PR:** #40 by @AlexSCFraser
**Branch:** code-review-pr-40
**Reviewed:** 4402b023ea (branch tip) against af99149d1f (merge base with origin/main)
**Merge Base:** `af99149d1f0ed047fe43c08d8c03e13f3285b3ac`
**Date:** 2026-08-30
**Files changed:** 218

## Executive Summary

This PR needs changes before merge. Validation confirmed 24 finding(s), including 1 critical and 14 major issue(s), so the risk is not limited to auditor noise.

Validation summary: 24 validated, 2 dismissed, 4 fallback redispatch, 6 review limitations. Dismissed claims were excluded from the final findings and should not drive the merge recommendation.

Recommendation: needs changes before merge.

- **[SHI-S1]** Untrusted helper paths can bypass the claimed isolation boundary (Sandbox and Host Integration) — Critical
- **[CDD-S1]** ProjectPath bindings bypass the reserved engine-private root (Core Domain and Definitions) — Major
- **[DSH-F1]** establish_grimoire accepts a non-root or mismatched root (Durable Storage and History) — Major
- **[DSH-S1]** Registry admissions are not checked against the record digest domain (Durable Storage and History) — Major
- **[DSH-F2]** The decoder accepts non-canonical object member order (Durable Storage and History) — Major
- **[ERE-F3]** The recorded execution envelope drops resolved-view semantics (Execution and Recovery Engine) — Major
- **[ERE-F1]** Terminal groups do not validate or preserve resolution references (Execution and Recovery Engine) — Major
- **[ERE-F2]** Harvested symlinks are preserved in the file-content domain (Execution and Recovery Engine) — Major
- **[ERE-S1]** Terminal authorization does not bind a decoded Waking to its registry key (Execution and Recovery Engine) — Major
- **[SHI-F1]** Recursive read-only remount disables writable nested scopes (Sandbox and Host Integration) — Major
- **[SHI-S2]** The helper does not validate decoded requests before mounting them (Sandbox and Host Integration) — Major
- **[SHI-F2]** A reportless helper termination is recorded as a payload outcome (Sandbox and Host Integration) — Major
- **[WPV-M5]** Canonical review skill is resolved from an external sibling path (Workspace Plans and Verification) — Major
- **[WPV-M4]** Sandbox spike reports all criteria satisfied despite explicit failures and caveats (Workspace Plans and Verification) — Major
- **[WPV-M2]** Architecture-check method exemption admits arbitrary local `commit` calls (Workspace Plans and Verification) — Major

**Validated findings by severity:**
- Critical: 1
- Major: 14
- Minor: 9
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

### Default pre-read omitted part of the subsystem context
- **Subsystem:** Workspace Plans and Verification
- **Type:** default-pre-read-truncated
- **Mode:** default-pre-read
- **Details:** Merged pre-read was kept as the default cost tier; omitted files were not reviewed by read-on-demand tools.
- **Recommendation:** Rerun with --cascade-routing for broader auditor context

---

## CLI Workflows and Diagnostics (CLI)

Command-line entry points, user-facing workflows, error/reporting infrastructure, provenance output, and CLI integration tests.

### Validated Findings

**[CLI-M1] [New Dependency] tempfile is promoted to a runtime dependency** — Minor
- **Location:** crates/giwri-cli/Cargo.toml:25
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The change removes tempfile from [dev-dependencies] and adds it to [dependencies] in crates/giwri-cli/Cargo.toml. This is a real production dependency change: the accompanying comment states that awaken uses TempDir to stage a private execution workspace and relies on its drop behavior for cleanup, so the dependency is needed by runtime code rather than tests alone. Promoting it increases the CLI's resolved and shipped dependency/supply-chain surface and should be treated as an intentional packaging and reproducibility decision. The concern is minor because the dependency is directly justified by the runtime cleanup requirement; retain it if TempDir is the required guarantee, and document or validate the production dependency as part of package review.

**[CLI-F3] Event-stream write failures are silently ignored** — Minor
- **Location:** crates/giwri-cli/src/awaken_command.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The concern is valid. In crates/giwri-cli/src/awaken_command.rs, write_event constructs an event and then explicitly discards the result of writeln!(out, ...). Both ActivationDecider::decide and skip call write_event and return Ok afterward, so a broken stdout pipe or any other sink error cannot reach traverse or run. The command may therefore report a successful or otherwise authoritative execution while its NDJSON stream is truncated. The issue is appropriately minor because it affects event delivery and observability rather than the execution records or disposition itself. write_event should return io::Result<()>, and decide/skip should propagate that failure through the existing ExecError path so output failure makes the invocation fail.

**[CLI-F1] Awaken payload reports invocation arguments instead of effective entries** — Minor
- **Location:** crates/giwri-cli/src/awaken_command.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The payload's `entries` field is populated from the raw `entry` slice (`entry.to_vec()`), while traversal receives a deduplicated `BTreeSet` and is responsible for automatic selection. Consequently, when a Ritual has one declared entry and the caller supplies no `--entry`, traversal can visit and execute that entry but the terminal payload reports `entries: []`. Repeated duplicate `--entry` values have the inverse mismatch: traversal executes the entry once because the set deduplicates it, while the payload preserves duplicates. The visit list shows what was visited but does not provide the effective selected-entry set directly, so machine consumers cannot use `entries` as a reliable account of the entries selected for execution. The concern is therefore valid and minor because execution itself is not changed, but the machine-readable diagnostic is misleading. The payload should be built from the resolved/effective entry selection (with raw arguments retained separately only if that distinction is intentional), and tests should cover implicit single-entry selection and duplicate arguments.

**[CLI-F2] Execution commands bypass configured Capture warnings** — Minor
- **Location:** crates/giwri-cli/src/execute.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The concern is present in crates/giwri-cli/src/execute.rs. The shared project configuration path calls load_project followed by capture_warnings only after document-command resolution, so it applies to validate, inspect, and static why. The execution-surface branches return earlier: awaken initializes an empty warning vector and only receives warnings produced by awaken_command, while capture and publish call their command runners and pass Vec::new() to report_error on failure. Thus Capture-boundary warnings derived from giwri.toml, including inert include/exclude narrowing warnings, are not rendered or included in success or error envelopes for these commands. This is a minor diagnostics/reporting issue because execution and exit status remain unaffected, but configured warnings can be silently lost. The fix is to load the applicable project configuration for commands whose --project denotes the project root, derive capture_warnings, print them in human mode, and carry them through both success and error rendering where that configuration is part of the command contract.

---

## Core Domain and Definitions (CDD)

Foundational domain types, identity and record primitives, canonicalization, authored documents, graph/ritual definitions, planning structures, and protocol-facing definitions.

### Validated Findings

**[CDD-S1] ProjectPath bindings bypass the reserved engine-private root** — Major
- **Location:** crates/giwri-core/src/authority.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The concern is valid. In crates/giwri-core/src/authority.rs, AuthorityTarget::class returns Delegable for every ProjectPath, and WorkflowBinding::new accepts every ProjectPath without consulting EnginePrivateRoot::classifies. The same file explicitly classifies .giwri itself and descendants such as .giwri/store/blob as EngineReserved, while .giwri-old remains delegable. Therefore a caller can construct a LogicalPath under .giwri, wrap it in AuthorityTarget::ProjectPath, and obtain a WorkflowBinding despite the intended structural protection for engine-owned state. This can allow downstream code relying on the binding or target class to expose engine-managed state. The appropriate fix is to perform the canonical reserved-root check during authoritative binding construction (and align target classification with it), with tests covering .giwri, descendants, lookalikes, and ordinary project paths. Major severity is appropriate because this is an authority-boundary bypass affecting protected engine state.

**[CDD-M1] [New Dependency] Runtime serde_json dependency added to the definition crate** — Minor
- **Location:** crates/giwri-definition/Cargo.toml:17
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The concern is valid: crates/giwri-definition/Cargo.toml adds serde and serde_json under [dependencies], so these are runtime dependencies of the definition library rather than test-only dependencies. The surrounding comment explicitly confirms that serde_json is used to scan ordinary external JSON before the crate's handwritten canonical encoder processes it. This expands the crate's dependency graph and makes parser-version changes part of the canonicalization layer's compatibility surface, including potentially accepted inputs and errors, even though the encoder itself remains local. The dependency is justified by the stated parsing role, so the appropriate severity is minor. The project should document this boundary and its upgrade/conformance policy, and keep canonicalization tests covering supported serde_json versions or otherwise isolate the scanner behind a clearly governed adapter.

---

## Execution and Recovery Engine (ERE)

Activation, scheduling, capture, input resolution, execution records and views, projection/materialization, publishing, waking, terminal states, and recovery behavior.

### Validated Findings

**[ERE-F3] The recorded execution envelope drops resolved-view semantics** — Major
- **Location:** crates/giwri-exec/src/exec_records.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

EnvelopeScope stores only a ViewPath and BindingKind. EnvelopeSummary::of_view maps each ExecutionView scope to those two fields and discards the scope's resolved content identity and provenance, while canonical encoding and decoding preserve only path and binding kind. Consequently, two executions with identical paths and binding kinds but different inherited content or materialized values produce indistinguishable envelope data. The envelope therefore cannot establish what content was visible at a scope or whether it was inherited versus freshly created, despite the documented resolved-view contract. This is a durable-record correctness gap affecting recovery, inspection, and any reuse decision that depends on the execution envelope. The severity is major because the missing semantics undermine the identity and auditability of the recorded execution contract. EnvelopeScope and its canonical representation should include the required semantic identity, visibility/mutability, and origin fields populated from ExecutionView, while continuing to exclude host materialization paths.

**[ERE-F1] Terminal groups do not validate or preserve resolution references** — Major
- **Location:** crates/giwri-exec/src/exec_records.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The terminal recording path validates only result.referenced_values() before constructing the transaction. For a resolved fate, it then preserves fate.to_canonical_bytes() and admits that body without checking fate.resolution().referenced_values() against ContentStore::contains. ActivationResolution::new is public and accepts an arbitrary slot vector, while agree() checks only activation, disposition, and basis. Therefore an authorized result can be paired with a resolution based on the same waking but containing a different or missing digest, and the resolution can become authoritative while naming unavailable content or values not reported by the attempt. This violates the documented preserve-before-record invariant and can leave downstream resolution data dangling or semantically ungrounded. The issue is major: it compromises durable data integrity and recovery/dataflow correctness, although it does not by itself imply broader process or system compromise. record_terminal should validate every resolution reference and ensure the resolution slots match the satisfied candidates before preserving and admitting the fate.

**[ERE-F2] Harvested symlinks are preserved in the file-content domain** — Major
- **Location:** crates/giwri-exec/src/exec_records.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The concern is valid. In crates/giwri-exec/src/exec_records.rs, preserve_leaf calls leaf_content, which observes the entry kind and raw bytes, but discards the returned kind and always calls store.preserve(DigestDomain::FileContent, &bytes). For a symlink, those bytes are the unresolved target text, and the tree identity rule uses TreeEntryKind::Symlink.child_domain() for that payload. Thus an Added or Modified symlink in HarvestedValue can name a FileContent digest instead of the Symlink target-domain digest named by the corresponding tree entry. Consumers resolving the harvested value by tree identity can therefore fail to locate the preserved content or observe a mismatched identity. The existing harvest test also encodes the problem by asserting a symlink target with the generic file-content digest helper. preserve_leaf should retain the observed TreeEntryKind and preserve with kind.child_domain(). The severity is major because it breaks durable harvested evidence resolution for symlink changes, although it is limited to symlink entries rather than all harvesting.

**[ERE-S1] Terminal authorization does not bind a decoded Waking to its registry key** — Major
- **Location:** crates/giwri-exec/src/exec_records.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (full-context)

The authorization boundary remains vulnerable to mismatched registry key/body pairs. In crates/giwri-exec/src/exec_records.rs:1677-1697, authorize_attempt enumerates Waking admissions, loads and decodes each body, and accepts the first body whose internal waking() and activation() match the WakingResult. It never compares waking.id() with registered.id(). ContentStore::load verifies only the digest, while the RecordRegistry implementations store the supplied RecordId and digest independently; RecordTransaction::admit does not decode or validate the body (crates/giwri-store/src/memory_registry.rs:187-197 and durable_registry.rs:355-365). Thus a valid Waking body can be preserved and admitted under a different Waking RecordId through the public low-level registry API, and a terminal result for the body’s internal WakingId passes authorization. Recovery has the same gap: instance_recovery.rs:610-623 checks only the decoded WakingId against the result, not the admission key. The claim’s statement that enumerate can supply a wrong-family key is overstated for the shipped adapters because enumerate(Some(RecordKind::Waking)) filters/indexes by the key’s kind; likewise, record_waking uses the same Waking.id() for both serialization and admission. Those details do not remove the core missing binding, since direct admission and other import/recovery paths can create the malformed pair. This can make forged or misattributed execution history authoritative, so major severity is appropriate. Validate the Waking family at admission and require the decoded body identity to equal the registry key both during terminal authorization and recovery decoding.

**[ERE-M1] [New Dependency] Execution crate adds multiple new workspace and test dependencies** — Minor
- **Location:** crates/giwri-exec/Cargo.toml
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

crates/giwri-exec/Cargo.toml now adds direct path dependencies on giwri-core, giwri-definition, giwri-store, and giwri-sandbox, plus the workspace tempfile dependency for tests. These entries materially expand the crate's dependency graph and coupling at the execution boundary; tempfile also expands the external test dependency graph. The workspace path dependencies are plausibly required by the new execution implementation and the sandbox comment documents an intentional boundary, so this is not a correctness defect and does not justify a higher severity. Nevertheless, the dependency additions should be reviewed against the workspace dependency policy and the external dev dependency should be included in routine dependency/supply-chain review.

---

## Durable Storage and History (DSH)

Content-addressed objects, registries, durability and crash recovery, history records and revisions, lore persistence, legacy import, and storage/history conformance tests.

### Validated Findings

**[DSH-F1] establish_grimoire accepts a non-root or mismatched root** — Major
- **Location:** crates/giwri-history/src/history_validation.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

`establish_grimoire` only clones the current history and calls `HistoryClosure::absorb` for the supplied Grimoire and revision before preserving and admitting both records. `HistoryClosure::absorb` explicitly accepts `Ancestry::Unresolved`, so an unresolved revision belonging to the new Grimoire can pass the proposed-closure validation and be finalized as the supposed initial revision. The function also does not compare the revision's `grimoire()` with the newly supplied Grimoire ID. A foreign root is rejected only when its Grimoire is absent from the existing closure; if that foreign Grimoire is already present, `absorb` accepts the root and the transaction admits the unrelated pair. Thus the documented atomic creation invariant is not enforced: creation can finalize a rootless Grimoire or pair a Grimoire with another Grimoire's root. The issue is major because it corrupts the foundational history association at creation time. The function should explicitly require `root.ancestry()` to be `Ancestry::Root`, require `root.grimoire() == grimoire.id()`, and reject conflicts before preservation and transaction creation, while retaining closure validation for the rest of the proposed history.

**[DSH-S1] Registry admissions are not checked against the record digest domain** — Major
- **Location:** crates/giwri-history/src/history_validation.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (full-context)

The issue is present in crates/giwri-history/src/history_validation.rs. preserve_record uses record.digest_domain() when creating normal admissions (around lines 701-709), but read_records loads the registry-supplied digest and passes only its bytes to HistoryRecord::decode (lines 808-821). HistoryRecord::decode selects a decoder from the RecordId kind and checks only that the decoded body carries the same RecordId (lines 149-180); it never compares the admission digest domain with record.digest_domain(). ContentStore::load verifies bytes against the supplied digest, including that digest's own domain, so it will accept a Grimoire body preserved under another domain. The decoded body can then pass HistoryClosure absorption, and verify_history reuses the same unchecked read path, leaving both ordinary loading and verification accepting the cross-domain admission. This breaks the intended domain-separation invariant and can be created through the public preserve/admit APIs by preserving the canonical body under the wrong domain before admitting it. Severity major is appropriate because durable authoritative history can contain an identity-domain-mismatched record while all existing integrity and semantic checks report success. After decoding, compare admission.digest().domain() with record.digest_domain() and return a located integrity error; apply the same shared check in the verification path through read_records and add a regression test covering both load and verify.

**[DSH-F2] The decoder accepts non-canonical object member order** — Major
- **Location:** crates/giwri-history/src/record_body.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The concern is valid. `BodyWriter` constructs objects through `CanonicalJson::object_of_distinct_members`, so emitted object members are canonically ordered. In contrast, `BodyReader::body` parses with `Scanner::object`, which checks syntax and duplicate names but never compares each member name with the preceding name or otherwise enforces RFC 8785 ordering. It then stores members in input order, and `BodyReader` claims them by name via `position`, so reordering top-level members does not affect decoding. Nested objects have the same behavior because `Scanner::value` recursively calls `object()` and `BodyReader::nested` preserves the resulting member list without a canonicality check. The existing checks for duplicate members, number spellings, escapes, and array ordering do not address object member order. Consequently, a syntactically valid closed body can be accepted in bytes different from the canonical bytes emitted by the writer, allowing distinct byte representations and therefore distinct content digests for the same decoded record semantics. Decoding should either enforce RFC 8785 member ordering recursively or canonicalize the parsed closed value and require an exact byte-for-byte match before returning it. Major severity is appropriate because this undermines the stated canonical-byte and content-identity invariant across persisted history records.

**[DSH-S2] Unvalidated Bloodline lookup input can forge log lines** — Minor
- **Location:** crates/giwri-history/src/history_query.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

`bloodline_by_name` accepts an arbitrary `&str` and, when no match exists (or when multiple matches exist), copies that input into both the `HistoryError` location via `format!("{grimoire}:{name}")` and the `UnknownBloodlineName`/`AmbiguousBloodlineName` error kind. There is no `HistoryName` construction or control-character validation on this lookup path. Consequently, a missing or ambiguous name containing a newline, tab, or other log-control character is retained in the error data and can be emitted raw by callers that display or log the error, allowing log-line injection or malformed structured output. The concern is therefore real at `crates/giwri-history/src/history_query.rs` in `bloodline_by_name`; severity Minor is appropriate because exploitation requires an attacker-controlled lookup string and a caller that logs the resulting error. Validate the lookup with the same `HistoryName` rules before constructing the error, or escape/control-encode untrusted text in error locations and displays, with tests covering newline and tab input.

**[DSH-F3] verify_history reports only the first semantic fault** — Minor
- **Location:** crates/giwri-history/src/history_validation.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The issue is present in crates/giwri-history/src/history_validation.rs. HistoryClosure::assemble processes records until a dependency-related UnknownReferent can be deferred, but returns immediately on any other semantic rejection. verify_history calls assemble once and, when it returns an error, constructs findings as vec![fault], so the report can contain only the first semantic fault encountered. The decoder does process all records before assembly succeeds, but independent semantic faults after the first rejection are never evaluated or reported. Consequently, HistoryVerificationReport::findings is not exhaustive despite its documentation and API description. This is appropriately minor: the report is not falsely clean and identifies a real problem, but it omits diagnostic coverage and may require repeated repair-and-verify cycles. Remediation should preserve decoding and dependency deferral while changing semantic validation to accumulate independent faults, continuing after semantic rejections and reserving early termination for storage failures or otherwise unrecoverable read errors.

---

## Sandbox and Host Integration (SHI)

Sandbox availability, namespace isolation, helper protocol and supervision, installation and packaging integration, unsandboxed fallback behavior, and host-level integration tests.

### Validated Findings

**[SHI-S1] Untrusted helper paths can bypass the claimed isolation boundary** — Critical
- **Location:** crates/giwri-sandbox/src/linux_namespaces.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

LinuxNamespaceSandbox::at accepts an arbitrary PathBuf and launch passes it directly to Command::new. There is no requirement that the path correspond to a packaged HelperOrigin, no check of InstalledHelper::trust or parent-directory writability, and no stable identity check between any probe and execution. The engine therefore labels every such launch LinuxNamespaces and returns a handle through SandboxHandle::of_helper, regardless of whether the executable actually performs namespace, mount, or Landlock setup. The module's own tests demonstrate the impact: stand_in creates an ordinary user-controlled shell script, and a script can print an encoded HelperReport::Exited { code: 0 } and exit 42; the wait path accepts the report as the terminal outcome without validating the helper's exit status. Consequently, a replaceable or development/override helper can run the payload outside the intended kernel boundary while producing a plausible report. The severity is critical because this defeats the primary security contract. Production construction should enforce the package-managed helper origin and reject writable path components, with a deployment or identity mechanism that closes any probe-to-launch replacement window; development stand-ins should remain explicitly separate from the kernel-enforced mode.

**[SHI-F1] Recursive read-only remount disables writable nested scopes** — Major
- **Location:** crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The concern is valid. In crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs, build first bind-mounts every scope and then calls remount_read_only for each read-only scope. That function uses MS_BIND | MS_REC | MS_REMOUNT | MS_RDONLY. For a read-only parent such as /app with a writable child mount at /app/out, the recursive remount applies the read-only mount flag to the entire mount tree below /app, including the already-created child mount. The later code does not restore writable descendants to read-write, and the Landlock writable rule cannot make a read-only mount writable again. Consequently, writes under an explicitly authorized writable nested scope can fail with EROFS. This is a major functional authorization failure because valid nested scope combinations do not behave as specified. The remount should be non-recursive for the targeted mount, or the implementation should explicitly preserve or restore writable descendant mounts, with kernel coverage for parent-read-only/child-writable combinations.

**[SHI-S2] The helper does not validate decoded requests before mounting them** — Major
- **Location:** crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The helper decodes the request and immediately dispatches the reconstructed SandboxSpec to create_namespaces or construct_root in crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs. There is no helper-side SandboxSpec::validate call between decode_request and either namespace creation or root construction. Consequently, any structurally decodable but invalid spec can reach mount operations such as bind_scope and pivot. This is a security-relevant executable-boundary gap: validation performed by the engine before encode_request does not protect standalone helper invocations, compromised or stale stage transitions, or future callers that construct the protocol directly. The helper should validate the decoded spec before dispatch and report failures as a structured protocol/setup failure, while retaining engine-side validation as an early rejection. Major severity is appropriate because invalid mount authorization can affect the isolation topology and host-path exposure.

**[SHI-F2] A reportless helper termination is recorded as a payload outcome** — Major
- **Location:** crates/giwri-sandbox/src/boundary.rs
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (full-context)

The concern is valid. In crates/giwri-sandbox/src/boundary.rs:166-183, LinuxNamespaceSandbox first tries to decode the helper's captured report, but when no readable report exists it converts RunOutcome::Signalled or RunOutcome::TimedOut directly into TerminalOutcome::Signalled or TerminalOutcome::TimedOut. The supervised process is stage 1, not the payload: stage 1 creates namespaces and waits for stage 2, while stage 2 performs root construction before crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs:523 starts the payload and only then returns a payload report. The engine backstop in linux_namespaces.rs:28-34 and :92-96 supervises the whole helper, so it can kill a helper stalled or terminated during namespace creation or root construction. The existing tests in linux_namespaces.rs:369-400 explicitly accept a helper killed before reporting and a helper that never reports as successful terminal outcomes, confirming the ambiguity. After authorization, crates/giwri-exec/src/waking.rs:281-287 maps those Ok outcomes to AttemptOutcome::Ended, and terminal.rs treats them as payload signal/timeout facts, even though no payload may have started. This conflicts with the documented invariant that setup failures are not terminal outcomes and can produce misleading WakingResult evidence and disposition. The major severity is appropriate because infrastructure failure is silently converted into an apparently real execution result. A reportless helper termination should remain an infrastructure/unavailability or setup error, or the protocol must carry an explicit helper phase/state proving payload start before deriving a payload terminal outcome.

**[SHI-M1] [New Dependency] Adds landlock and nix to the Linux build** — Minor
- **Location:** crates/giwri-sandbox/Cargo.toml
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The new crate adds the external landlock and nix crates as Linux-only dependencies and tempfile as a development dependency in crates/giwri-sandbox/Cargo.toml. These dependencies are directly used to implement the sandbox mechanisms, so their inclusion is justified, but it nonetheless expands the workspace's dependency supply-chain, licensing, and Linux/platform compatibility surface. The target-specific gating and portable-check/CI coverage reduce the risk for non-Linux builds but do not replace dependency/version and transitive-graph review. Recording the selected versions and supported Linux API ranges, reviewing the lockfile and licenses, and retaining the Linux and portable build checks are appropriate release-maintenance measures. Minor severity is appropriate because this is an operational and maintainability burden rather than a demonstrated functional defect.

---

## Workspace Plans and Verification (WPV)

Workspace-wide manifests and configuration, engineering plans and deferred work, repository guidance, architecture checks, and generated review metadata and reports.

### Validated Findings

**[WPV-M5] Canonical review skill is resolved from an external sibling path** — Major
- **Location:** .agents/skills/code-review:1
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The repository's canonical review-skill entry is a symlink whose target is ../../../corpbook_records/.agents/skills/code-review. From .agents/skills/code-review, that target resolves outside the repository, and .claude/skills/code-review is only a forwarding symlink to the externalized canonical entry. Therefore a clean or isolated checkout that does not also provide the corpbook_records sibling cannot resolve the prescribed review skill. When the sibling is present, the workflow content and any referenced scripts are mutable independently of this repository commit, so the review boundary and results are not reproducible from the reviewed tree alone. This is a real repository-process and verification-integrity issue, and major severity is appropriate because it can prevent required review automation from running or silently substitute externally changed instructions. The skill should be vendored into the repository or supplied as an explicitly pinned, integrity-checked dependency, with a clean-checkout validation that reports missing provisioning clearly.

**[WPV-M4] Sandbox spike reports all criteria satisfied despite explicit failures and caveats** — Major
- **Location:** agent-plans/2026-08-27-m2-sandbox-spike-report.md:1
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The recommendation at the start of agent-plans/2026-08-27-m2-sandbox-spike-report.md states that all ten pass criteria were satisfied, but the report's own evidence does not support that unconditional conclusion. Section 3 explicitly records criterion 2 as failing on the native Ubuntu host because AppArmor prevents the unprivileged user namespace from acquiring the capabilities needed for the sandbox. Section 2 also limits criteria 3–10 to a privileged container, so those results demonstrate mechanism behavior under altered privileges rather than native unprivileged host support. In addition, section 5's criterion 5 heading says the network criterion passes while its body acknowledges that the granted path simply retains the engine's network namespace and therefore does not satisfy the documented graduated contract of access only to the declared extent; section 6.5 calls that grant unsolved. The follow-on checklist further confirms that native revalidation, AppArmor validation, and graduated network design remain undone. Because this report unblocks S12 and is used to justify closing the lightweight-sandbox work, the unconditional GO and 'all ten' statement can cause readers to treat failed or unverified guarantees as proven. The recommendation should be conditional and should include a per-criterion status table distinguishing native host evidence, privileged-container mechanism evidence, and unmet criteria; criterion 2 and the graduated-network portion of criterion 5 should remain explicitly unsatisfied and linked to the deferred S12 work. Major severity is appropriate because the misstatement affects the security/isolation acceptance decision, even though the limitations are disclosed elsewhere in the report.

**[WPV-M2] Architecture-check method exemption admits arbitrary local `commit` calls** — Major
- **Location:** scripts/architecture-check.sh:58
- **Auditor Harness:** codex / gpt-5.6-luna (merged-pre-read)
- **Validator Harness:** codex / gpt-5.6-luna (optimized)

The architecture check is vulnerable to the stated false negative. In scripts/architecture-check.sh, the sed filter globally replaces every textual occurrence matching .commit( with an exempt marker before the remaining line is scanned. That pattern identifies only syntax, not whether the receiver is a permitted third-party adapter or a GIWRI-authored type. Consequently, a locally defined method such as fn commit(&self) and a call such as transaction.commit() are treated as allowed, even though the check is intended to reject the vocabulary. The existing residue scan prevents an exempt occurrence from hiding a second occurrence on the same line, but it does not address this receiver/type ambiguity. A locally declared method-and-call fixture should be added, and the exemption should be narrowed to explicitly approved forms or locations (or its lexical limitation should be documented). The issue is a real bypass in a blocking architecture check and merits major severity.

---

## Decomposition Strategy

The PR was split into 6 subsystem(s): **CLI Workflows and Diagnostics** (25 files), **Core Domain and Definitions** (39 files), **Execution and Recovery Engine** (31 files), **Durable Storage and History** (49 files), **Sandbox and Host Integration** (30 files), **Workspace Plans and Verification** (44 files).

The changes form six cohesive areas aligned with the workspace crates and the review's existing subsystem taxonomy: CLI, core definitions, execution/recovery, durable storage/history, sandbox/host integration, and workspace planning/verification. Review artifacts are grouped with their corresponding implementation area, while shared review metadata, plans, documentation, manifests, and tooling remain in workspace verification; the mirrored .claude code-review path is not treated as a separate subsystem.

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
**Review limitations:** 6
**Recommendations:**
- Rerun with --cascade-routing for broader auditor context
**Dismissed claims:** 2 of 26 (8%) — see dismissed-claims.md for details

| Phase      | Cost | Agents | Time    |
|------------|------|--------|---------|
| **Total**  | —    | 37     | 13m 13s |
|            |      |        |         |
| Surveyor   | —    | 1      | 1m 44s  |
| Auditors   | —    | 6      | 5m 11s  |
| Validators | —    | 30     | 6m 18s  |

*7,497,971 input + 115,097 output tokens, 5,767,424 cache read, 0 cache write*
