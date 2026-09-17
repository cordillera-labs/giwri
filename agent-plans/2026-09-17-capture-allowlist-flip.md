# Plan: the Capture default flips to an explicit allowlist

**Date:** 2026-09-17
**Status:** Not Started
**Scope:** Slice 2 of `agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md`, and the only slice that breaks the authored surface. Omitting `[capture]`, or declaring it without `include`, becomes a located validation error; `include = []` stays the spelling for "capture nothing"; `giwri_schema` moves to `0.5.0` with the row `| 0.5.0 | 0.3.1 | 0.0.1 | 0.3.0 |`. Project-reserved paths — `giwri.toml` and every `[ritual.<alias>].path` — are always captured, never excludable, and their resolved set is recorded on `SourceRootEvidence` so a `0.5.0` record re-derives its own boundary. The two production walks that used `Capture::default()` to mean "everything" move to a `WholeRoot` boundary and the `Default` derive goes, so "capture nothing" cannot be reached by accident. `giwri init` writes a complete mapping of the root it finds. The `unmapped` key is parsed here so the `0.5.0` grammar is complete in one bump; it has no effect until slice 3.
**Consumes:** `agent-plans/2026-09-17-capture-boundary-relation.md` (slice 1, must be Complete: this slice widens `disposition` with `&ReservedPaths` and removes the whole-root arm slice 1 pinned); the parent plan's decisions 1, 2 (project-reserved half), 5 and 8; `crates/giwri-definition/src/grammar/documents.rs` (`SCHEMA_VERSION`, the bump rule at `:19-21`); `crates/giwri-definition/src/document.rs` (`SCHEMA_TABLE`, `DomainSchemas`, `CURRENT_SCHEMAS`, the frozen-row law); `docs/authored-surface-schema.md` §"Schema versions"; `crates/giwri-engine/src/capture.rs` (`SourceRootEvidence`, `CaptureRecord::to_canonical_bytes`, `record_observation`); `crates/giwri-engine/src/slot_observation.rs` and `publish_mutation.rs` (the two `Capture::default()` production sites); `crates/giwri-cli/src/init_command.rs`; the four `examples/*/giwri.toml`.
**Unblocks:** `agent-plans/2026-09-17-capture-unmapped-reporting.md` (slice 3): unmapped is meaningless under a whole-root default, so reporting waits on this flip.
**Does not implement:** any effect of the `unmapped` key, `HostWarning`, `AdmissionCaptureFailure`, the machine-local configuration file, `classify_root`, `giwri status` (all slice 3); versioned parsers for `0.4.0` documents; `.gitignore` seeding; size budgets.

## Design

The parent plan carries the rationale. What this slice settles beyond it:

