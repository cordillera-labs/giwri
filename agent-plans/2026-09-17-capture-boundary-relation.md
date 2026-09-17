# Plan: one Capture boundary relation, one reserved grammar

**Date:** 2026-09-17
**Status:** Not Started
**Scope:** Slice 1 of `agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md`. State the Capture boundary relation once, in the definition layer (`crates/giwri-definition/src/capture_disposition.rs`), and make the three places that currently restate it — the admission walk's `CaptureBoundary::participation`, the two refinement predicates `grant_reaches`/`grant_authorizes`, and `Capture::useless_narrowing` — read it instead. Move the engine-reserved names into the authored-grammar module family (`crates/giwri-definition/src/grammar/reserved.rs`) so that no production code outside it spells `.giwri` or `.git`, and extend the existing `rules-check.sh` literal rule to hold that. **Behaviour-preserving:** the whole-root default stands, every refinement refusal keeps its variant and message, every `CaptureRecord` fixture decodes to the same bytes, and the new `Unmapped` disposition is exactly what the walk today calls `Skip` for a node the grant does not name. Closes `DEFERRED.md` "One shared relation for the capture boundary algebra (2026-09-04)" by its first option.
**Consumes:** the parent plan's decisions 7 and 8 and the engine-reserved half of decision 2; `crates/giwri-engine/src/capture_walk.rs` (`Participation`, `Boundary`, `CaptureBoundary`, `RefinedBoundary`, `conjoin`); `crates/giwri-definition/src/capture_refinement.rs` (`grant_reaches`, `grant_authorizes`, `validate_refinement`, `covers`, `reachable_from`); `crates/giwri-definition/src/project.rs` (`Capture`, `useless_narrowing`, `read_optional_patterns`); `crates/giwri-definition/src/scope.rs:32` (`ENGINE_RESERVED_CAPTURE_SEGMENTS`); `crates/giwri-engine/src/reserved_name_policy.rs` (its one importer); `crates/giwri-engine/src/publish.rs:2240` (`ENGINE_ROOT`); the `grammar/` module family and the production-region scan mechanism in `scripts/rules-check.sh` that `agent-plans/2026-09-05-authored-grammar-centralization.md` (Complete) established.
**Unblocks:** `agent-plans/2026-09-17-capture-allowlist-flip.md` (slice 2), which widens the relation with `ReservedPaths` and removes the whole-root default; `agent-plans/2026-09-17-capture-unmapped-reporting.md` (slice 3), which gives `Unmapped` its report.
**Does not implement:** any change to what is captured or refused; `ReservedPaths` or project-reserved paths (slice 2); the `0.5.0` row or `include: Vec` (slice 2); `WholeRoot` (slice 2 — the hazard it answers does not exist while `include` is `Option`); descent of unmapped directories, `HostWarning`, `classify_root`, `giwri status` (slice 3); any new authored warning (`exclude_covers_reserved`, `exclude_covered_by_exclude` are slice 2's, with the retirements they pair with).

## Design

The parent plan holds the rationale (decision 7: the relation is a pure function of the authored table and `giwri.toml` is the single authority; decision 8: refinement keeps every refusal). What this slice fixes is the shape the relation takes while the whole-root default still stands, so the executor is not left to guess:

- **Signature in this slice:** `disposition(capture: &Capture, node: &CapturePattern) -> Disposition`. Slice 2 adds the `&ReservedPaths` parameter; nothing in this slice reads the bindings.
- **`Disposition::{Included, Traverse, Excluded { by: ExcludeIndex }, Unmapped}`**, as the parent specifies. Under the present `include: Option<Vec<_>>`: `None` (the whole-root default) answers `Included` for every node no exclude covers; `Some([])` answers `Excluded { by: ExcludeIndex::EmptyGrant }` for every node; otherwise excludes win outright with their authored index, then an include equal to or containing the node → `Included`, a proper ancestor of an include → `Traverse`, else `Unmapped`. Engine-reserved names never reach the relation: the walk answers them first, as today.
- **`Unmapped` and `Excluded` are indistinguishable to this slice's walk.** Both map to what `Skip` did — no capture, no descent. The split exists so slice 3 can report one and not the other; here it is pinned only by the relation's own tests and by the walk-parity test below. The parent's "descend unmapped directories" rule is slice 3's.
- **`Participation` retires.** `CaptureBoundary::participation` returns `Disposition` by calling the relation; `RefinedBoundary::conjoin` is re-derived over the four states (either side `Excluded`/`Unmapped` → `Excluded`; both `Included` → `Included`; otherwise `Traverse`), which is what makes "a `RefinedBoundary` never answers `Unmapped`" a property of the type rather than a rule the walk remembers; every `== Participation::Skip` site is revisited.
- **The refinement predicates re-express, nothing else moves.** `grant_reaches(grant, source)` ≡ `disposition ∈ {Included, Traverse}`; `grant_authorizes(grant, pattern)` ≡ `disposition == Included`. `covers` and `reachable_from` stay as `capture_containment` helpers the relation itself uses. `validate_refinement`'s `SourceExcluded`/`IncludeExcluded` pre-checks stay ahead of the predicates, so the parent's decision-8 guarantees (a)–(c) hold; the reserved-path exception to those pre-checks is slice 2's, because it needs `ReservedPaths`.
- **`useless_narrowing` stays on `Capture`** (moving it to `ProjectConfig` is motivated by the bindings, which slice 2 introduces) but reads each include's disposition and maps `Excluded { by }` to `include_entirely_excluded { include, exclude: by }`, byte-identical message, retiring `swallowing_exclude`. `exclude_refines_no_include` and `exclude_refines_empty_capture` keep firing exactly as today; they retire with the default in slice 2.
- **`ExcludeIndex` is authored order.** `read_optional_patterns` pushes in authored order with no sort or dedupe, which is the order the existing `capture.exclude[i]` warning locations index; the module doc states the invariant.
- **The reserved grammar, engine half.** `grammar/reserved.rs` holds `ENGINE_RESERVED_CAPTURE_SEGMENTS` (moved from `scope.rs`, same public name, re-exported from `lib.rs` so `reserved_name_policy.rs`'s import path keeps compiling or is updated in the same change) and re-exports `PROJECT_MANIFEST` from `grammar::documents` without redefining it. `publish.rs`'s private `ENGINE_ROOT` becomes an import. The `rules-check.sh` rule that already refuses the manifest name as a literal in production code is extended to `.giwri` and `.git` — one rule, one exclusion list, the same production-region mechanism (scan stops at a file's first top-level `#[cfg(test)]`; `grammar/` is exempt) — with its `rules-check.test.sh` fixture written first. Any non-test literal the extended scan finds beyond `publish.rs` is migrated in the same item; the executor enumerates them from the scan's own output rather than from this plan.

## Implementation checklist

### 0. Record the layering decision

- [ ] `docs/boundary-summon-semantics.md`: a short section stating that the Capture boundary relation is authoritative in the definition layer (`capture_disposition`), that the executor composes and traverses it and states no algebra of its own, and why (pure relation; `giwri.toml` is the authority; one statement for validation, traversal, and — later — status). This discharges the deferred entry's prerequisite before any implementation moves.
- [ ] `DEFERRED.md`: flip "One shared relation for the capture boundary algebra (2026-09-04)" to In Progress, naming this plan and quoting the prerequisite it discharges; strike the **Until then** clause "the refinement validator names the walk predicate as canonical in its own prose", which phase 2 makes false.

### 1. Tests first (red)

`giwri-definition` (`capture_disposition.rs`, new):
- [ ] table-driven relation tests over one shared case list: exclude precedence, with `Excluded { by }` naming the winning exclude's index; include equal / contains → `Included`; proper ancestor of an include → `Traverse`; nothing said → `Unmapped`; `include` absent → `Included` for every node no exclude covers (the whole-root default, pinned so slice 2's removal is a red test there); `include = []` → every node `Excluded { by: EmptyGrant }`; a narrower exclude inside an include → `Excluded`; case-folding specimen (`exclude = ["target/"]`, node `Target` → `Unmapped`)
- [ ] `ExcludeIndex` invariant: the index the relation carries equals the authored position and the existing `capture.exclude[i]` location for every case in the shared list
- [ ] the ancestor-widening and sibling-widening regression specimens the deferred entry names both hold when `capture_refinement.rs` is expressed over the relation
- [ ] agreement test: for every case in the shared list, `grant_reaches` ≡ `disposition ∈ {Included, Traverse}` and `grant_authorizes` ≡ `disposition == Included`
- [ ] decision 8 (no behaviour change): every existing `capture_refinement.rs` test keeps its asserted variant; `IncludeExcluded`/`SourceExcluded` still fire before any authorization refusal; new negative pin — grant `include = ["src/"]`, `exclude = ["src/generated/"]`, selection `include = ["src/"]` validates, and the walk over it prunes `src/generated/`
- [ ] `useless_narrowing`: `include_entirely_excluded` still fires and names the swallowing exclude via `Excluded { by }`, byte-identical message to today's; `exclude_refines_no_include` and `exclude_refines_empty_capture` unchanged; `swallowing_exclude` is gone

`giwri-definition` (`grammar/reserved.rs`, new) and `scripts/`:
- [ ] `ENGINE_RESERVED_CAPTURE_SEGMENTS` is reachable at its old public path and from `grammar::reserved`; `scope.rs`'s own use (`:236`) reads the moved constant; `PROJECT_MANIFEST` is the same item through both paths
- [ ] `scripts/rules-check.test.sh`: a fixture spelling `".giwri"` or `".git"` as a literal in non-test Rust outside `grammar/` fails; the same literal inside a `#[cfg(test)]` region or in `grammar/` passes; the existing `giwri.toml` fixtures keep passing — the extension is to the existing rule, not a second rule

`giwri-engine` (`capture_walk.rs`):
- [ ] walk parity: for every case in the shared list, `CaptureBoundary::participation`'s answer maps `Take ↔ Included`, `Traverse ↔ Traverse`, `Skip ↔ {Excluded, Unmapped}`; every existing `capture_walk.rs` and `capture.rs` test passes unchanged
- [ ] `conjoin` over the four × four table: either side `Excluded`/`Unmapped` → `Excluded`; both `Included` → `Included`; otherwise `Traverse`; a `RefinedBoundary` over any grant × selection pair from the shared list never answers `Unmapped` (exhaustive)
- [ ] every existing `CaptureRecord` fixture decodes to the same bytes and every existing capture test's tree digest is unchanged (the no-behaviour-change pin for the slice as a whole)

### 2. The relation and the grammar

- [ ] add `crates/giwri-definition/src/grammar/reserved.rs`: move `ENGINE_RESERVED_CAPTURE_SEGMENTS` from `scope.rs` (same public name, re-exported from `lib.rs`), re-export `PROJECT_MANIFEST` from `grammar::documents`; module doc states that the reserved grammar has one home and that slice 2 adds `ReservedPaths` here
- [ ] replace `publish.rs:2240` `ENGINE_ROOT` with the import; point `reserved_name_policy.rs` at `grammar::reserved`; migrate whatever other non-test literal the extended scan reports
- [ ] `scripts/rules-check.sh`: extend the manifest-name literal rule to `.giwri` and `.git` (one rule, one exclusion list), fixture from phase 1 green
- [ ] add `capture_disposition.rs` with `Disposition`, `ExcludeIndex` (including the `EmptyGrant` sentinel, displayed as `include = []`), `disposition(capture, node)`, the whole-root and empty-grant rules, and the authored-order invariant in the module doc, documented as the single statement of the boundary relation
- [ ] re-express `capture_refinement.rs`'s `grant_reaches` and `grant_authorizes` over it; its module prose stops naming the walk predicate as canonical and names the relation instead; the `SourceExcluded`/`IncludeExcluded` checks stay ahead of the predicates
- [ ] `useless_narrowing` reads each include's disposition, maps `Excluded { by }` to `include_entirely_excluded`, and `swallowing_exclude` is removed
- [ ] `capture_walk.rs`: retire `Participation`; `CaptureBoundary::participation` returns `Disposition` by calling the relation and states no algebra of its own; `conjoin` re-derived per phase 1; every `== Participation::Skip` site revisited; `Unmapped` handled exactly as `Excluded` by the descent (no capture, no listing), with a one-line comment naming slice 3 as the place that changes

### 3. Documentation

- [ ] `DEFERRED.md`: flip the entry to Completed, naming `capture_disposition.rs` and this plan
- [ ] `scope.rs` and `capture_walk.rs` module docs: the reserved names live in `grammar::reserved`; the boundary relation lives in `capture_disposition`
- [ ] parent plan `agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md` "Slices" table: mark slice 1 landed with the commit

### 4. Validation

- [ ] `scripts/check.sh` (rules, alias, duplication ratchet, fmt, pedantic clippy `-D warnings`, workspace tests, coverage gate: 100% function coverage, zero uncovered lines in the LCOV export, the documented ≥99% region threshold)
- [ ] `scripts/dylint.sh`, `scripts/portable-check.sh`, `scripts/complexity.sh` (CI runs it; `check.sh` does not, and a new relation module plausibly moves the ratchet)
- [ ] `scripts/rules-check.sh` over the edited docs
- [ ] `grep -rn '"\.giwri"\|"\.git"' crates/*/src` outside `grammar/` and test regions → nothing (the rule enforces it; this is the executor's own check that the rule's exclusion list is not wider than intended)
- [ ] `cargo clean` in the worktree after the gate

## Non-goals

Restated from the header so they are not lost when the header is skimmed: no change to what any Capture produces; no schema row; no `ReservedPaths`; no reporting; no `WholeRoot`. If any phase-1 test can only be made green by changing a captured tree or a refusal, that is a finding against this slice's premise, to be raised, not absorbed.

## Review history

Cut from the parent plan on 2026-09-17 following round 6 of its review (`agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths-review-round-6.md`), which recommended the split and named this slice as the behaviour-preserving first cut. No round of its own yet.
