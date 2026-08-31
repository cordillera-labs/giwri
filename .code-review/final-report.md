# Code Review — Final Report

**PR:** #46 by @AlexSCFraser
**Branch:** code-review-pr-46
**Reviewed:** a7107730aa (branch tip) against 3dcc503583 (merge base with origin/main)
**Merge Base:** `3dcc503583296a16b695ca0b8d689b289127215d`
**Date:** 2026-08-31
**Files changed:** 242

## Executive Summary

This PR needs changes before merge. Validation confirmed 10 finding(s), including 1 critical and 1 major issue(s), so the risk is not limited to auditor noise.

Validation summary: 10 validated, 1 fallback redispatch.

Recommendation: needs changes before merge.

- **[SHI-F1]** Runtime projection remounts read-only before GIWRI facilities and scopes are created under it, reproducing the documented nested-mkdir EROFS bug (Sandbox & Host Isolation) — Critical
- **[DPE-F1]** runtime-environment-and-secret-semantics.md still asserts a cache-verification rule its own sibling doc says is wrong (Documentation, Roadmap & Planning) — Major

**Validated findings by severity:**
- Critical: 1
- Major: 1
- Minor: 5
- Trivial: 3

---

## Runtime Execution & Hermetic Providers (REP)

The core execution engine: hermetic/OCI runtime resolution, realization, and conformance; secret placement/resolution; process environment construction; Waking lifecycle, activation, capture, publish, instance recovery, and scheduling. This is the largest and most architecturally significant part of the diff (several new ~1000-2200 line modules).

### Validated Findings

**[REP-M1] [New Dependency] giwri-exec now depends on oci-client, ocirender, sha2, tokio, tempfile (prod), and tar/serde_json (dev, Linux)** — Trivial
- **Location:** crates/giwri-exec/Cargo.toml:19
- **Auditor Harness:** claude / sonnet (planner-shard)
- **Validator Harness:** claude / sonnet (optimized)

The diff to crates/giwri-exec/Cargo.toml confirms the dependency-surface expansion: a new `[target.'cfg(target_os = "linux")'.dependencies]` block adds `oci-client`, `ocirender`, `sha2`, and `tokio`; `tempfile` moves from dev-only into the unconditional `[dependencies]` section; and a new `[target.'cfg(target_os = "linux")'.dev-dependencies]` block adds `serde_json` and `tar`. All additions are properly gated (the OCI-only deps behind the Linux `cfg`, matching `lib.rs` admitting `hermetic_provider` only on Linux) and pinned to workspace-managed versions rather than left floating.

This is a supply-chain-surface disclosure rather than a defect: `oci-client` and `ocirender` bring in a registry HTTP client (reqwest/hyper-rustls transitively) and a container-layer decompression/application engine, both non-trivial subtrees to audit and keep patched, and `tempfile` graduating from dev-only to a production dependency means its removal-on-drop behavior is now load-bearing at runtime for the ephemeral secret-file adapter. None of this indicates a coding error; it's the expected cost of the OCI hermetic-provider milestone. Severity: trivial/informational is more accurate than the assigned Minor, since there's no actionable code change implied here beyond the suggested confirmation that `deny.toml`/`about.toml` (or equivalent supply-chain gates) cover the new crates.

---

## Sandbox & Host Isolation (SHI)

Kernel-level process isolation: Linux namespaces, seccomp/Landlock-style protocol, the out-of-process sandbox helper binary, spec/projection of runtime environments into the sandbox, and supervision. Includes new network- and least-authority-conformance test suites.

### Validated Findings

**[SHI-F1] Runtime projection remounts read-only before GIWRI facilities and scopes are created under it, reproducing the documented nested-mkdir EROFS bug** — Critical
- **Location:** crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs
- **Auditor Harness:** claude / sonnet (planner-shard)
- **Validator Harness:** claude / sonnet (optimized)

In `build()` (crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs), the loop `for entry in projected_entries(spec) { project(root, &entry)?; }` runs before `bind_scope`, before `bind_devices`, and before `deliver_secrets`. Unlike the scope-grant handling that immediately follows it — which deliberately splits into a first pass that binds every scope and a second pass that remounts only the read-only ones, precisely so a read-only parent never blocks the mount-point creation of a writable child nested under it — `project()` binds and remounts each projected directory/file entry read-only in the *same* call, inside a single pass over all entries. Once a top-level entry such as `/dev`, `/run`, `/tmp`, or `/app` is projected from the Runtime realization, its mount point is immediately `MS_REMOUNT | MS_RDONLY`.

