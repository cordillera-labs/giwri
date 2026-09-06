# Plan: Capture as an explicit allowlist, with unmapped-path reporting

**Date:** 2026-09-05
**Status:** Not Started
**Scope:** Invert the project Capture default from preservation-first ("omit `[capture]`, admit the whole root") to an explicit allowlist ("`include` is the grant; omission is a validation error"), and pair it with a three-state classification of every node under the project root — *included*, *excluded*, *unmapped* — so that a path with no stated disposition is reported at admission and by a status command. Unmapped nodes warn by default; a project (`giwri.toml`) or a machine/user (local engine configuration) may independently escalate that to a refusal, and the two scopes combine by OR. This is a breaking `giwri.toml`-domain surface change (`giwri_schema = "0.4.0"`), a doc reconciliation of the preservation-first Capture default, and a new machine-local configuration surface that must never influence captured identity or enter recorded history.
**Consumes:** the `0.3.x` `[capture]` path-scope algebra (`crates/giwri-definition/src/scope.rs`, `path_overlap.rs`, `capture_refinement.rs`), the admission Capture walk (`crates/giwri-exec/src/capture_walk.rs`, `capture.rs`), the existing Capture warning surface (`Capture::useless_narrowing`, `crates/giwri-cli/src/capture_warning_report.rs`), `giwri init` scaffolding.
**Unblocks:** bounded storage growth under long-lived immutable history; a credible answer to accidental credential admission; a `giwri status` surface for host-vs-grant drift.
**Does not implement:** glob patterns, `.gitignore` consultation at admission, size-based admission budgets, retroactive Cremation of already-admitted junk, any change to Publish or to the preservation-first *Publish* law in `boundary-summon-semantics.md`.

## Decision record

Ratified by the owner on 2026-09-05 in conversation:

1. **The default flips.** Omitting `[capture]`, or declaring it without `include`, is no longer "capture everything"; it is a located validation error that names the fix. An explicit `include = []` remains an intentionally empty Capture. The rationale is the asymmetry of failure modes under immutable content-addressed storage: an allowlist that is too narrow fails *loudly* on the first run at zero durable cost, while a default that admits everything succeeds *silently* and its cost — churning build outputs that defeat CAS dedup, and credentials that become durable history — is cumulative and invisible until it is not. `docs/authored-surface-schema.md` §"`giwri.toml`" currently settles this the other way and must be reconciled, not contradicted.
2. **Every node gets a disposition.** A node under the project root is *included* (some `include` contains it and no narrower `exclude` does), *excluded* (some `exclude` contains it, or it is engine-reserved), or *unmapped* (neither). Directories that merely *contain* an include are traversal, not unmapped. Unmapped reporting names the **shallowest** unmapped node and does not descend: `target/` is one line, never forty thousand.
3. **Unmapped is a warning by default, a refusal by opt-in.** The key is `unmapped = "warn" | "refuse"`. It exists at two scopes:
   - **project scope**, `[capture] unmapped` in the tracked `giwri.toml` — "this project requires a complete mapping";
   - **machine/user scope**, in a new local engine configuration file — "all local execution on this machine requires it".
   The effective policy is the **OR**: refuse if either scope says refuse. Omitted at both scopes means `warn`.
