# Plan: Capture as an explicit allowlist, with unmapped-path reporting

**Date:** 2026-09-05 (revised the same day after review; revised 2026-09-06 after second review)
**Status:** Not Started
**Scope:** Invert the project Capture default from preservation-first ("omit `[capture]`, admit the whole root") to an explicit allowlist ("`include` is the grant; omission is a validation error"), and pair it with a three-state classification of every node under the project root — *included*, *excluded*, *unmapped* — so that a path with no stated disposition is reported at admission and by a status command. Unmapped nodes warn by default; a project (`giwri.toml`) or a machine/user (local engine configuration) may independently escalate that to a refusal, and the two scopes combine by OR. This is a breaking `giwri.toml`-domain surface change (`giwri_schema = "0.4.0"`) carrying a second, explicit break — an explicit Capture Summon selection that names a grant-excluded path is refused rather than silently pruned —, a doc reconciliation of the preservation-first Capture default, a new machine-local configuration surface that must never influence captured identity or enter recorded history, and the settlement of the deferred layering question: the Capture boundary relation is stated once, in the definition layer, and the executor composes and traverses it.
**Consumes:** the `0.3.x` `[capture]` path-scope algebra (`crates/giwri-definition/src/scope.rs`, `path_overlap.rs`, `capture_refinement.rs`), the admission Capture walk (`crates/giwri-exec/src/capture_walk.rs` — its `Participation`/`Boundary`/`CaptureBoundary`/`RefinedBoundary` algebra is what the classification replaces and composes — and `capture.rs`, whose `SourceRootEvidence` records the grant), the `DEFERRED.md` entry "One shared relation for the capture boundary algebra (2026-09-04)", the existing Capture warning surface (`Capture::useless_narrowing`, `crates/giwri-cli/src/capture_warning_report.rs`), `giwri init` scaffolding.
**Unblocks:** one shared decision surface for the Capture boundary, closing the 2026-09-04 deferred item; bounded storage growth under long-lived immutable history; a credible answer to accidental credential admission; a `giwri status` surface for host-vs-grant drift.
**Does not implement:** versioned parsers for older `giwri_schema` rows, glob patterns, `.gitignore` consultation at admission, size-based admission budgets, retroactive Cremation of already-admitted junk, any change to Publish or to the preservation-first *Publish* law in `boundary-summon-semantics.md`.

## Decision record

Ratified by the owner on 2026-09-05 in conversation:

1. **The default flips.** Omitting `[capture]`, or declaring it without `include`, is no longer "capture everything"; it is a located validation error that names the fix. An explicit `include = []` remains an intentionally empty Capture. The rationale is the asymmetry of failure modes under immutable content-addressed storage: an allowlist that is too narrow fails *loudly* on the first run at zero durable cost, while a default that admits everything succeeds *silently* and its cost — churning build outputs that defeat CAS dedup, and credentials that become durable history — is cumulative and invisible until it is not. `docs/authored-surface-schema.md` §"`giwri.toml`" currently settles this the other way and must be reconciled, not contradicted.
2. **Every node gets a disposition.** A node under the project root is *included* (some `include` contains it and no narrower `exclude` does), *excluded* (some `exclude` contains it, or it is engine-reserved), or *unmapped* (neither). Directories that merely *contain* an include are traversal — today's `Participation::Traverse` — not unmapped. Unmapped reporting names the **shallowest** unmapped node and does not descend: `target/` is one line, never forty thousand.
   Two names are settled by the engine rather than by the author:
   - **Engine-reserved, never captured:** `.giwri/` and `.git/` (`ENGINE_RESERVED_CAPTURE_SEGMENTS`), as today — excluded, never reported unmapped, never authorable.
   - **Project-reserved, always captured:** `giwri.toml` itself and every tracked Ritual document named by a `[rituals.*].path` entry. They are the project's own authored surface; a Capture that omits them cannot be re-read against the grant that produced it. They are captured regardless of `include`, never reported unmapped, and not excludable: an `exclude` that covers one is a `useless_narrowing`-style warning (`exclude_covers_reserved`), not an error and not honoured. `giwri init` writes an `include` that agrees with this by construction (it does not need to name them).
   A grant entry that matches **nothing on the host** — a typo'd `include`, or an `exclude` whose directory has since gone — is neither an error nor a refusal at any scope: it is reported as a warning at admission (`capture_pattern_unmatched`) and by `giwri status`, because a `refuse` policy is about the host having paths the author has not spoken for, not about the author speaking for paths the host lacks. Under the allowlist this case is materially more likely (the typo'd include silently captures nothing while its real sibling reports as unmapped), which is exactly why the two reports sit side by side.
3. **Unmapped is a warning by default, a refusal by opt-in.** The key is `unmapped = "warn" | "refuse"`. It exists at two scopes:
   - **project scope**, `[capture] unmapped` in the tracked `giwri.toml` — "this project requires a complete mapping";
   - **machine/user scope**, in a new local engine configuration file — "all local execution on this machine requires it".
   The effective policy is the **OR**: refuse if either scope says refuse. Omitted at both scopes means `warn`.