Everything that runs afterward and needs to create a new path inside one of those trees is therefore exposed to the exact EROFS failure the adjacent scope-handling comment explicitly warns about: `bind_scope` for a scope grant nested under a realization-provided directory, `deliver_secrets`'s `fs::create_dir_all(&target)` for the secret facility, and `bind_devices`'s `File::create` for each of the five device nodes under `root/dev`. `bind_devices` is a concrete, unconditional case: real OCI base images routinely ship an empty top-level `/dev` directory as part of the extracted layer tree (it is standard FHS layout), which means `projected_entries` will commonly yield a `Directory` entry for `/dev` and `project()` will remount it read-only before `bind_devices` ever runs — making device-node binding fail outright for any such realization, not merely as a corner case. The same applies to `/run` for the default secret facility and to `/app` or any other common top-level directory for a nested scope grant.

The failure surfaces as a `SetupFailed` (at `RuntimeProjection`/`Bind`/`SecretFacility`/`DeviceNodes`) rather than silent data loss, but it means a sandboxed Waking against a Runtime realization whose image happens to already contain any of these ordinary top-level directories cannot launch at all — which, given standard OCI image layout, is the common case rather than an edge case. I could not directly confirm from the provided doc excerpt that the secret facility's default view path is specifically `/run` (the excerpt of `runtime-environment-and-secret-semantics.md` §8.0 does not spell out that exact default path), but that detail does not affect the validity of the core concern: the ordering defect exists independent of which specific top-level directory a given deployment happens to collide on, and `/dev` alone (for `bind_devices`) is sufficient to make this a real, reachable regression.

The severity assessment of Critical is appropriate: this is not a rare interaction but the default/common case for real container-image realizations, and it breaks core sandbox functionality (device node availability, secret delivery, and nested scopes) introduced in this same change. The suggested fix — giving `project()` the same two-pass discipline already used for scopes (bind all projected entries first, then run `bind_scope`/`deliver_secrets`/`bind_devices`, then remount every projected entry read-only in a final pass) — is the correct and minimal remediation, and a regression test with a fixture realization that includes a top-level `/run` or `/dev` directory alongside a nested scope or the default secret facility would have caught this before merge, as the claim notes the current `tests/kernel_isolation.rs` fixture (`bin`, `usr`, `etc`, `etc-alias`) does not exercise this path.

**[SHI-M1] project() duplicates bind_scope/remount_read_only's mount-point-creation and read-only-remount logic with a differing (and undocumented-as-such) recursion flag** — Minor
- **Location:** crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs
- **Auditor Harness:** claude / sonnet (planner-shard)
- **Validator Harness:** claude / sonnet (optimized)

`project()` (giwri-sandbox-helper.rs, in the `build()` pipeline) and the `bind_scope`/`remount_read_only` pair implement the same three-step sequence independently: create a mount point of the right kind under the sandbox root, `MS_BIND | MS_REC` the source onto it, and later `MS_REMOUNT | MS_RDONLY` it. `bind_scope` creates the mount point and binds with `MsFlags::MS_BIND | MsFlags::MS_REC`, identical to the bind performed inside `project()`'s `Directory`/`File` arm. The two implementations diverge in one respect: `project()`'s remount passes `MsFlags::MS_BIND | MsFlags::MS_REC | MsFlags::MS_REMOUNT | MsFlags::MS_RDONLY` (recursive), while `remount_read_only` is preceded by a multi-paragraph comment explicitly stating 'The remount is deliberately non-recursive' to avoid flattening a nested writable scope's mount flags. This confirms the core observation: two structurally near-identical blocks live in different functions with no shared helper, and the one place they differ (the recursion flag on the final remount) is exactly the kind of detail a future edit to one path could silently miss when touching the other, especially since both call sites are hardening/isolation-critical mount sequences. The divergence is currently justified — `project()`'s targets are freshly created runtime-projection entries with no nested submounts at remount time, whereas `bind_scope`'s targets may have nested writable scopes bound over them before the read-only pass runs — but nothing in the code enforces or names this distinction other than prose comments in two separate functions. This is a legitimate maintainability/duplication concern rather than a live correctness bug, so Minor severity (matching the auditor's assessment) is appropriate. Factoring the create-mount-point + bind + optional-recursive-remount sequence into a single parameterized helper, as suggested, would make the recursion choice an explicit, named parameter at each call site instead of an implicit consequence of which function was copied.