4. **Local policy never enters history.** The machine/user scope changes whether admission *proceeds*, never what is *captured*; a refusal happens before any record is written and is a CLI outcome, not a recorded fact. Unmapped paths themselves are a fact about the host, not about captured project state: they are reported as `MachineWarning`s alongside the existing Capture warnings and are never part of a `CaptureRecord`. (Per `docs/operation-message-semantics.md`: annotation, not control; per the decentralized bias: no replica may learn anything from another replica's local policy.)
5. **Silence is an explicit disposition.** The only way to quiet an unmapped warning is to add the node to `include` or `exclude`. The `[capture]` block thereby becomes a complete, reviewable statement about the project root.
6. **`.gitignore` is imported, never consulted.** Admission must not read a file whose algebra differs (globs) and whose content is unversioned by GIWRI. A one-shot seed at `giwri init` is permitted as a *later* item (see non-goals); it is not in this plan.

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
- This is a **breaking** row: an omitted table changes meaning. The append-only mapping table in `docs/authored-surface-schema.md` §"Schema versions" gains a `0.4.0` row moving only the `giwri.toml` domain; `[ritual]` and `[fault_overlay]` stay where they are and every normalized Ritual and fault-overlay record is byte-identical across the row.
- `Capture::include` becomes `Vec<CapturePattern>` (no `Option`); `uses_default_whole_root` is removed. `CaptureRecord`/`SelectionEvidence` decoding must keep accepting established records whose selection is absent (whole-project Captures made under `0.3.x`): those records retain their exact canonical bytes and their meaning.

### Machine/user configuration (new, local, unversioned by `giwri_schema`)

- Location: `$XDG_CONFIG_HOME/giwri/config.toml` (default `~/.config/giwri/config.toml`), overridable by `GIWRI_CONFIG` for tests and unusual hosts. Absent file → all defaults.
- Contents in this plan: exactly one key.

  ```toml
  [capture]
  unmapped = "refuse"
  ```

- Its own required `giwri_local_schema = "0.1.0"` key so that a future change to this file is versioned without touching the authored-surface table; the file is not an authored surface and never contributes to any identity.
- Read once per CLI invocation, by the CLI layer only. `giwri-exec` receives an already-resolved `UnmappedPolicy` value; nothing below the CLI knows a config file exists.

### Reporting

- **At admission Capture:** after the walk, each shallowest unmapped node becomes a `MachineWarning` (`capture.unmapped`, located at the project-relative path) printed through the existing `capture_warning_report` path. Under `refuse`, the invocation exits with a new stable machine error code (`capture_unmapped_refused`) *before* the admission Capture is recorded; the message lists the unmapped roots and names both scopes' settings so the operator can see which one demanded it.
- **`giwri status`:** new command that classifies the project root against the tracked grant without executing anything and prints included / excluded / unmapped roots (shallowest-node rule for all three), plus the effective `unmapped` policy and where each scope's value came from. Read-only; touches no store.

## Classification algorithm

Given the include set `I` and exclude set `E` (path scopes, already validated for the existing containment algebra), walk the project root:

- engine-reserved names (`.giwri`, `.git`) → *excluded*, do not descend;
- a node some `e ∈ E` contains → *excluded*, do not descend;
- a node some `i ∈ I` contains → *included*, capture beneath it as today (narrower excludes still apply inside);
- a directory that contains some `i ∈ I` (is a proper ancestor of an include) → traversal, descend, no disposition of its own;
- anything else → *unmapped*, report, do not descend.

The walk visits only included subtrees plus the ancestor chain of each include plus one level of unmapped siblings along that chain, so its cost is bounded by the grant, not by the size of the junk. The classification is deterministic given `(I, E, directory listing)` and never touches file contents.

## Non-goals

- Glob or regex patterns. The path-scope algebra is unchanged.
- Reading `.gitignore` at admission (rejected above). Seeding `exclude` from `.gitignore`'s literal directory entries at `giwri init` is a candidate follow-up and gets a `DEFERRED.md` entry, not implementation here.
- Size- or count-based admission budgets.
- Any change to Publish, to explicit Capture Summons' refinement rules (they may still only narrow the grant), or to the preservation-first *Publish* law.
- Retroactive reclamation of content admitted under the old default (Cremation/payload release already exist; this plan does not schedule them).
- Any per-replica or recorded form of the `unmapped` policy.

## Implementation checklist

### 1. Tests first (red)

`giwri-definition` (`project.rs`, `capture_refinement.rs`):
- [ ] omitting `[capture]` under `0.4.0` is `CaptureIncludeRequired`, located at the document root, message names `include` and the `include = []` spelling
- [ ] `[capture]` without `include` under `0.4.0` is `CaptureIncludeRequired` located at `[capture]`
- [ ] `include = []` still parses as an intentionally empty Capture
- [ ] `unmapped` absent → `Warn`; `"warn"` / `"refuse"` parse; any other string is a located error naming the closed pair
- [ ] the `0.4.0` mapping row exists, moves only the `giwri.toml` domain, and `0.3.1` documents still parse with the old default (the table is append-only; old rows keep their meaning)
- [ ] `useless_narrowing` behaves identically with `include` as a plain `Vec`
- [ ] classification unit tests over a synthetic listing: included / excluded / unmapped / traversal-ancestor cases; shallowest-node rule; engine-reserved names excluded; determinism across listing order

`giwri-exec` (`capture_walk.rs`, `capture.rs`):
- [ ] admission Capture over a root with an unmapped sibling captures only the grant and yields one `capture.unmapped` warning at the shallowest node
- [ ] nested junk under an unmapped directory yields exactly one warning and is never opened
- [ ] a directory that is only an ancestor of an include yields no warning
- [ ] `UnmappedPolicy::Refuse` with any unmapped node → `CaptureFailure::UnmappedRefused` listing the roots, and **no** `CaptureRecord` is written (assert the store is untouched)
- [ ] `UnmappedPolicy::Refuse` with a complete mapping → ordinary success
- [ ] established `0.3.x` `CaptureRecord`s with absent selection decode byte-for-byte as before (fixture)

`giwri-cli`:
- [ ] local config: absent file → defaults; `unmapped = "refuse"` read; bad value / missing `giwri_local_schema` → located error naming the file; `GIWRI_CONFIG` override honoured
- [ ] OR semantics: (project warn, local warn) → warn; (refuse, warn) → refuse; (warn, refuse) → refuse; (refuse, refuse) → refuse; the refusal message names which scope(s) demanded it
- [ ] `giwri status` prints the three classes and the effective policy with provenance; exits 0 with unmapped nodes under `warn`, non-zero under `refuse`; writes nothing to the store
- [ ] `giwri init` scaffolds a `[capture]` block with an explicit `include` and a comment on `unmapped`
- [ ] machine error code `capture_unmapped_refused` is stable and enumerated with the others
- [ ] `awaken` under `refuse` with unmapped nodes exits with that code before any Activation becomes eligible

### 2. Definition surface

- [ ] add the `0.4.0` row to `DomainSchemas` (project domain bump only) and the append-only mapping table in `docs/authored-surface-schema.md`
- [ ] `Capture::include: Vec<CapturePattern>`; remove `uses_default_whole_root`; add `unmapped: UnmappedPolicy`
- [ ] `CaptureIncludeRequired` error kind, message, and machine code
- [ ] gate the omission error on the document's project-domain version so `0.3.x` documents keep the old default
- [ ] update `capture_refinement.rs` and every caller of the removed `Option`

### 3. Classification and walk

- [ ] implement the classification as one shared primitive in `giwri-definition` (or `giwri-exec` if it needs directory listings) used by both the admission walk and `giwri status` — one implementation, per the repository's shared-invariant rule
- [ ] extend `capture_walk.rs` to emit unmapped roots without descending; thread `UnmappedPolicy` into `capture`/`capture_at`/`capture_within*`
- [ ] `CaptureFailure::UnmappedRefused { roots }`; ensure it fires before any record write
- [ ] keep `SelectionEvidence` decoding tolerant of absent selection

### 4. CLI

- [ ] local configuration reader (`crates/giwri-cli/src/local_config.rs`): XDG resolution, `GIWRI_CONFIG`, `giwri_local_schema`, single `[capture] unmapped` key
- [ ] resolve the effective policy (OR) in one place; pass the value into `giwri-exec`
- [ ] `capture.unmapped` warning kind in `capture_warning_report.rs`
- [ ] `capture_unmapped_refused` error code and message naming the demanding scope(s)
- [ ] `giwri status` command
- [ ] `giwri init` scaffolding change

### 5. Documentation

- [ ] `docs/authored-surface-schema.md`: rewrite the `[capture]` paragraphs (allowlist, `include` required, `unmapped`, classification, shallowest-node rule), add the `0.4.0` row and its prose, update the worked example and the "Explicitly rejected" list (glob patterns, admission-time `.gitignore`)
- [ ] `docs/boundary-summon-semantics.md`: admission Capture section — the grant is the explicit include set; Summons still only narrow; state that unmapped reporting and the refusal are pre-record and unrecorded
- [ ] new section in `docs/storage-and-execution-view-semantics.md` or `docs/retention-residency-and-archive-semantics.md` (whichever owns storage-growth argument) stating the dedup-inversion rationale: stable junk costs once, churning junk costs every admission
- [ ] `docs/developer-tooling.md` / CLI docs: `giwri status`, the local config file, `GIWRI_CONFIG`
- [ ] `docs/decentralized-project-state.md`: one paragraph that machine-local policy is never recorded or merged
- [ ] `docs/roadmap.md`: place this slice (it is a V1 authored-surface break and should land before the schema freeze in `docs/persistence-schema-freeze-requirements.md`)
- [x] `DEFERRED.md`: entry for `.gitignore` seeding at `giwri init` (added 2026-09-05 alongside this plan)
- [ ] `DEFERRED.md`: entry for size-based admission budgets (rejected for now, with the reason)

### 6. Validation

- [ ] `scripts/check.sh` (rules, alias, duplication ratchet, fmt, pedantic clippy `-D warnings`, workspace tests, coverage gate: 100% lines/functions, documented region threshold)
- [ ] `scripts/dylint.sh`, `scripts/portable-check.sh`
- [ ] confirm no `CaptureRecord` fixture bytes changed
- [ ] `cargo clean` in the worktree after the gate