4. **Local policy never enters history.** The machine/user scope changes whether admission *proceeds*, never what is *captured*; a refusal happens before any record is written and is a CLI outcome, not a recorded fact. Unmapped paths themselves are never part of a `CaptureRecord`: the unmapped set is a function of `(grant, host listing at time T)`, and the host listing is not preserved, so recording it would create a fact no replica can verify and no later reader can reconstruct. The grant *is* already evidence (`SourceRootEvidence`), which is exactly why unmapped-ness can be re-derived live against any later listing — `giwri status` is a query, not a record. Unmapped nodes are reported as `MachineWarning`s alongside the existing Capture warnings, but from a `giwri-exec` type, not from the authored-surface `CaptureWarning` family (see Reporting). (Per `docs/decentralized-project-state.md` §"Retention claims converge; residency does not need to": a local preference converges nowhere and is not an authoritative fact. Per `docs/boundary-summon-semantics.md` §0: `giwri.toml` is the single authority for the project Capture boundary, so a local file may gate whether an operation *runs* and may never influence *what is captured*. `docs/operation-message-semantics.md` is not the governing law here — it concerns authored text carried on a record, and this policy is deliberately not carried at all.)
   The refusal lives at **GraphInstance admission and at `giwri status`**, both of which fail before any record exists. It deliberately does not reach an explicit Capture Summon: a `CaptureFailure` from `capture_within*` becomes a durable, portable `BoundaryFailure.refusal` that every replica reads, and a resumed instance must not reach different terminal dispositions on two machines because of one operator's config file. An explicit Capture Summon also classifies nothing as unmapped — a selection narrower than the grant is a refinement, not an absent disposition; unmapped is a fact about the *grant versus the host*, never about a selection versus the grant. Admission refusing on machine A while machine B admits records nothing on A: absence, not conflicting facts, so histories still join. This is enforced by **type**, not by convention: `capture`/`capture_at` return a distinct admission-path failure type that wraps `CaptureFailure` and adds the policy refusal, while `capture_within*` keep returning `CaptureFailure`, so the explicit-Summon path's catch-all `Err(failure) => failed(self, …)` in `awaken_command.rs` cannot be handed a refusal to record.
5. **Silence is an explicit disposition.** The only way to quiet an unmapped warning is to add the node to `include` or `exclude`. The `[capture]` block thereby becomes a complete, reviewable statement about the project root. Consequently an `exclude` that refines no `include` is no longer inert: under the allowlist it is the disposition statement, and the `exclude_refines_no_include` and `exclude_refines_empty_capture` warnings that exist to flag it under the whole-root default are retired with that default. `include_entirely_excluded` survives — an include swallowed whole by an exclude still captures nothing and is still a mistake. An explicit `include = []` is the complete statement "capture nothing": the relation answers `Excluded` for every node, so it reports no unmapped nodes and admits under `refuse`, rather than requiring every top-level entry to be enumerated in `exclude`. No consumer carries a special case for it.
6. **`.gitignore` is imported, never consulted.** Admission must not read a file whose algebra differs (globs) and whose content is unversioned by GIWRI. A one-shot seed at `giwri init` is permitted as a *later* item (see non-goals); it is not in this plan.
7. **The boundary relation is stated once, in the definition layer.** Ratified 2026-09-05, settling `DEFERRED.md` "One shared relation for the capture boundary algebra (2026-09-04)" by its first option. `CaptureBoundary::participation` in `capture_walk.rs` is already a pure function of `(&Capture, &CapturePattern)` over `capture_containment` — no filesystem anywhere in it — and `Traverse` is a fact about the authored relation (the node is a proper ancestor of an include), not about a directory. `giwri.toml` is the single Capture authority (`docs/boundary-summon-semantics.md` §0) and is a definition-layer artifact, so the definition crate states what its own table means. This slice redefines the relation anyway (the default flips, `Skip` splits, two narrowing warnings retire), and a third consumer arrives with `giwri status`; redefining it in place and lifting it later would be doing the work twice. The executor keeps what only a walk owns: boundary composition (`RefinedBoundary`, `conjoin`), descent, link handling, sorted listing, and pruning.
8. **A selection that names a grant-excluded path is refused, not pruned.** Ratified 2026-09-06. Today `grant_reaches` and `grant_authorizes` in `capture_refinement.rs` consult only `grant.include` — `grant.exclude` is never read — while `CaptureBoundary::participation` consults excludes first. So an explicit Capture Summon whose selection names a path the grant excludes is today *accepted by validation and pruned by the walk*. Expressing both over one relation cannot preserve that: the relation says `Excluded`, and authorization over it says "not authorized". The plan takes the refusal deliberately rather than carving an include-only half out of the relation. It is the same kind of failure the path already produces — a `RefinementError` → `CaptureFailure::Refinement` → durable `BoundaryFailure` — for a Summon that widens past the grant; a Summon that reaches into what the grant excludes is the same category of authoring error and is now caught at validation with a located message, instead of silently observing nothing. This is a **second breaking change** of this plan, listed under Surface changes with its own tests: the old accept-and-prune expectation is retired, the new refusal is pinned.