**[SHI-S1] [New Dependency] rcgen, rustls, rustls-native-certs added as dev-dependencies** — Trivial
- **Location:** crates/giwri-sandbox/Cargo.toml
- **Auditor Harness:** claude / sonnet (planner-shard)
- **Validator Harness:** claude / sonnet (optimized)

crates/giwri-sandbox/Cargo.toml adds three new dev-dependencies — rcgen, rustls, and rustls-native-certs — under the `[dev-dependencies]` section, accompanied by a comment explaining they back `tests/network_conformance.rs`. That test stands up a real loopback TLS endpoint signed by a throwaway CA and bakes that CA into a fixture Runtime realization's own `/etc/ssl/certs`, which is how the conformance test proves that a sandboxed payload validates against provider-supplied userspace trust material rather than anything ambient on the host.

All three crates are scoped to `[dev-dependencies]`, so they are not linked into the shipped `giwri-sandbox` library or the `giwri-sandbox-helper` binary — `cargo tree` and a normal `cargo build --release` would not pull them in, only `cargo test`. That confirms the Auditor's core description: dev-only, test-only, no shipped-artifact impact.

The residual concern is real but genuinely minor: these three crates (plus their transitive dependency trees — rustls pulls in ring/aws-lc-rs and friends) now factor into the workspace's dev-dependency graph, are exercised by CI on every test run, and add to compile time for anyone running the full suite locally. Since they're pinned via `{ workspace = true }`, they also need to clear whatever license/CVE gate the workspace already runs (cargo-deny per the suggestion) like any other dependency addition.

There's no defect here — this is correctly flagged per the review's standing instruction to surface new dependencies, and the addition is justified and appropriately scoped to dev-only use. I'd rate it trivial rather than minor: it introduces no security, correctness, or shipped-surface risk, and requires no remediation beyond the existing automated dependency gate already noted in the suggestion.

---

## CLI Workflows & Diagnostics (CWD)

The giwri-cli crate: command implementations (awaken, capture, publish, init, ritual, validate, why/why-execution), error/exit-code mapping, project resolution, document loading, and the example workflows that exercise these commands end-to-end.

### Validated Findings

**[CWD-F1] least-authority README shows a non-runnable `--events ...` command** — Minor
- **Location:** examples/least-authority/README.md:41
- **Auditor Harness:** claude / sonnet (planner-shard)
- **Validator Harness:** claude / sonnet (optimized)

The "Ask the history" section of examples/least-authority/README.md reads:

```sh
giwri awaken ritual.toml --events ...   # three waking_terminal lines
```

`giwri awaken`'s argument surface (crates/giwri-cli/src/cli.rs) is `path` (one positional), repeatable `--entry`, a boolean `--events` flag, a boolean `--unsandboxed` flag, and repeatable `--secret REF=VAR`. There is no positional or option that a bare trailing `...` token could bind to — clap accepts exactly one positional (`path`, already filled by `ritual.toml`) and treats any further bare token as an unexpected argument. Pasted verbatim, this line is a clap usage error, not a working invocation.

Separately, even a corrected form of the command needs the same `--secret model=MODEL_TOKEN --secret publish=PUBLISH_TOKEN` selections (and the underlying `MODEL_TOKEN`/`PUBLISH_TOKEN` env vars) used in the file's first runnable block, because `awaken`'s help text is explicit that "a requirement with no `--secret` selection is `unconfigured` and its Waking never launches." Since the `agent` and `publish` Runtimes in this example declare secrets, omitting those flags means those two Summons' Wakings would not launch, so the reader would not see the three `waking_terminal` lines the comment promises.

By contrast, the top-level examples/README.md uses `giwri awaken ritual.toml --events` (no trailing `...`) as a generic illustrative snippet, which is syntactically fine — the least-authority file is the one place using the inconsistent literal-ellipsis convention instead of the `<placeholder>` style used everywhere else in these docs (e.g., `giwri why waking <waking-id>` two lines below it).

