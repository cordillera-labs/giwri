# Plan: unmapped paths are reported, and may refuse admission

**Date:** 2026-09-17
**Status:** Not Started
**Scope:** Slice 3 of `agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md`, and the only slice whose surface is new rather than changed. Every node under the project root that the grant neither includes nor excludes is reported at admission Capture as a `capture_unmapped` warning naming the shallowest such node, and a grant entry that matches nothing on the host is reported as `capture_pattern_unmatched`. The `[capture] unmapped` key slice 2 parsed takes effect: `"refuse"` at project scope, or at machine/user scope in a new local configuration file, refuses admission before any record is written, and the two scopes combine by OR. The admission walk descends unmapped directories listing names only, so grant entries beneath them are classified truthfully. The traversal core becomes one generic function over a sink, so a new bare `giwri status` command classifies the root without touching the store. Local policy never enters history: it changes whether admission proceeds, never what is captured.
**Consumes:** `agent-plans/2026-09-17-capture-allowlist-flip.md` (slice 2, must be Complete: unmapped is meaningless under a whole-root default, and the `unmapped` key must exist to be read); the parent plan's decisions 2 (descent and shallowest-node rules), 3 and 4, its "Reporting" section and "Classification algorithm"; `crates/giwri-engine/src/capture_walk.rs` (the six `preserve_*` entries, all taking `&ContentStore<P>`); `crates/giwri-engine/src/capture.rs` (`CaptureOutcome`, `record_observation`, `capture`/`capture_at`/`capture_within*`); `crates/giwri-cli/src/{capture_command,awaken_command,error_code,exec_error,project_resolution,cli}.rs`; `crates/giwri-engine/src/hermetic_store_tooling.rs` (`PASSED_VARIABLES`) and `process_environment.rs`; `docs/decentralized-project-state.md`, `docs/boundary-summon-semantics.md`.
**Unblocks:** later `giwri status` sections (frontier, pending Interment); the `.gitignore` seeding follow-up already deferred.
**Does not implement:** any change to what is captured (the walk lists unmapped directories and opens no file under them); any recorded or replicated form of the policy; a second machine-local key; glob patterns; size budgets.

## Design

The parent plan carries the rationale and the algorithm. What this slice settles beyond it:

- **Why the policy crosses into `giwri-engine` at all.** The refusal must happen *before* the `CaptureRecord` is written, and the walk that discovers the unmapped set is the same walk that produces the tree the record names. The alternative — walk, return the roots, let the CLI decide, then commit — either runs the traversal twice or splits `capture_at` into a two-phase API with a commit step the CLI must remember to call. So `capture`/`capture_at` take an already-resolved `UnmappedPolicy` value, decide inside, and refuse without writing; nothing below the CLI knows a configuration file exists. The type split below is what keeps that refusal off the explicit-Summon path.
- **Two families of warning, separated by type.** `CaptureOutcome::warnings()` stays `&[CaptureWarning]` (authored-location warnings from `useless_narrowing`). Host-derived observations arrive from a distinct accessor, `CaptureOutcome::host_warnings() -> &[HostWarning]`, with `HostWarning::{UnmappedRoot { path }, UnmatchedPattern { entry }}` defined in `giwri-engine`, threaded by `record_observation` from the walk. `error_code.rs` maps them to `MachineWarning`s with `CAPTURE_UNMAPPED_CODE` and `CAPTURE_PATTERN_UNMATCHED_CODE` beside `SANDBOX_HELPER_SHADOWED_CODE`, the precedent for a coded warning outside `warning_code`'s exhaustive match. They merge into the `MachineWarning` vector at the two places an admission Capture runs — `capture_command.rs` and `awaken_command.rs`; `execute.rs`'s pre-flight vector runs no Capture and is unchanged. `capture_warning_report` stays a pure function of `ProjectConfig`.
- **The refusal is enforced by type.** `capture`/`capture_at` return `AdmissionCaptureFailure { Capture(CaptureFailure), UnmappedRefused { roots } }`; `capture_within*` keep returning `CaptureFailure`, which has no such variant, so `awaken_command.rs`'s explicit-Summon catch-all cannot be handed a refusal to record as a `BoundaryFailure`. On the `capture` command the new type reaches `project_resolution::capture_failure`, which widens and gains the arm; on the `awaken` admission site it is matched explicitly into a new `ExecErrorKind::CaptureUnmappedRefused` with stable code `capture_unmapped_refused` (the `Capture(_)` arm keeps today's `admission(...)` mapping into `graph_instance_admission`). The message lists the unmapped roots and names which scope(s) demanded the refusal.
- **`capture` has no production caller in `giwri-engine`.** Its in-crate call sites (`instance_recovery.rs` ×2, `publish.rs` ×1) are all inside test functions, so the `UnmappedPolicy` parameter is production-threaded only through `capture_at` and its two CLI callers; the tests pass `Warn`.
- **The walk descends unmapped directories, listing only.** Stops are engine-reserved names and excluded subtrees, per the parent's decision 2. The cost is one directory listing per unmapped directory; no file beneath an unmapped node is opened, pinned by a test that places a mode-`000` regular file under an unmapped directory (a directory has no "unreadable but listable" state; a file does).
- **One traversal, two sinks.** The core (sorted listing, descent, link handling, disposition per node) becomes one generic function over a sink. `preserve_*` keep their signatures and drive the storing sink; `classify_root(root, boundary, reserved) -> Classification` drives a collecting sink and touches no store. `UnmatchedPattern` is computed against the full listing the walk now has.
- **The machine-local file.** `$XDG_CONFIG_HOME/giwri/config.toml` (default `~/.config/giwri/config.toml`), overridable by `GIWRI_CONFIG`; absent → defaults; required `giwri_local_schema = "0.1.0"`; exactly one key, `[capture] unmapped`. Read once per invocation by `crates/giwri-cli/src/local_config.rs`. It is the repository's first machine-local configuration file, and nothing needs adding for it to stay out of payloads: `PASSED_VARIABLES` is an allowlist and a Waking's environment is built from scratch. What this slice adds is a **regression guard** asserting `GIWRI_CONFIG` is absent from a hermetic child and from a Waking environment; if that test fails, that is a finding about the allowlist, not a reason to add a denylist.
- **`giwri status`** is a bare top-level command (the existing `Status` is a `ritual` subcommand; the two coexist). Its first section is Capture classification: included / excluded / unmapped roots (shallowest-node rule; excluded nodes nested under an include reported indented beneath it), reserved paths marked under included, unmatched grant entries, and the effective policy with each scope's provenance. For `include = []` it prints the one-sentence empty-grant statement. Read-only, through `resolve_project`; non-zero exit under `refuse` with unmapped nodes, so it doubles as a pre-flight check. On a pre-`0.5.0` project it fails with `unsupported_schema_version` like every other command.