## Surface changes

### `giwri.toml` (`giwri_schema = "0.4.0"`, moves only the `giwri.toml` domain)

```toml
giwri_schema = "0.4.0"

[capture]
include = ["src/", "Cargo.toml", "Cargo.lock"]   # required for a non-empty Capture
exclude = ["src/generated/"]                       # narrower excludes refine includes, as today
unmapped = "warn"                                  # optional; "warn" (default) | "refuse"
```

- `include` absent → `DefinitionErrorKind::CaptureIncludeRequired` (new), located at `[capture]` (or at the document root when the table is absent), with a message that states what to write and that `include = []` is the spelling for "capture nothing".
- `unmapped` absent → `warn`. Any value outside the closed pair is a located error.
- This is a **breaking** row: an omitted table changes meaning. The append-only mapping table in `docs/authored-surface-schema.md` §"Schema versions" gains the row `| 0.4.0 | 0.3.1 | 0.0.1 | 0.2.0 |` — the project domain moves `0.1.0 → 0.2.0` (minor, because an omitted table changes meaning and the table gains a key), and `DomainSchemas.project` moves off the `0.1.0` it has held in every row so far; `[ritual]` (`0.3.1`) and `[fault_overlay]` (`0.0.1`) stay where they are and every normalized Ritual and fault-overlay record is byte-identical across the row. One shared `SCHEMA_VERSION` is required by every authored file, Ritual documents included, so the bump re-spells every `giwri_schema = ` string in the workspace (hundreds of fixtures plus the four examples), not just the `giwri.toml` ones.
- This build accepts exactly `0.4.0`. A `0.3.1` `giwri.toml` is the ordinary `unsupported_schema_version` located error at the key, not parsed under the old default: the mapping table is history, not parser dispatch (`docs/authored-surface-schema.md` §"Schema versions"; `document.rs::read_schema_version`). Reconstructing a `0.3.1` project means running the `0.3.1` binary, which is the stated pre-1.0 practice.
- `Capture::include` becomes `Vec<CapturePattern>` (no `Option`); `uses_default_whole_root` is removed. `SourceRootEvidence::include` (`crates/giwri-exec/src/capture.rs`) keeps its `Option<Vec<String>>`: `None` is the recorded whole-root default of established `0.3.x` observations and must keep decoding to exactly those bytes, while every record written from `0.4.0` onward always carries an `include` array. `CaptureRecord::selection` is unrelated to this change — it is absent for any Capture with no explicit boundary-Summon selection, before and after the flip.
- `unmapped` is a policy key, not a boundary key: it never reaches `SourceRootEvidence`, so two projects differing only in their declared policy produce identical Capture evidence for identical content, and no existing record family is re-encoded. This matches the freeze law the boundary-execution slice worked under.
- Project-reserved paths (`giwri.toml`, every `[rituals.*].path`) are always captured and never need to appear in `include`; an `exclude` covering one warns (`exclude_covers_reserved`) and is not honoured.

### Explicit Capture Summon selections (second breaking change, decision 8)

- A selection `include` entry that the project grant *excludes* (some grant `exclude` equals or contains it) is now a `RefinementError` at validation — located at the selection entry, message naming the covering grant exclude — where today it validates and the walk prunes it. Selections that only narrow within the grant's included set behave as before.
- Nothing recorded changes shape: the refusal is the existing `CaptureFailure::Refinement` → `BoundaryFailure.refusal` path, one more reason to take it. The retired behaviour (accept, then observe nothing) is pinned as *retired* by a test, so the change is visible in the suite rather than incidental.

### Machine/user configuration (new, local, unversioned by `giwri_schema`)

- Location: `$XDG_CONFIG_HOME/giwri/config.toml` (default `~/.config/giwri/config.toml`), overridable by `GIWRI_CONFIG` for tests and unusual hosts. Absent file → all defaults.
- Contents in this plan: exactly one key.

  ```toml
  [capture]
  unmapped = "refuse"
  ```

- Its own required `giwri_local_schema = "0.1.0"` key so that a future change to this file is versioned without touching the authored-surface table; the file is not an authored surface and never contributes to any identity.
- Read once per CLI invocation, by the CLI layer only. `giwri-exec` receives an already-resolved `UnmappedPolicy` value; nothing below the CLI knows a config file exists.
- This is the repository's **first** machine-local configuration file. Nothing needs adding for it to stay out of payloads: `crates/giwri-exec/src/hermetic_store_tooling.rs` passes exactly `PASSED_VARIABLES = ["HOME", "NIX_SSL_CERT_FILE"]` and scrubs everything else by absence (`XDG_CONFIG_HOME` is already scrubbed that way, per its module prose), and a Waking's environment is built from scratch (`process_environment.rs`, `env_clear` before launch). What this plan adds is a **regression guard**, not a scrub entry: a test asserting `GIWRI_CONFIG` is absent from a hermetic child and from a Waking environment, so a future widening of the allowlist cannot leak it silently.