This is a minor documentation defect: it doesn't affect any shipped code, but a reader following the README verbatim gets a CLI parse error instead of the promised output. The suggested fix — spelling out the full command with the secrets and env vars from the earlier block — is reasonable and consistent with the rest of the file's style. Minor severity is appropriate.

---

## Core Domain, Definitions & Supporting Crates (CDD)

Foundational types: document identity/normalization/canonical JSON, the elaborated graph and structural validation, ritual/project definitions, new runtime-identity/runtime-source/secret-requirement types, plus low-level record/digest primitives in giwri-core. Also includes several supporting crates (giwri-fault, giwri-history, giwri-lore, giwri-protocol, giwri-store) that only received dependency-manifest bumps this milestone, and giwri-lore's tiny history_probe.rs change.

### Validated Findings

**[CDD-F1] OciTag and repository components accept unbounded length** — Minor
- **Location:** crates/giwri-definition/src/runtime_source.rs:100
- **Auditor Harness:** claude / sonnet (planner-shard)
- **Validator Harness:** claude / sonnet (optimized)

OciTag::parse (crates/giwri-definition/src/runtime_source.rs:100-116) and validate_repository (same file, ~line 471) both check only character sets — ASCII alphanumerics plus a small punctuation set for the tag, lowercase alphanumerics plus `.`, `_`, `-`, `:` per path component for the repository — and neither imposes any length bound. OciDigest::parse (line ~150), by contrast, requires exactly 64 lowercase hex characters after `sha256:`. So a `source = { oci = "..." }` value with an arbitrarily long tag (or an arbitrarily long repository path component) parses successfully today, e.g. `OciReference::parse(&format!("base:{}", "a".repeat(10_000)))` would succeed with the current implementation, whereas a same-length garbage digest is rejected immediately by the 64-character check.

The real Docker/OCI distribution spec caps a tag at 128 characters (`[a-zA-Z0-9_][a-zA-Z0-9._-]{0,127}`) and imposes practical limits on repository name length as well (registries commonly reject names beyond a few hundred characters). Because this module's own doc comment states its acceptance rule is meant to be the single source of truth that both authoring-time parsing and provider-side digest handling share, letting a several-kilobyte tag or path component through at parse time is inconsistent with that stated goal and with the precision already applied to the digest form. The practical impact is modest — an oversized tag will still eventually fail when a provider tries to resolve it against a real registry — but the failure is deferred from authoring time (where `OciReference::parse` runs) to resolution time, which is exactly the gap the digest form was written to avoid. Minor severity is appropriate: this is a validation completeness/consistency gap, not a correctness or security defect, and the current unbounded acceptance does not appear to violate any other invariant in the file's own tests.

Adding a maximum length check to `OciTag::parse` (128, matching the conventional Docker/OCI limit) and a companion `OciReferenceError` variant (e.g. `TagTooLong`) is a reasonable, low-risk fix. A bound on repository component length is optional and lower priority since the spec is less prescriptive there and nothing downstream currently depends on it.

---

## Documentation, Roadmap & Planning (DPE)

All authoritative docs/ files defining architecture, execution/dataflow/persistence semantics, and the terminology used by GIWRI, plus agent-plans/ (dated implementation plans for this milestone) and top-level docs (README, CLAUDE.md, DEFERRED.md, FUTURE_SCALING_CONCERNS.md).

### Validated Findings

**[DPE-F1] runtime-environment-and-secret-semantics.md still asserts a cache-verification rule its own sibling doc says is wrong** — Major
- **Location:** docs/runtime-environment-and-secret-semantics.md:310
- **Auditor Harness:** claude / sonnet (planner-shard)
- **Validator Harness:** claude / sonnet (optimized)

Section 4.2 of docs/runtime-environment-and-secret-semantics.md, in the paragraph beginning "The cache is GIWRI's," states that cache entries — described in the same paragraph as covering both "acquired blobs and materialized root filesystems" — are "trusted only after being re-hashed against the digest that names them, so a corrupted entry is refetched rather than used." That sentence is stated as a uniform rule over both object classes.