## Implementation checklist

### 1. Tests first (red)

`giwri-definition`:
- [ ] classification unit tests over a synthetic listing: included / excluded / unmapped / traversal-ancestor cases; shallowest-node rule; nested-exclude reporting under an include; engine-reserved names excluded; an unmapped symlink is one leaf warning; a nested `giwri.toml` directory is one unmapped node; determinism across listing order

`giwri-engine`:
- [ ] admission Capture over a root with an unmapped sibling captures only the grant and yields one `capture_unmapped` warning at the shallowest node
- [ ] an explicit Capture Summon narrowing the grant yields **no** unmapped warnings and cannot be refused by any `UnmappedPolicy`; under `Refuse` it resolves normally and writes **no** `BoundaryFailure`
- [ ] nested junk under an unmapped directory yields exactly one warning; its directories are listed and no file under it is opened (a mode-`000` regular file beneath it; the walk succeeds)
- [ ] an excluded directory and an engine-reserved directory are never listed (an unlistable directory at each position; the walk succeeds)
- [ ] a directory that is only an ancestor of an include yields no warning
- [ ] a grant `include` or `exclude` entry matching nothing on the host yields one `capture_pattern_unmatched` warning and never a refusal under either policy; an entry under an unmapped ancestor is classified against the listing (`exclude = ["target/cache/"]` with `target/` unmapped → one `capture_unmapped`; zero `capture_pattern_unmatched` when `target/cache/` exists, one when it does not); an exclude beneath another exclude is `exclude_covered_by_exclude` from the relation and never a host warning
- [ ] `classify_root` over a populated root returns the same per-node dispositions `preserve_root` acts on (one traversal, two sinks) and leaves a fresh store with zero objects
- [ ] the host warnings surface on `CaptureOutcome::host_warnings()`; `CaptureOutcome::warnings()` stays `&[CaptureWarning]` and carries no host-derived entry
- [ ] `UnmappedPolicy::Refuse` with any unmapped node → `AdmissionCaptureFailure::UnmappedRefused` listing the roots, and **no** `CaptureRecord` is written (the store is untouched); a type-level pin that `capture_within*`'s error type is `CaptureFailure`, which has no such variant; the three in-crate test callers pass `Warn` and still succeed
- [ ] `UnmappedPolicy::Refuse` with a complete mapping → ordinary success; `Warn` with unmapped nodes → success with warnings

`giwri-cli`:
- [ ] local config: absent file → defaults; `unmapped = "refuse"` read; bad value / missing `giwri_local_schema` → located error naming the file; `GIWRI_CONFIG` override honoured
- [ ] regression guard on the hermetic allowlist: with `GIWRI_CONFIG` set in the parent, it is absent from a hermetic store-tooling child and from a Waking environment (`PASSED_VARIABLES` unchanged)
- [ ] `capture --json`: `CapturePayload.warnings` equals the length of the envelope's `warnings` array when both an authored warning and a host warning are present
- [ ] OR semantics: (project warn, local warn) → warn; (refuse, warn) → refuse; (warn, refuse) → refuse; (refuse, refuse) → refuse; the refusal message names which scope(s) demanded it
- [ ] `giwri status` prints the three classes and the effective policy with provenance; exits 0 with unmapped nodes under `warn`, non-zero under `refuse`; writes nothing to the store; under `include = []` prints the empty-grant sentence; immediately after `giwri init` in a populated root reports zero unmapped and zero unmatched, and an entry created afterwards is reported unmapped (in an empty root it is not, by decision 5)
- [ ] `capture_unmapped`, `capture_pattern_unmatched`, and `capture_unmapped_refused` codes are stable and enumerated with the others; `ExecErrorKind::CaptureUnmappedRefused` is in `every_capture_and_publish_infrastructure_exec_error_kind_has_a_stable_code`
- [ ] `awaken` under `refuse` with unmapped nodes exits with `capture_unmapped_refused` — not folded into `graph_instance_admission` — before any Activation becomes eligible