### `crates/giwri-definition/src/capture_disposition.rs` (new)

One relation, one module, beside `capture_refinement.rs`:

```rust
pub enum Disposition {
    Included,
    Traverse,
    /// Which authored exclude settled it — carried so `include_entirely_excluded`
    /// can name the swallowing entry without a second containment scan.
    Excluded { by: ExcludeIndex },
    Unmapped,
}
pub fn disposition(capture: &Capture, node: &CapturePattern) -> Disposition;
```

- Excludes are consulted first and win outright, and the winning exclude's index is carried in the answer; then an include equal to or containing the node → `Included`; then the node a proper ancestor of an include → `Traverse`; otherwise `Unmapped`. `include = []` → `Excluded` for every node (decision 5; `by` is a sentinel for "the empty grant", displayed as `include = []`). Engine-reserved names are the walk's concern (they are not patterns) and stay `Excluded` by the walk before the relation is asked; project-reserved paths (decision 2) are answered `Included` by the relation itself, since `giwri.toml` and the `[rituals.*].path` set are definition-layer facts.
- Three consumers, no second statement. `capture_walk.rs`'s `CaptureBoundary::participation` becomes a call into it. In `capture_refinement.rs`, exactly the two grant-taking predicates are re-expressed over it — `grant_reaches(grant, source)` ≡ `disposition ∈ {Included, Traverse}` and `grant_authorizes(grant, pattern)` ≡ `disposition == Included` — which is what makes decision 8 fall out; `covers` and `reachable_from` are pattern-vs-pattern helpers over `capture_containment` with no `Capture` argument, so they stay as they are and the relation itself uses them. `Capture::useless_narrowing` in `project.rs` asks the relation for each include's disposition and reads `Excluded { by }` as `include_entirely_excluded { include, exclude: by }`, retiring `swallowing_exclude`. `giwri status` reaches the relation through the walk.
- `capture_walk.rs` keeps `Boundary`, `RefinedBoundary`, and `conjoin` — composing grant × selection is a walk concern — and `Participation` is retired in favour of `Disposition`. `conjoin` **collapses `Unmapped` to `Excluded`** on either side, so a `RefinedBoundary` can never answer `Unmapped`; that "unmapped is a fact about the grant versus the host, never about a selection" (decision 4) is thereby a property of the type, not a rule the walk has to remember, and it gets its own test.
- The deferred entry's prerequisite is met inside this plan: the decision is recorded in `docs/boundary-summon-semantics.md` (phase 0) before either implementation moves.

### Reporting

- **At admission Capture:** after the walk, each shallowest unmapped node becomes a `MachineWarning` with the stable code `capture_unmapped` (dotless snake_case like every other code in `crates/giwri-cli/src/error_code.rs`), located at the project-relative path. It is **not** a `CaptureWarningKind`: that family's contract is an authored key path that has no effect (`CaptureWarning::location` — "such as `capture.exclude[1]`"), and an unmapped node is a host-listing observation with no authored location, host-derived data that does not belong in the authored-surface crate. Instead the walk yields a `giwri-exec` type (`UnmappedRoot { path }` on `CaptureOutcome`), and `error_code.rs` maps it to a `MachineWarning` with a `CAPTURE_UNMAPPED_CODE` constant beside `SANDBOX_HELPER_SHADOWED_CODE` — the existing precedent for a coded warning outside `warning_code`'s exhaustive match. The same shape carries `capture_pattern_unmatched` (decision 2) as a second `giwri-exec` warning. `capture_warning_report` stays a pure function of `ProjectConfig`; the exec warnings arrive from `CaptureOutcome::warnings()` and are merged into the same `MachineWarning` vector at its three call sites (`execute`, `capture_command`, `awaken_command`). Under `refuse`, the invocation exits with a new stable machine error code (`capture_unmapped_refused`) *before* the admission Capture is recorded; the message lists the unmapped roots and names both scopes' settings so the operator can see which one demanded it.
- **`giwri status`:** new bare top-level command summarizing a variety of project status items, of which Capture classification is the first section: it classifies the project root against the tracked grant without executing anything and prints included / excluded / unmapped roots, grant entries that match nothing on the host (decision 2), and the effective `unmapped` policy with where each scope's value came from. Project-reserved paths are listed under included, marked as reserved. Later sections (frontier, pending Interment, and so on) are out of this plan's scope but the command is named and shaped for them. It is distinct from the existing `giwri ritual status` (`RitualCommand::Status`), which answers a Ritual-history question; the two coexist deliberately, the bare form being the operator's one-stop summary. Read-only; touches no store — confirmed through `project_resolution::resolve_project`, since the engine substrate is otherwise created lazily on first `awaken`/`capture`. Exit status under `refuse` with unmapped nodes is non-zero, so the command doubles as a pre-flight check.
- **Shallowest-node reporting and nested excludes.** Included and unmapped roots follow the shallowest-node rule. An excluded node nested inside an included one (`include = ["src/"]`, `exclude = ["src/generated/"]`) is reported *under* its include, indented, so the excluded class is complete without pretending to be shallowest.