- **The row is `| 0.5.0 | 0.3.1 | 0.0.1 | 0.3.0 |`.** The project domain is at `0.2.0` on the `0.4.0` row because the required `[project] id` was the first breaking `giwri.toml` change; this is the second, so it takes `0.3.0`. `[ritual]` stays `0.3.1` and `[fault_overlay]` stays `0.0.1`, so every normalized Ritual and fault-overlay identity is byte-identical across the row. The bump is minor under `grammar/documents.rs:19-21` because a previously valid manifest is refused. This build accepts exactly `0.5.0`; a `0.4.0` or older manifest is the ordinary `unsupported_schema_version` located error at the key.
- **The compatibility class is "written before `0.5.0`", not a version.** A `CaptureRecord` carries no project-domain version; `reserved` (and, for records whose author omitted `[capture]`, `include`) are absent on every record written before this slice and always present after. No `0.3.x` fixture survives in the workspace, so the byte-for-byte decode tests construct a pre-`0.5.0` record rather than finding one.
- **`ReservedPaths` is built once per admission Capture** — in `record_observation`/`capture_at`, where `SourceRootEvidence::new` and `CaptureBoundary::new` are constructed today — and handed to both, so the recorded `reserved` array is the set the walk used by construction. `SourceRootEvidence::new` takes `&ReservedPaths` rather than re-deriving from `config`. It threads to every grant-side boundary (`capture`, `capture_at`, `capture_within*`) and into `validate_refinement`; a selection side is built with `ReservedPaths::empty()`.
- **`disposition` gains `&ReservedPaths` and loses the whole-root arm.** Project-reserved paths are consulted first (equal or beneath → `Included`, proper ancestor → `Traverse`, before any exclude); then the slice-1 rules. `include` is `Vec<CapturePattern>`; the `None` arm slice 1 pinned becomes the red test that `CaptureIncludeRequired` is raised at parse instead.
- **The reserved-path exception to decision 8's pre-checks** is this slice's one change to a refinement answer: `SourceExcluded`/`IncludeExcluded` skip a selection entry that *is* a reserved path or a proper ancestor of one, deferring to the relation, which admits the reserved file and excludes its non-reserved siblings exactly as admission did. Pinned by a red test before the pre-checks change.
- **Engine-reserved wins at parse.** A `[ritual.<alias>].path` whose first segment is `.giwri` or `.git` is a located parse error. This is a refusal of a manifest that was previously accepted and already unusable (the walk never captures beneath those names); it rides the `0.5.0` bump rather than needing one of its own.
- **`useless_narrowing` moves to `ProjectConfig`** because it now needs the bindings: it emits `exclude_covers_reserved` (including reserved-ancestor covers) and `exclude_covered_by_exclude` from the same pass that emits `include_entirely_excluded`, and `exclude_refines_no_include`/`exclude_refines_empty_capture` retire with the default they described. `exclude_covered_by_exclude` is new behaviour, not a rename: today's `inert_exclude` warns only when an exclude is disjoint from every include.
- **`WholeRoot`** is a unit struct implementing `Boundary` beside `CaptureBoundary`, answering `Included` for every node (engine-reserved names stay the walk's concern). `slot_observation.rs`'s `tree`-slot walk and `publish_mutation.rs`'s `preserve_destination` use it. With those two moved and the parser's `None => Capture::default()` gone, the `Default` derive on `Capture` has no production caller and is removed, so a future "capture everything" that reaches for `Capture::default()` is a compile error.
- **`giwri init` writes a complete mapping.** `include` names the existing non-hidden top-level entries that are not well-known build or dependency directories; `exclude` names everything else it enumerated — hidden entries other than `.giwri`/`.git`, and the well-known build directories from one `const INIT_EXCLUDED_BUILD_DIRS`. An empty directory gets `include = []` with the decision-5 consequence in a comment. `giwri.toml` is not named. A comment on `unmapped` follows. The template's `[ritual.build]` stanza is already correct on the `0.4.0` tree; the uncomment test widens to cover it.
- **The `unmapped` key** parses to `Capture::unmapped: UnmappedPolicy` (`"warn"` default, `"refuse"`, anything else a located error naming the closed pair). It is a policy key, not a boundary key: it never reaches `SourceRootEvidence`, and this slice pins that adding or changing it changes no record byte. Nothing reads it until slice 3.

## Implementation checklist

### 1. Tests first (red)

`giwri-definition`:
- [ ] omitting `[capture]` under `0.5.0` is `CaptureIncludeRequired`, located at the document root, message names `include` and the `include = []` spelling; `[capture]` without `include` is the same kind located at `[capture]`; `include = []` still parses as an intentionally empty Capture
- [ ] `unmapped` absent → `Warn`; `"warn"` / `"refuse"` parse; any other string is a located error naming the closed pair
- [ ] the `0.5.0` row `| 0.5.0 | 0.3.1 | 0.0.1 | 0.3.0 |` is appended, moves only the `giwri.toml` domain, and leaves every prior row's domain versions byte-identical; `CURRENT_SCHEMAS` is the new row; a document declaring `giwri_schema = "0.4.0"` is the ordinary `unsupported_schema_version` located error at the key
- [ ] `ReservedPaths::from(&ProjectConfig)` (in `grammar/reserved.rs`) yields `PROJECT_MANIFEST` plus every binding path, converted at one site; `ReservedPaths::empty()` exists for selection sides; a `[ritual.<alias>].path` whose first segment is engine-reserved is a located parse error, the rule stated once in `reserved.rs`
- [ ] relation cases added to slice 1's shared list: project-reserved paths → `Included` regardless of `include` and regardless of a covering exclude; a proper ancestor of a reserved path → `Traverse` under an unmapped parent and under an excluded parent (nested tracked document at `rituals/ci.toml` with `include = ["src/"]`, then with `exclude = ["rituals/"]`); the whole-root (`include` absent) case is removed and its removal is the red `CaptureIncludeRequired` test above
- [ ] a binding whose path names a directory reserves the whole subtree: `[ritual.x] path = "rituals"` captures `rituals/**` under `include = ["src/"]` and an `exclude = ["rituals/notes/"]` is `exclude_covers_reserved`
- [ ] agreement test extended: with the case's real `ReservedPaths` handed to both sides, `grant_reaches` ≡ `disposition ∈ {Included, Traverse}` and `grant_authorizes` ≡ `disposition == Included`; a selection naming a reserved path under `include = ["src/"]` validates; the decision-8 reserved exception — `exclude = ["rituals/"]`, binding at `rituals/ci.toml`, selection exactly it → validates; selection `rituals/other.toml` → `IncludeExcluded` as today
- [ ] `exclude_refines_no_include` and `exclude_refines_empty_capture` are retired: `include = ["src/"]` + `exclude = ["target/"]` warns about nothing; `include_entirely_excluded` still fires from `ProjectConfig::useless_narrowing`, byte-identical message
- [ ] `include = ["a/"]`, `exclude = ["a/b/", "a/b/c/"]` yields exactly one `exclude_covered_by_exclude` warning, located at `capture.exclude[1]` and naming `a/b/` as the coverer; the same two excludes in the other order warn at `capture.exclude[0]`
- [ ] an `exclude` covering `giwri.toml`, a `[ritual.<alias>].path`, or a proper ancestor of one yields `exclude_covers_reserved` at `capture.exclude[i]` and is not honoured
- [ ] `include = []` with any exclude parses cleanly; an explicit Capture Summon selection against it is refused (decision 5's stated consequence, pinned)

`giwri-engine`:
- [ ] `WholeRoot`: `slot_observation.rs`'s `tree`-slot walk and `publish_mutation.rs`'s `preserve_destination` each observe a non-empty tree over a populated directory (one regression test per site); `Capture` no longer derives `Default` — `grep -rn 'Capture::default()' crates` returns the fixture sites only, enumerated in the item that audits them
- [ ] an explicit Capture Summon narrowing the grant (`capture_within*` under `RefinedBoundary`) captures a reserved path only when the selection names it (`giwri.toml` absent from a `src/`-only selection's tree; present when selected)
- [ ] `giwri.toml` and each `[ritual.<alias>].path` are captured under `include = ["src/"]`, including a binding nested under a directory the grant does not name and one nested under an excluded directory
- [ ] the recorded `SourceRootEvidence::reserved` equals the `ReservedPaths` the admission walk was given, for a `giwri.toml` with two bindings (one constructor site)
- [ ] decode/replay: a `0.5.0` `CaptureRecord` **alone** (its `include`, `exclude`, and `reserved` members) re-derives the boundary and reproduces the captured tree byte-for-byte, and still does after a `[ritual.new]` binding is added to `giwri.toml`; a constructed pre-`0.5.0` record without `reserved` (and one without `include`) decodes to its original bytes; a record written under `0.5.0` always carries both, `reserved` sorted and containing `giwri.toml`
- [ ] adding or changing `[capture] unmapped` changes no `CaptureRecord` byte and no `ContentDigest`
- [ ] fixture-semantics migration: every `[project]` fixture that omits `[capture]` still parses and captures the tree its test expects once it carries an include set (see phase 2)

`giwri-cli`:
- [ ] `giwri init` writes an **uncommented**, valid `[capture]` block that is a complete mapping of the root at init time (per Design); an empty directory gets `include = []` with the decision-5 comment; `giwri.toml` is not named; two inits over the same populated root produce the same block. The existing `init_command.rs` tests asserting `include.is_none()` and asserting the commented block uncomments cleanly invert accordingly, and the uncomment test widens to the `[ritual.build]` stanza
- [ ] the four `examples/*/giwri.toml` validate under `0.5.0`: all four are edited (`boundary-summons` has `include = ["src"]` but no `[ritual.<alias>]` binding; none declares an `exclude`, so at least one gains one that a grant-exclude refusal test exercises)

### 2. Definition surface

- [ ] add the `0.5.0` row to `SCHEMA_TABLE` (project domain `0.3.0`, ritual and fault-overlay unchanged) and the append-only mapping table in `docs/authored-surface-schema.md`
- [ ] `Capture::include: Vec<CapturePattern>`; remove `uses_default_whole_root`; add `unmapped: UnmappedPolicy`; remove the `Default` derive
- [ ] `CaptureIncludeRequired` error kind, message, and machine code
- [ ] bump `SCHEMA_VERSION` to `0.5.0` and re-spell every `giwri_schema = ` string in the workspace (one constant governs every authored file, Ritual documents included)
- [ ] **fixture-semantics migration** (a semantic change, not a string bump): re-run `grep -rn "\[project\]" crates --include='*.rs'` first (70 sites in 20 files on the `0.4.0` tree, four of them in `giwri-definition` — `document.rs`, `error.rs`, `grammar/project_config.rs`, `grammar/tests.rs` — beside the CLI, engine and `crates/giwri-cli/tests/` sites) and give every fixture that omits `[capture]` an include set that captures the tree its test expects; shared fixture text gets `include = ["src/"]` unless the test's tree needs otherwise
- [ ] retire `ExcludeRefinesEmptyCapture` and `ExcludeRefinesNoInclude` from `CaptureWarningKind` and shrink `error_code::warning_code`'s match; add `ExcludeCoversReserved` and `ExcludeCoveredByExclude { exclude, covered_by }` with codes `exclude_covers_reserved`, `exclude_covered_by_exclude`
- [ ] `grammar/reserved.rs`: `ReservedPaths` with its single `ProjectConfig` constructor, `empty()`, and the engine-wins precedence rule; `RitualBinding` parse refuses an engine-reserved first segment with a located error
- [ ] `capture_disposition::disposition` takes `&ReservedPaths`; project-reserved rule and reserved-ancestor `Traverse` added ahead of the excludes; the whole-root arm removed
- [ ] `validate_refinement` takes `&ReservedPaths` for the grant side; the `SourceExcluded`/`IncludeExcluded` pre-checks skip reserved entries and their ancestors, deferring to the relation
- [ ] `useless_narrowing` moves to `ProjectConfig`; `capture_warning_report` and `record_observation` call the moved function
- [ ] rewrite the whole-root-default statements enumerated in the parent plan's "Why an authored-surface break" (re-run the `grep` first; the two `SourceRootEvidence` docs are reworded as historical, not deleted; the `init_command.rs` sites fall to phase 4) to the allowlist law
- [ ] update every caller of the removed `Option`; audit every `Capture::default()` — the two production whole-root sites move to `WholeRoot` (phase 3), the rest are fixtures and are rewritten as literals

### 3. Engine

- [ ] `capture_walk.rs`: `CaptureBoundary::new(&Capture, &ReservedPaths)`; grant-side boundaries pass `ReservedPaths::from(&ProjectConfig)` and `RefinedBoundary` builds its selection side with `ReservedPaths::empty()`; add `WholeRoot: Boundary` beside `CaptureBoundary` and move `slot_observation.rs` and `publish_mutation.rs` onto it
- [ ] thread `ReservedPaths` into every grant-side boundary (`capture`, `capture_at`, `capture_within*`), built **once** per admission Capture in `record_observation`/`capture_at` and handed to both the boundary and the evidence
- [ ] `SourceRootEvidence::include` stays `Option` for decoding and the encoder always emits it for new records; add the optional `reserved` member (sorted resolved reserved paths, as `CapturePattern` strings like `include`/`exclude`), always emitted for new records, absent on decoded pre-`0.5.0` records; `SourceRootEvidence::new` takes `&ReservedPaths`; the boundary re-derivation used by the replay test reads the record alone

### 4. CLI

- [ ] `giwri init` scaffolding: complete-mapping `include`/`exclude`, `INIT_EXCLUDED_BUILD_DIRS`, project-reserved paths omitted, the empty-root comment, the `unmapped` comment
- [ ] the four `examples/*/giwri.toml` edited per phase 1

### 5. Documentation

- [ ] `docs/authored-surface-schema.md`: rewrite the `[capture]` paragraphs (allowlist, `include` required, project-reserved paths and the engine-reserved precedence for binding paths, the `unmapped` key as parsed — its effect is documented by slice 3 —, the empty-grant consequence), rewrite the narrowing-warning sentence alongside the preservation-first one, add the `| 0.5.0 | 0.3.1 | 0.0.1 | 0.3.0 |` row and its prose (the project-domain bump covers both the `giwri.toml` break and the `SourceRootEvidence.reserved` member), state that a directory-valued binding path reserves its subtree, update the worked example and the "Explicitly rejected" list (glob patterns, admission-time `.gitignore`, versioned parsers). `crates/giwri-definition/src/worked_example.rs` `include_str!`s this document, so its worked example and the code fixture move together
- [ ] `docs/boundary-summon-semantics.md`: admission Capture section — the grant is the explicit include set; project-reserved paths and their ancestors are always captured; Summons still only narrow and keep today's grant-exclude refusals (decision 8), with the reserved exception; a Summon captures a reserved path only when it names one; `preserve_destination` and `tree` slots take the whole root through `WholeRoot`, not the grant
- [ ] new section in `docs/retention-residency-and-archive-semantics.md` stating the dedup-inversion rationale (stable junk costs once, churning junk costs every admission) and pointing at reclamation for already-admitted content
- [ ] `docs/roadmap.md`: place this slice (a V1 authored-surface break, before the schema freeze in `docs/persistence-schema-freeze-requirements.md`); `docs/persistence-schema-freeze-requirements.md` §11 ("portable external source/root/scope evidence") names the `reserved` member as part of the frozen Capture evidence
- [ ] parent plan "Slices" table: mark slice 2 landed with the commit

### 6. Validation

- [ ] `scripts/check.sh` (rules, alias, duplication ratchet, fmt, pedantic clippy `-D warnings`, workspace tests, coverage gate: 100% function coverage, zero uncovered lines in the LCOV export, the documented ≥99% region threshold)
- [ ] `scripts/dylint.sh`, `scripts/portable-check.sh`, `scripts/complexity.sh`
- [ ] every edited doc passes `scripts/rules-check.sh`
- [ ] confirm no constructed pre-`0.5.0` `CaptureRecord` fixture's bytes changed (the `reserved` and `include` members are absent on each)
- [ ] `cargo clean` in the worktree after the gate

## Non-goals

No effect of `unmapped`; no host-derived warning; no refusal at admission for any reason this slice introduces; no `giwri status`; no machine-local file. A grant entry that matches nothing on the host is silently inert in this slice exactly as today, and slice 3 gives it its warning.

## Review history

Cut from the parent plan on 2026-09-17 following round 6 of its review (`agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths-review-round-6.md`). That round's P1 and P2 (the mapping row and the compatibility class) are folded here as the Design's first two paragraphs; P3's inventory correction lives in the parent's decision 1 and in this slice's `Consumes`; P4's census is re-run by phase 2 rather than carried. No round of its own yet.