docs/oci-runtime-cache-integrity.md, added in the same change, opens by stating it "supersedes the cache-verification sentence in §4.2 of runtime-environment-and-secret-semantics.md that described both acquired blobs and materialized root filesystems as being re-hashed against the digest that names them," explaining that a platform-manifest digest identifies the manifest and userspace it selects but is not a byte-for-byte hash of the extracted filesystem, and that local reuse for a materialized root filesystem checks only that the previously published tree is still present — "it does not recursively hash the extracted filesystem before every Waking."

The implementation in crates/giwri-exec/src/hermetic_blob_cache.rs bears this out precisely. `BlobCache::held` (the blob path) reads the entry's bytes and re-hashes them against the digest, discarding and refusing to trust a mismatch — matching the module's own "Trusted only after re-hashing" doc section, which is explicitly scoped to blob content. `BlobCache::materialized` (the root-filesystem path), by contrast, only checks that the published path is a directory itself (not a symlink) and is non-empty via `fs::read_dir(...).is_ok_and(...)`; it performs no hashing of the extracted tree's contents at all.

Because this PR adds both documents together, the new oci-runtime-cache-integrity.md correctly identifies and corrects the problem, but the target sentence in runtime-environment-and-secret-semantics.md §4.2 was left unedited. A reader relying on runtime-environment-and-secret-semantics.md alone — the primary frozen architecture document for this layer — will believe materialized root filesystems are re-hashed against their digest on every reuse, which overstates the actual integrity guarantee the system makes and directly contradicts the sibling document shipped in the same change. Major severity is appropriate: this is a normative architecture document making a factually incorrect and stronger-than-actual integrity claim, self-contradicted by another document in the same PR, though it is documentation-only and does not itself cause a runtime defect.

Remediation: amend the sentence at docs/runtime-environment-and-secret-semantics.md:310 to scope the re-hash guarantee to blob entries only, and cross-reference or summarize oci-runtime-cache-integrity.md's distinct presence-check rule for materialized root filesystems, per the suggested wording in the claim.

---

## Build Tooling, Lints & Repo Infrastructure (BTI)

CI workflow, workspace manifests/lockfile, supply-chain policy (deny.toml), the custom giwri_lints Dylint crate (new storage/effect-result lints with UI test fixtures), the standalone complexity-analysis tool, packaging/attribution metadata, and shell scripts (architecture-check, coverage, dylint, portable-check, attributions, complexity).

### Validated Findings

**[BTI-F2] coverage.sh line-gate regex is brittle against extended lcov DA records** — Minor
- **Location:** scripts/coverage.sh:52
- **Auditor Harness:** claude / sonnet (planner-shard)
- **Validator Harness:** claude / sonnet (optimized)

The line-coverage gate at scripts/coverage.sh:52 parses `cargo llvm-cov report --lcov` output with `awk -F: '/^SF:/ { file = $2 } /^DA:[0-9]+,0$/ { split($2, hit, ","); print file ":" hit[1] }'`. Per the lcov DA-record format (`DA:<line>,<count>[,<checksum>]`), the checksum field is optional. The pattern `^DA:[0-9]+,0$` anchors on the whole record having exactly two comma-separated fields (line and count), so a record emitted as `DA:12,0,<checksum>` — an uncovered line with a checksum present — would not match the regex at all, and the line would silently drop out of the `uncovered` set instead of failing the gate.

This is not an active bug: the current `cargo llvm-cov` lcov exporter does not emit the optional checksum field, so today's DA records are always two-field and the anchored regex matches correctly. But the surrounding comment block (lines 36-46) explicitly frames this awk pass as the load-bearing replacement for `--fail-under-lines`, put in place specifically because the summary-based counter has a confirmed merge artifact. Given that framing, the gate's own matching logic deserves to be robust against the same optional-field variance the lcov spec allows, rather than depending on the current exporter's behavior never changing to include checksums. If a future `cargo-llvm-cov`/LLVM version starts emitting `DA:<line>,<count>,<checksum>`, this gate would stop catching newly uncovered lines with no visible failure — silently defeating the 100%-line-coverage property CLAUDE.md requires it to enforce.