## Classification algorithm

Given the include set `I` and exclude set `E` (path scopes, already validated for the existing containment algebra), walk the project root:

- engine-reserved names (`.giwri`, `.git`) → *excluded*, do not descend;
- project-reserved paths (`giwri.toml`, each `[rituals.*].path`) → *included*, before any `e ∈ E` is consulted;
- `I = []` → every remaining node *excluded*, do not descend (the relation answers this; the walk has no special case);
- a node some `e ∈ E` contains → *excluded*, do not descend;
- a node some `i ∈ I` contains → *included*, capture beneath it as today (narrower excludes still apply inside);
- a directory that contains some `i ∈ I` (is a proper ancestor of an include) → traversal, descend, no disposition of its own;
- anything else → *unmapped*, report, do not descend.

The walk visits only included subtrees plus the ancestor chain of each include plus one level of unmapped siblings along that chain, so its cost is bounded by the grant, not by the size of the junk. Determinism is the walk's existing property: names are sorted bytewise before anything is opened (`capture_walk.rs` module doc). The classification never touches file contents.

This is today's three-state `Participation::{Take, Traverse, Skip}` with `Skip` split in two — `Excluded` (some `e ∈ E`) and `Unmapped` (nothing said) — lifted into `capture_disposition::disposition`. The classification is computed against the project grant only, and `conjoin` collapses `Unmapped` to `Excluded`, so a `RefinedBoundary` structurally cannot report the unselected grant as unmapped for a narrowing Summon.

Edge cases with a stated answer:

- **Symlinks.** The walk reads links and never follows them, so an unmapped symlink at the root is one warning with no descent; the report names the link, and the shallowest-node rule cannot know its target's size. That is correct by construction and gets one test.
- **Nested project roots.** A subdirectory containing its own `giwri.toml` has no special rule: it is one unmapped node until the outer project states a disposition for it. Under `refuse` that forces an explicit statement, which is the point.
- **Case-insensitive or normalizing filesystems.** Containment compares authored bytes. An `exclude = ["target/"]` against a directory listed as `Target` is unmapped on such a host and excluded on Linux, so a `refuse` may not reproduce across hosts. Today the whole-root default hides this. The plan accepts it, documents it beside the existing portability caveats, and pins it with a unit test over the pure relation in `giwri-definition` (bytes `target/` vs `Target/` are disjoint, so `Target` is `Unmapped`). It is not a `scripts/portable-check.sh` matter: that script is a `cargo check --target aarch64-apple-darwin` cross-compile gate for `giwri-sandbox` and runs no tests.
- **Both included and excluded.** Exclude wins outright, as `CaptureBoundary::participation` already decides — except for project-reserved paths, where the exclude is warned about and not honoured.
- **A grant entry matching nothing on the host.** Warning (`capture_pattern_unmatched`) and a `giwri status` line; never a refusal (decision 2).
- **Project-reserved paths.** Always included, never unmapped, not excludable (decision 2). A tracked Ritual document whose `[rituals.*].path` points at a file the host lacks is the unmatched-entry case above, reported once.

## Non-goals

