# Plan: `giwri status` reports the Capture classification

**Date:** 2026-09-17
**Status:** Not Started
**Scope:** Slice 4 of `agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md`, and the only slice that adds an operator-facing command. A new bare top-level `giwri status` classifies the project root against the tracked grant without executing anything and prints the first of the command's eventual sections: included, excluded and unmapped roots under the shallowest-node rule, project-reserved paths marked under included, grant entries that match nothing on the host, and the effective `unmapped` policy with each scope's provenance. It runs over slice 3's `classify_root` and writes nothing — no object, no record, no engine substrate — and exits non-zero when the effective policy is `refuse` and the root holds an unmapped node, so the command doubles as a pre-flight check for admission.
**Consumes:** `agent-plans/2026-09-17-capture-unmapped-reporting.md` (slice 3, must be Complete: `Classification`, `classify_root`, the two-sink traversal core, `UnmappedPolicy` and the machine-local file that resolves it, and the `HostWarning` vocabulary the report's wording matches); the parent plan's "Reporting" section on `giwri status` and its decisions 2 and 5; `agent-plans/2026-09-17-capture-allowlist-flip.md` (slice 2) for `ReservedPaths`, `ReservedPaths::from(&ProjectConfig)`, `CaptureBoundary::new(&Capture, &ReservedPaths)` and its `reserved()` accessor, and the `0.5.0` row whose absence is the pre-`0.5.0` refusal; `crates/giwri-engine/src/capture_walk.rs` (`classify_root`, `CaptureBoundary`, `ReservedNamePolicy::FirstSegment`); `crates/giwri-cli/src/cli.rs` (`Command`, and the existing `RitualCommand::Status`); `crates/giwri-cli/src/execute.rs` (the exhaustive top-level match, `dispatch_capture`'s anchored resolution, and the `EXIT_SUCCESS`/`EXIT_FAILURE` decision a successfully rendered unsound report already makes); `crates/giwri-cli/src/project_resolution.rs` (`resolve_anchored_project` and the two-resolutions argument in its doc); `docs/boundary-summon-semantics.md`, `docs/authored-surface-schema.md`.
**Unblocks:** the command's later sections — frontier, pending Interment, and the rest of the one-stop operator summary the parent names and shapes it for.
**Does not implement:** any section of `giwri status` after the Capture classification; any change to what a Capture produces, refuses or reports (the admission warnings and the refusal are slice 3's and are unchanged here); any write of any kind; a machine-local key beyond the one slice 3 reads; `giwri ritual status`, which is a different command answering a Ritual-history question and is untouched.

## Design

The parent plan holds the command's rationale and the shape of its first section. What this slice settles beyond it:

- **A bare top-level command, beside the Ritual one.** The existing `Status` is a variant of `RitualCommand`, so `Command::Status` and `RitualCommand::Status` coexist without a clap collision: `giwri status` and `giwri ritual status` are two spellings at two depths. The bare form is the operator's project summary and is the one this slice adds; the Ritual form keeps its subject, its output and its tests. `execute.rs`'s top-level match is exhaustive over `Command` and every non-document arm returns its own `dispatch_*`, so the new variant costs one arm, `dispatch_status`, beside `dispatch_capture`.
- **The classification comes from the engine, and so does the boundary.** The command does not build a `CaptureBoundary`, and the CLI learns nothing about `ReservedPaths`. The engine gains one entry beside `classify_root` — `classify_project_at(anchor, at, &ProjectConfig) -> Classification` — which derives `ReservedPaths` from the configuration, constructs the grant-side `CaptureBoundary` with it, and calls `classify_root`. That keeps every grant-side construction of the reserved set inside `giwri-engine` beside the two the admission and Summon paths already make, so the single-derivation rule stays a rule about three named engine sites rather than becoming a rule with a CLI exception. `classify_root` itself keeps the shape slice 3 gives it — the concrete grant-side boundary, the reserved set read back out of it — and stays available to callers that already hold a boundary.
- **The root is resolved once, and held.** The command resolves through `resolve_anchored_project`, as `dispatch_capture` does, and hands the anchor to the classifier — which is why the engine entry is the `_at` spelling, matching `preserve_anchored_at`, `preserve_root_at` and `preserve_subtree_at`. The unanchored `resolve_project` discards the descriptor and returns a pathname the classifier would resolve a second time, which is the seam `resolve_anchored_project`'s own doc exists to close: a report that reads one directory's `giwri.toml` and lists another is wrong in exactly the quiet way a read-only command makes easy to miss. Nothing durable follows the read, so the cost of being right here is one parameter.
- **What the section prints.** Included roots, each with the excluded nodes nested beneath it indented under it and its project-reserved paths marked as reserved; excluded roots; unmapped roots, shallowest-node only; then the grant entries no visited node equalled; then the effective policy. Three classes and two lists, in that order, because that is the order an operator reads them in: what is captured, what is not, and what nobody has spoken for.
- **The empty grant is stated, not left to an empty list.** Under `include = []` the command prints the one-sentence statement that the project captures only its reserved paths and that nothing can be unmapped against an empty grant, rather than printing three empty classes and letting the operator infer decision 5 from silence.
- **The policy line carries its provenance.** The effective policy is the OR of two scopes, so printing only the result hides which one demanded it. The line names each scope's value and where it came from: the project's from `giwri.toml`, the machine/user's from the local configuration file at the path that was actually read — the `GIWRI_CONFIG` override, or the resolved XDG path — or "absent, default" when no such file exists. That is the same information slice 3's refusal message carries, for the same reason: an operator who meets a refusal needs to know which file to edit.
- **The exit code is part of the report.** A successfully rendered report exits non-zero when the effective policy is `refuse` and at least one unmapped node was found, which is exactly the state in which the next `giwri awaken` would refuse admission. This is the shape `execute.rs` already uses, where a report that renders correctly still returns `EXIT_FAILURE` because the thing it reported is unsound. Under `warn`, unmapped nodes are reported and the exit is zero. An uninitialized root, a pre-`0.5.0` project and every other resolution refusal exit through the ordinary error path with today's located codes; the migration message for a pre-`0.5.0` project stays `unsupported_schema_version`, which names `include`, not this command.
- **Read-only is a property to assert, not to claim.** The engine substrate is created lazily on first `awaken`/`capture`, so a `giwri status` in an initialized root that has never captured must leave the root with no substrate at all, and one in a root that has must leave its object count unchanged. Both are assertable, and the collecting sink is what makes them true.

## Implementation checklist

Items marked *(guard)* pass on the tree this slice starts from and exist so a regression is named rather than discovered.

### 1. Tests first

`giwri-engine`:
- [ ] `classify_project_at` derives the reserved set and the grant-side boundary from the `ProjectConfig` it is given and returns the same `Classification` that `classify_root` returns for a boundary built by hand from the same configuration; it preserves nothing

`giwri-cli`:
- [ ] `giwri status` prints included, excluded and unmapped roots under the shallowest-node rule, with excluded nodes nested and indented under their including root and project-reserved paths marked as reserved
- [ ] grant entries matching nothing on the host are listed; an entry beneath an unmapped ancestor is listed or not according to what the listing found
- [ ] the effective policy line names both scopes' values and the provenance of each: `giwri.toml`, the local file at the path actually read, and "absent" when there is none; the four OR combinations print the effective value they resolve to
- [ ] exit is zero with unmapped nodes under `warn`, non-zero under `refuse` with at least one unmapped node, and zero under `refuse` with none
- [ ] the command writes nothing: in an initialized root that has never captured no engine substrate exists afterwards, and in one that has, the object count is unchanged
- [ ] under `include = []` the empty-grant sentence is printed and no class list is
- [ ] immediately after `giwri init` in a populated root the report has zero unmapped and zero unmatched entries; an entry created afterwards is reported unmapped, and in an empty root nothing is
- [ ] an uninitialized root and a pre-`0.5.0` project refuse through the ordinary error path with their existing located codes, `unsupported_schema_version` among them
- [ ] the report is rendered from a root resolved and held once: the classifier receives the anchor, not a pathname
- [ ] *(guard)* `giwri ritual status` parses and behaves exactly as today, and both spellings are reachable from the top-level match

### 2. Engine

- [ ] `classify_project_at(anchor, at, &ProjectConfig) -> Classification` beside `classify_root` in `capture_walk.rs`, deriving `ReservedPaths` and constructing the grant-side `CaptureBoundary` itself, with its doc stating that this is the third and last grant-side construction site and why it is here rather than in the caller

### 3. CLI

- [ ] `Command::Status` in `cli.rs`, beside the existing subcommands and distinct from `RitualCommand::Status`
- [ ] `dispatch_status` in `execute.rs`, resolving through `resolve_anchored_project` and owning its own exit-code decision (non-zero from a successfully rendered report under `refuse` with unmapped nodes)
- [ ] the Capture classification section itself: the three classes in order, nesting and reserved marking, unmatched entries, the empty-grant sentence, and the effective policy with each scope's provenance

### 4. Documentation

- [ ] `docs/boundary-summon-semantics.md`: `giwri status` as the read-only classification report, what it prints, that it records nothing, and its non-zero exit under `refuse`, cross-referenced to the unmapped reporting the same document already describes
- [ ] `docs/authored-surface-schema.md`: one sentence that the classification an author's `include`/`exclude` produces is inspectable without capturing, and that a pre-`0.5.0` project meets `unsupported_schema_version` here as everywhere
- [ ] parent plan "Slices" table: mark slice 4 landed with the commit; parent `Status` → Complete

### 5. Validation

- [ ] `scripts/check.sh` (rules, alias, duplication ratchet, fmt, pedantic clippy `-D warnings`, workspace tests, coverage gate: 100% function coverage, zero uncovered lines in the LCOV export, the documented ≥99% region threshold)
- [ ] `scripts/complexity.sh` (a new top-level command and a report renderer plausibly move the ratchet), `scripts/dylint.sh`, `scripts/portable-check.sh`
- [ ] every edited doc passes `scripts/rules-check.sh`
- [ ] `cargo clean` in the worktree after the gate

## Non-goals

No section of the command beyond Capture classification. No change to admission Capture: the `capture_unmapped` and `capture_pattern_unmatched` warnings, the refusal and its codes are slice 3's and are not touched, and this command is not a second place where the policy is decided — it reports the one slice 3 resolves. No write, no substrate creation, no second derivation of `ReservedPaths`, and no widening of the `Boundary` trait. `giwri ritual status` is not renamed, moved, or folded into the bare form.

## Review history

Cut out of `agent-plans/2026-09-17-capture-unmapped-reporting.md` on 2026-09-17, after round 2 of that slice's review. The trigger was pre-committed in round 1 — if round 2 pushed the slice past the mid-forties of checklist items without retiring anything, the command was the natural second cut, because it consumes `classify_root` and nothing else consumes it — and round 2 fired it at 47 items with nothing retired. Three of that round's nine findings were consequences of the command rather than of the reporting: who builds the boundary it classifies under, which resolver it uses, and how a reserved set reaches a generic walk. The first two are settled in this plan's Design (the engine builds both, and the anchored resolution is used); the third was settled in slice 3 by giving `classify_root` the concrete grant-side boundary, which this slice consumes unchanged. The owner approved the cut on the round's convergence evidence; this plan enters review as a new line at round 1.