Severity: Minor is appropriate — there's no current-day failure, only a latent fragility in a script that isn't expected to change lcov-format assumptions on its own. The suggested fix (split on `,` first so an optional third field is simply ignored, e.g. `awk -F, '/^DA:/ { split($1, l, ":"); if ($2 == "0") print file ":" l[2] }'`) removes the fragility cheaply and is a reasonable follow-up, along with a small test fixture asserting the gate still flags an uncovered line when a synthetic three-field DA record is present.

**[BTI-M1] [New Dependency] tools/complexity's dependencies are outside the root workspace's supply-chain policy** — Minor
- **Location:** tools/complexity/Cargo.toml:17
- **Auditor Harness:** claude / sonnet (planner-shard)
- **Validator Harness:** claude / sonnet (full-context)

tools/complexity/Cargo.toml (line 17) declares its own empty `[workspace]` table, deliberately opting the crate out of the root Cargo workspace, and adds `syn`, `proc-macro2`, and `walkdir` as new dependencies (which pull in `quote`, `unicode-ident`, `same-file`, `winapi-util`, `windows-link`, and `windows-sys` transitively). Because it's a standalone workspace, it is not reached by `cargo deny check` run against the root manifest.

This is exactly the same shape as `lints/giwri_lints`, which also carries its own `[workspace]` table and is explicitly called out in `.github/workflows/ci.yml` (lines 49-55) with a dedicated `cargo deny --manifest-path lints/giwri_lints/Cargo.toml check` step and an explanatory comment ("lints/giwri_lints is excluded from the root workspace ... and so is unreached by the check above, but CI builds it and it carries a dependency graph of its own"). No equivalent step exists for `tools/complexity`, and there is no `tools/complexity/deny.toml` in the tree. CI does build and run the tool (the "Complexity report" step in ci.yml), so its dependency graph is exercised in CI without going through any supply-chain gate — it is genuinely a blind spot, not just a theoretical one.

The dependencies themselves (`syn`, `proc-macro2`, `walkdir`) are mainstream, low-risk crates, so this is correctly scoped as minor rather than a security-critical gap — it's a policy/process gap (missing gate) rather than a known-bad dependency. Agreeing with the auditor's assessed severity of minor.

Remediation: add a `tools/complexity/deny.toml` (or reuse the root policy) and a CI step analogous to the lints/giwri_lints one — `cargo deny --manifest-path tools/complexity/Cargo.toml check` — with a comment mirroring the existing rationale, so both standalone dev-tool workspaces receive the same supply-chain review.

**[BTI-F1] cargo build failure output is discarded in scripts/complexity.sh** — Trivial
- **Location:** scripts/complexity.sh:68
- **Auditor Harness:** claude / sonnet (planner-shard)
- **Validator Harness:** claude / sonnet (optimized)