- Glob or regex patterns. The path-scope algebra is unchanged.
- Reading `.gitignore` at admission (rejected above). Seeding `exclude` from `.gitignore`'s literal directory entries at `giwri init` is a candidate follow-up and gets a `DEFERRED.md` entry, not implementation here.
- Size- or count-based admission budgets.
- Any change to Publish or to the preservation-first *Publish* law. Explicit Capture Summons may still only narrow the grant; the one change to them is decision 8 (a selection naming a grant-excluded path is refused), and nothing else about refinement moves.
- Retroactive reclamation of content admitted under the old default (Cremation/payload release already exist; this plan does not schedule them).
- Any per-replica or recorded form of the `unmapped` policy.
- Moving *authorization* out of the definition layer (DEFERRED's second option) or keeping two statements pinned by an agreement suite (its third). The first option is taken; the other two are rejected with the decision.

## Why an authored-surface break rather than reclamation

Checked against `FUTURE_SCALING_CONCERNS.md`: no entry covers Capture-boundary growth and no trigger condition applies, so this is not a scale-triggered redesign and the file's deliberate present-scale choices are untouched. The storage half of the argument is a *dedup-inversion* correctness claim — churning junk defeats CAS sharing and costs on every admission — and the decisive half is safety: an accidentally admitted credential is durable history, which `docs/payload-release-and-cremation-semantics.md` can only reclaim after the fact. Reclamation remains the answer for content already admitted; this plan changes only what is admitted next. Safety is not trigger-gated.

"Preservation-first" is a homonym here. Applied to *Capture* it appears exactly once in `docs/` — `docs/authored-surface-schema.md`'s `[capture]` paragraph, the sentence this plan reverses — and in five module comments that restate it: `crates/giwri-definition/src/project.rs` (module doc, `uses_default_whole_root`, `useless_narrowing`), `capture_refinement.rs` (`grant_reaches`, and the whole-root test prose), and `crates/giwri-exec/src/capture_walk.rs` (`CaptureBoundary::participation`). All six are rewritten in phases 2–3. Every other occurrence in the corpus is the Publish/Embalm data-loss law, which is untouched.

## Implementation checklist

### 0. Record the layering decision

- [ ] `docs/boundary-summon-semantics.md`: a short section stating that the Capture boundary relation is authoritative in the definition layer (`capture_disposition`), that the executor composes and traverses it and states no algebra of its own, and why (pure relation; `giwri.toml` is the authority; one statement for validation, traversal, and status). This satisfies the deferred entry's prerequisite before any implementation moves.
- [ ] `DEFERRED.md`: flip "One shared relation for the capture boundary algebra (2026-09-04)" to In Progress, naming this plan and quoting the prerequisite it discharges ("recorded in `docs/boundary-summon-semantics.md` before either implementation moves"); strike the **Until then** clause "the refinement validator names the walk predicate as canonical in its own prose", which phase 2a makes false

### 1. Tests first (red)

`giwri-definition` (`capture_disposition.rs`, new):
- [ ] table-driven relation tests over one shared case list: exclude precedence, with `Excluded { by }` naming the winning exclude's index; include equal / contains → `Included`; proper ancestor of an include → `Traverse`; nothing said → `Unmapped`; `include = []` → every node `Excluded` by the relation itself; a narrower exclude inside an include → `Excluded`; project-reserved paths (`giwri.toml`, each `[rituals.*].path`) → `Included` regardless of `include` and regardless of a covering exclude; case-folding specimen (`exclude = ["target/"]`, node `Target` → `Unmapped`)
- [ ] the ancestor-widening and sibling-widening regression specimens the deferred entry names both hold when `capture_refinement.rs` is expressed over the relation
- [ ] agreement test: for every case in the shared list, `grant_reaches` ≡ `disposition ∈ {Included, Traverse}` and `grant_authorizes` ≡ `disposition == Included`
- [ ] decision 8: a selection naming a grant-excluded path is a `RefinementError` located at the selection entry and naming the covering exclude; the retired accept-and-prune expectation is pinned as retired (the old fixture now asserts the error); a selection narrowing within the included set still validates

`giwri-definition` (`project.rs`, `capture_refinement.rs`):
- [ ] omitting `[capture]` under `0.4.0` is `CaptureIncludeRequired`, located at the document root, message names `include` and the `include = []` spelling
- [ ] `[capture]` without `include` under `0.4.0` is `CaptureIncludeRequired` located at `[capture]`
- [ ] `include = []` still parses as an intentionally empty Capture
- [ ] `unmapped` absent → `Warn`; `"warn"` / `"refuse"` parse; any other string is a located error naming the closed pair
- [ ] the `0.4.0` row is appended, moves only the `giwri.toml` domain, and leaves every prior row's domain versions byte-identical; `CURRENT_SCHEMAS` is the new row
- [ ] a document declaring `giwri_schema = "0.3.1"` under this build is the ordinary `unsupported_schema_version` located error at the key
- [ ] `exclude_refines_no_include` and `exclude_refines_empty_capture` are retired: `include = ["src/"]` + `exclude = ["target/"]` warns about nothing; `include_entirely_excluded` still fires
- [ ] `include = []` with any exclude parses cleanly and classifies no node as unmapped
- [ ] `include_entirely_excluded` still fires and names the swallowing exclude via `Excluded { by }`, byte-identical message to today's; `swallowing_exclude` is gone
- [ ] an `exclude` covering `giwri.toml` or a `[rituals.*].path` yields the `exclude_covers_reserved` warning at `capture.exclude[i]` and is not honoured
- [ ] classification unit tests over a synthetic listing: included / excluded / unmapped / traversal-ancestor cases; shallowest-node rule; nested-exclude reporting under an include; engine-reserved names excluded; an unmapped symlink is one leaf warning; a nested `giwri.toml` directory is one unmapped node; determinism across listing order

`giwri-exec` (`capture_walk.rs`, `capture.rs`):
- [ ] admission Capture over a root with an unmapped sibling captures only the grant and yields one `capture_unmapped` warning at the shallowest node
- [ ] an explicit Capture Summon narrowing the grant (`capture_within*` under `RefinedBoundary`) yields **no** unmapped warnings and cannot be refused by any `UnmappedPolicy`; under `Refuse` it resolves normally and writes **no** `BoundaryFailure`
- [ ] nested junk under an unmapped directory yields exactly one warning and is never opened
- [ ] a directory that is only an ancestor of an include yields no warning
- [ ] `conjoin` collapses `Unmapped` on either side to `Excluded`: a `RefinedBoundary` over any grant × selection pair from the shared case list never answers `Unmapped` (exhaustive over the four × four table)
- [ ] a grant `include` or `exclude` entry matching nothing on the host yields one `capture_pattern_unmatched` warning and never a refusal under either policy
- [ ] `giwri.toml` and each `[rituals.*].path` are captured under `include = ["src/"]` and are never reported unmapped
- [ ] `UnmappedPolicy::Refuse` with any unmapped node → `AdmissionCaptureFailure::UnmappedRefused` (the admission-path type wrapping `CaptureFailure`) listing the roots, and **no** `CaptureRecord` is written (assert the store is untouched); a type-level pin that `capture_within*`'s error type is `CaptureFailure`, which has no such variant
- [ ] `UnmappedPolicy::Refuse` with a complete mapping → ordinary success
- [ ] established `0.3.x` `CaptureRecord`s whose `SourceRootEvidence::include` is absent decode byte-for-byte as before (fixture); a record written under `0.4.0` always carries `include`
- [ ] adding or changing `[capture] unmapped` changes no `CaptureRecord` byte and no `ContentDigest`

`giwri-cli`:
- [ ] local config: absent file → defaults; `unmapped = "refuse"` read; bad value / missing `giwri_local_schema` → located error naming the file; `GIWRI_CONFIG` override honoured
- [ ] regression guard on the hermetic allowlist: with `GIWRI_CONFIG` set in the parent, it is absent from a hermetic store-tooling child and from a Waking environment (`PASSED_VARIABLES` unchanged)
- [ ] OR semantics: (project warn, local warn) → warn; (refuse, warn) → refuse; (warn, refuse) → refuse; (refuse, refuse) → refuse; the refusal message names which scope(s) demanded it
- [ ] `giwri status` prints the three classes and the effective policy with provenance; exits 0 with unmapped nodes under `warn`, non-zero under `refuse`; writes nothing to the store
- [ ] `giwri init` writes an **uncommented**, valid `[capture]` block that is a **complete mapping of the root at init time**: `include` names the existing non-hidden top-level entries that are not well-known build or dependency directories, and `exclude` names everything else it enumerated — the hidden entries other than `.giwri`/`.git` (`.gitignore`, `.github`, `.cargo`, `.env`, …) and the well-known build directories (`target`, `node_modules`, `dist`, `build`, `.venv`, `__pycache__`; one `const INIT_EXCLUDED_BUILD_DIRS` in `init_command.rs`). An empty directory gets `include = []`. `giwri.toml` is not named (project-reserved). A comment on `unmapped` follows. Assert: `giwri status` immediately after `init` reports zero unmapped and zero unmatched; an entry created afterwards is reported unmapped. The existing `init_command.rs` tests asserting `include.is_none()` and asserting the commented block uncomments cleanly invert accordingly
- [ ] the four `examples/*/giwri.toml` validate under `0.4.0` — `hermetic-hello`, `least-authority`, and `secret-delivery` gain explicit `[capture]` blocks
- [ ] machine error code `capture_unmapped_refused` is stable and enumerated with the others
- [ ] `awaken` under `refuse` with unmapped nodes exits with that code before any Activation becomes eligible

### 2. Definition surface

- [ ] add the `0.4.0` row to `DomainSchemas` (project domain bump only) and the append-only mapping table in `docs/authored-surface-schema.md`
- [ ] `Capture::include: Vec<CapturePattern>`; remove `uses_default_whole_root`; add `unmapped: UnmappedPolicy`
- [ ] `CaptureIncludeRequired` error kind, message, and machine code
- [ ] bump the authored constant to `0.4.0` in every example and fixture string across the workspace (one `SCHEMA_VERSION` governs every authored file)
- [ ] retire the `ExcludeRefinesEmptyCapture` and `ExcludeRefinesNoInclude` variants of `CaptureWarningKind` and shrink `error_code::warning_code`'s match; add the `ExcludeCoversReserved` variant (authored-location warning, so it does belong in this family). No `Unmapped` variant here — unmapped is a `giwri-exec` warning (Reporting)
- [ ] rewrite the six preservation-first Capture statements (`project.rs` ×3, `capture_refinement.rs` ×2, `capture_walk.rs` ×1) to the allowlist law
- [ ] update every caller of the removed `Option`

### 2a. One relation

- [ ] add `capture_disposition.rs` with `Disposition` (carrying `Excluded { by }`), `disposition`, the `include = []` → `Excluded` rule, and the project-reserved rule, documented as the single statement of the boundary relation
- [ ] re-express `capture_refinement.rs`'s `grant_reaches` and `grant_authorizes` over it (`covers` / `reachable_from` stay as `capture_containment` helpers the relation itself uses); its module prose stops naming the walk predicate as canonical and names the relation instead; the decision-8 refusal falls out and its located message is written here
- [ ] `Capture::useless_narrowing` reads each include's disposition and maps `Excluded { by }` to `include_entirely_excluded`; `swallowing_exclude` is removed; `exclude_covers_reserved` is emitted from the same pass

### 3. Classification and walk

- [ ] `capture_walk.rs`: retire `Participation`; `CaptureBoundary::participation` returns `Disposition` by calling `capture_disposition::disposition` and states no algebra of its own; `conjoin` is re-derived over the four states with `Unmapped` collapsed to `Excluded` on either side (either side `Excluded`/`Unmapped` → `Excluded`; both `Included` → `Included`; otherwise `Traverse`), so `RefinedBoundary` never yields `Unmapped`; every `== Participation::Skip` site is revisited. `giwri status` consumes the walk, so all three consumers read one relation
- [ ] extend the walk to emit unmapped roots (`UnmappedRoot`) and unmatched grant entries (`UnmatchedPattern`) on `CaptureOutcome` without descending; thread `UnmappedPolicy` into `capture`/`capture_at` **only**
- [ ] `capture_within*` takes no policy, keeps `CaptureFailure` as its error type, and classifies nothing as unmapped
- [ ] new `AdmissionCaptureFailure { Capture(CaptureFailure), UnmappedRefused { roots } }` returned by `capture`/`capture_at`; it reaches `project_resolution::capture_failure` → CLI error, and the type split — not a convention — is what keeps it out of `awaken_command.rs`'s explicit-Summon catch-all and out of `BoundaryFailure`
- [ ] `SourceRootEvidence::include` stays `Option` for decoding; the encoder always emits it for new records

### 4. CLI

- [ ] local configuration reader (`crates/giwri-cli/src/local_config.rs`): XDG resolution, `GIWRI_CONFIG`, `giwri_local_schema`, single `[capture] unmapped` key
- [ ] resolve the effective policy (OR) in one place; pass the value into `giwri-exec`
- [ ] `CAPTURE_UNMAPPED_CODE` and `CAPTURE_PATTERN_UNMATCHED_CODE` in `error_code.rs` beside `SANDBOX_HELPER_SHADOWED_CODE`; the exec warnings from `CaptureOutcome::warnings()` are mapped there and merged into the `MachineWarning` vector at the three `capture_warnings` call sites; `capture_warning_report` itself stays a pure function of `ProjectConfig`
- [ ] the `GIWRI_CONFIG` hermetic regression guard from phase 1 passes without any change to `PASSED_VARIABLES` (if it does not, that is a finding about the allowlist, not a reason to add a denylist)
- [ ] `capture_unmapped_refused` error code and message naming the demanding scope(s)
- [ ] `giwri status` command (bare, top-level; Capture classification section)
- [ ] `giwri init` scaffolding change: complete-mapping `include`/`exclude`, `INIT_EXCLUDED_BUILD_DIRS`, project-reserved paths omitted

### 5. Documentation

- [ ] `docs/authored-surface-schema.md`: rewrite the `[capture]` paragraphs (allowlist, `include` required, project-reserved paths, `unmapped`, classification, shallowest-node rule, unmatched-entry warning), rewrite the narrowing-warning sentence alongside the preservation-first one, add the `| 0.4.0 | 0.3.1 | 0.0.1 | 0.2.0 |` row and its prose, update the worked example and the "Explicitly rejected" list (glob patterns, admission-time `.gitignore`, versioned parsers). Note: `crates/giwri-definition/src/worked_example.rs` `include_str!`s this document, so its worked example and the code fixture move together
- [ ] `docs/boundary-summon-semantics.md`: admission Capture section — the grant is the explicit include set; project-reserved paths are always captured; Summons still only narrow, and a selection naming a grant-excluded path is now refused at validation (decision 8); state that unmapped reporting and the refusal are pre-record and unrecorded; cross-reference the phase-0 layering section
- [ ] new section in `docs/retention-residency-and-archive-semantics.md` stating the dedup-inversion rationale (stable junk costs once, churning junk costs every admission) and pointing at reclamation for already-admitted content
- [ ] `docs/developer-tooling.md` / CLI docs: `giwri status`, the local config file, `GIWRI_CONFIG`
- [ ] `docs/decentralized-project-state.md`: one paragraph that machine-local policy is never recorded or merged
- [ ] `docs/roadmap.md`: place this slice (it is a V1 authored-surface break and should land before the schema freeze in `docs/persistence-schema-freeze-requirements.md`)
- [x] `DEFERRED.md`: entry for `.gitignore` seeding at `giwri init` (added 2026-09-05 alongside this plan)
- [ ] `DEFERRED.md`: entry for size-based admission budgets (rejected for now, with the reason); flip "One shared relation for the capture boundary algebra" to Completed, naming `capture_disposition.rs`

### 6. Validation

- [ ] `scripts/check.sh` (rules, alias, duplication ratchet, fmt, pedantic clippy `-D warnings`, workspace tests, coverage gate: 100% function coverage, zero uncovered lines in the LCOV export, the documented ≥99% region threshold)
- [ ] `scripts/dylint.sh`, `scripts/portable-check.sh`, `scripts/complexity.sh` (CI runs it; `check.sh` does not, and a new relation module plus a new top-level command plausibly moves the ratchet); `cargo deny` if the local-config reader adds a dependency
- [ ] every new or edited doc passes `scripts/rules-check.sh` — the `.gitignore` prose is where a VCS persistence verb is most likely to slip in
- [ ] confirm no `CaptureRecord` fixture bytes changed
- [ ] `cargo clean` in the worktree after the gate