### 2. Engine

- [ ] factor the traversal core into one generic function over a sink; `preserve_*` keep their signatures and drive the storing sink; add `classify_root(root, boundary, reserved) -> Classification` over the collecting sink
- [ ] the walk descends unmapped directories (listing only) and stops only at engine-reserved names and excluded subtrees, with the module doc stating both reasons; `UnmatchedPattern` computed against the full listing
- [ ] `HostWarning::{UnmappedRoot, UnmatchedPattern}` on `CaptureOutcome::host_warnings()`, threaded by `record_observation`
- [ ] thread `UnmappedPolicy` into `capture`/`capture_at` **only**; `capture_within*` takes no policy, keeps `CaptureFailure`, and classifies nothing as unmapped
- [ ] `AdmissionCaptureFailure { Capture(CaptureFailure), UnmappedRefused { roots } }` returned by `capture`/`capture_at`; the refusal decided inside, before any record is written

### 3. CLI

- [ ] `crates/giwri-cli/src/local_config.rs`: XDG resolution, `GIWRI_CONFIG`, `giwri_local_schema`, single `[capture] unmapped` key
- [ ] resolve the effective policy (OR) in one place; pass the value into `giwri-engine`
- [ ] `CAPTURE_UNMAPPED_CODE` and `CAPTURE_PATTERN_UNMATCHED_CODE` in `error_code.rs`; host warnings mapped there and merged into the `MachineWarning` vector at `capture_command.rs` and `awaken_command.rs`; `execute.rs` unchanged; `capture_command.rs`'s `CapturePayload.warnings` sums both families
- [ ] `ExecErrorKind::CaptureUnmappedRefused` in `exec_error.rs` with its stable code, matched at the `awaken` admission site
- [ ] widen `project_resolution::capture_failure` to `AdmissionCaptureFailure` with the `UnmappedRefused` arm, and a test that the located code names the unmapped roots
- [ ] `giwri status` command (bare, top-level; Capture classification section over `classify_root`; reserved names from `grammar::reserved`; empty-grant sentence; ordinary `resolve_project`/schema refusals on an uninitialized or pre-`0.5.0` root)

### 4. Documentation

- [ ] `docs/authored-surface-schema.md`: the `unmapped` key's effect, classification, the shallowest-node rule and the descent rule with its two stated stops, the unmatched-entry warning, the case-folding caveat beside the existing portability caveats
- [ ] `docs/boundary-summon-semantics.md`: unmapped reporting and the refusal are pre-record and unrecorded; a Summon classifies nothing as unmapped; document `giwri status`, the machine-local configuration file, and `GIWRI_CONFIG` here beside the surface they query; cross-reference the layering section slice 1 wrote
- [ ] `docs/decentralized-project-state.md`: one paragraph that machine-local policy is never recorded or merged
- [ ] `DEFERRED.md`: entry for size-based admission budgets (rejected for now, with the reason)
- [ ] parent plan "Slices" table: mark slice 3 landed with the commit; parent `Status` → Complete

### 5. Validation

- [ ] `scripts/check.sh` (rules, alias, duplication ratchet, fmt, pedantic clippy `-D warnings`, workspace tests, coverage gate: 100% function coverage, zero uncovered lines in the LCOV export, the documented ≥99% region threshold)
- [ ] `scripts/dylint.sh`, `scripts/portable-check.sh`, `scripts/complexity.sh` (a new top-level command plausibly moves the ratchet); `cargo deny` if the local-config reader adds a dependency
- [ ] every edited doc passes `scripts/rules-check.sh`
- [ ] adding or changing `[capture] unmapped` and the local file changes no `CaptureRecord` byte (re-run slice 2's pin with the policy now read)
- [ ] `cargo clean` in the worktree after the gate

## Non-goals

No change to what any Capture produces. No recorded, replicated, or merged form of the policy. No second local key, and no local override of anything in `giwri.toml` other than escalating `unmapped`. Reading `.gitignore` at admission stays rejected.

## Review history

Cut from the parent plan on 2026-09-17 following round 6 of its review (`agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths-review-round-6.md`). That round's Q1 (why the policy crosses into the engine) is answered in the Design's first paragraph; its Q2 (`capture` has no production caller) in the fourth; its note on the "unreadable but listable directory" item is folded into the mode-`000` file test. No round of its own yet.