In scripts/complexity.sh, the initial build step (`cargo build --release --manifest-path tools/complexity/Cargo.toml >/dev/null 2>&1`, line 21 in the file as reviewed) redirects both stdout and stderr to /dev/null. Since the script runs under `set -euo pipefail`, a compile failure in tools/complexity (e.g. a dependency resolution error, toolchain mismatch, or a bad edit to tools/complexity/src/main.rs) correctly aborts the script via `set -e`, but the developer or CI log sees only a bare non-zero exit with no diagnostic — the actual rustc/cargo error is swallowed. This is notably inconsistent with the very next step in the same script, which runs the built binary and explicitly captures/echoes stderr on failure (`cat "${work}/cyclo.err" >&2`) specifically so failures are visible — the build step lacks that same care. Since this is a report-only, developer-facing tool (per the script's own header comment) rather than something on the coverage/correctness gate, the impact is purely a debugging-time inconvenience: a compile error becomes a 'why did this silently fail' detour rather than an immediately visible message. Severity: this is closer to trivial/minor than a functional defect — nothing is silently corrupted, no incorrect data is reported, and the fix is a one-line redirect change (drop `2>&1` or drop the redirect entirely) as suggested. I'd keep it at trivial-to-minor rather than upgrading it, since the blast radius is limited to local developer/CI ergonomics on a report-only tool.

---

## Trivial Claims (Unvalidated)

> These claims have NOT been independently validated. They are raw auditor observations marked Trivial that were excluded from validation to save time.

### Build Tooling, Lints & Repo Infrastructure

**[BTI-F3] json_escape omits control-character escaping**
- **Location:** tools/complexity/src/main.rs:540
- **Auditor Harness:** claude / sonnet (planner-shard)
- **Description:** `json_escape` only escapes `"` and `\`; it does not escape other JSON-significant control characters (e.g. a literal newline, tab, or other byte < 0x20 in a path or identifier) per RFC 8259. In practice the two callers pass a Rust identifier (which cannot contain such characters) and a filesystem-relative path (which, on a normal checkout, will not either), so this is not reachable in the repository's own tree today. It would only matter if the tool were pointed at a directory containing files with control characters in their names.
- **Suggestion:** Extend the match arm to also escape `\n`, `\r`, `\t`, and other control bytes (`c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32))`) for full JSON compliance, or note in a comment that inputs are assumed to be well-formed source paths.

### CLI Workflows & Diagnostics

**[CWD-M1] TOML string escapes double-interpreted as shell escapes in printf commands**
- **Location:** examples/least-authority/ritual.toml
- **Auditor Harness:** claude / sonnet (planner-shard)
- **Description:** Three `command` entries embed `\n` inside a TOML basic (double-quoted) string, e.g.:

```toml
command = ["/bin/sh", "-c", "printf 'model=%s publish-token=%s\n' \"${MODEL_API_KEY:+present}\" ... > /work/patch.txt"]
```

TOML basic strings interpret `\n` as an escape for an actual newline character before the shell ever sees the argument, so the `printf` format string that reaches `/bin/sh -c` already contains a literal embedded newline rather than the two-character sequence `\n`. The output is byte-identical to what the author intended (printf still emits one trailing newline), so this is not a functional bug, but a reader skimming the TOML source and reasoning about it as a shell command would reasonably expect `printf` itself to be interpreting `\n`, which it is not — the escape is consumed one layer earlier than it looks.
- **Suggestion:** Use a TOML literal string for the `-c` argument where practical (single quotes, no escape processing), or add a short comment noting that `\n` here is a TOML newline escape, not a shell one, to avoid confusing future edits to these commands.

---

## Decomposition Strategy

The PR was split into 7 subsystem(s): **Runtime Execution & Hermetic Providers** (29 files), **Sandbox & Host Isolation** (14 files), **CLI Workflows & Diagnostics** (31 files), **Core Domain, Definitions & Supporting Crates** (28 files), **Documentation, Roadmap & Planning** (49 files), **Build Tooling, Lints & Repo Infrastructure** (36 files), **Review Pipeline Artifacts** (55 files).

This is an unusually large diff (242 files, ~41k line changes) spanning a full milestone (M2.2 hermetic/OCI runtime providers). Rather than force it into the usual 4-6 cap, I split into 7 subsystems because the directories represent genuinely distinct, low-overlap concerns: the hermetic/OCI runtime execution engine (giwri-exec) is by far the largest and most security-sensitive piece and deserves isolation from the sandbox process-isolation layer (giwri-sandbox), which in turn is distinct from the CLI surface (giwri-cli + examples exercised through it). Core domain types (giwri-core/giwri-definition plus trivial dependency-only crate bumps) form a stable foundation consumed by the above. Documentation/plans, build-tooling/lints, and the auto-generated .code-review artifacts are each self-contained and would only dilute the code subsystems if merged in. I kept giwri-exec and giwri-sandbox separate despite their coupling (sandbox is invoked by exec) because each is independently reviewable and combining them would produce an oversized single subsystem covering two very different trust boundaries (process realization/secrets vs. kernel isolation).

---

## Pipeline Details

**Validation mode:** pre-injected context
**Fallback re-dispatches:** 1 of 10 claims (10%)
**Auditor routing mode:** cascade routing
**Planner attempts:** 9
**Planner failures:** 2
**Planner terminal failures:** 0
**Routing branches:** planner-sharded=7
**Merged RoD confidence:** high=0, medium=0, low=0
**Review limitations:** 0

| Phase      | Cost   | Agents | Time    |
|------------|--------|--------|---------|
| **Total**  | $19.12 | 34     | 17m 27s |
|            |        |        |         |
| Surveyor   | $0.30  | 1      | 2m 19s  |
| Auditors   | $16.94 | 22     | 13m 46s |
| Validators | $1.89  | 11     | 1m 21s  |

*762 input + 303,842 output tokens, 29,584,653 cache read, 1,975,519 cache write*
