# Plan review round 1 — `agent-plans/2026-09-17-crate-responsibilities.md`

**Plan:** `agent-plans/2026-09-17-crate-responsibilities.md` ("three crates with one-sentence charters — domain, grammar, ritual")
**Snapshot:** `9cbda16` ("docs(plan): three crates with one-sentence charters — domain, grammar, ritual"), read in the worktree `/home/sonic/Projects/Alex/giwri-crates` on branch `plans/crate-responsibilities`. `9cbda16` is `main` at `1866f7e` plus the plan file only, so every code citation below is a citation of `main`.
**Round:** 1. New review line; no prior rounds and therefore no lifecycle transitions.
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (steps 1–11, plus "Plan layout" and "Convergence assessment")
**Verdict:** `findings` — 12 new findings (3 blocking, 3 major, 6 minor) and 3 questions.

The plan's mechanical claim survives, and it survives well. I re-derived every `use crate::…;` statement in all 33 module files of `crates/giwri-definition/src/` — top level, `grammar/`, `ritual/`, and `tests/` — and the three groups of D4 are **closed at the code level**: not one grammar-group module has a code import of a ritual-group module, the two encoder modules import nothing above `giwri-domain`, every item a ritual-group module imports from a grammar-group module is already `pub use`d in `lib.rs:47-99`, and no `pub(crate)` item is used across a group boundary. The split needs no new public surface and no visibility widening. D8's counts are exact (354 and 75), the `giwri-definition` dependent set is exactly the five crates named, `docs/technical-spec.md` really does name no crate, and the duplication baseline really does carry no path.

What does not survive is the **rule**, which the plan itself names as its whole content ("The rule is the whole content of the plan; the moves are its consequence"). D2 says a type that appears in a durable record belongs to `giwri-domain`; applied to the snapshot, that sends `SchemaVersion`, `DomainSchemas` and `ViewPath` — all three read back out of durable record bytes — into domain, while D4 sends their modules to grammar and forbids the split that would reconcile them. D2's "lowest crate that states it" clause, applied to the one case the plan says prompted it, gives the opposite answer to the checklist item that legislates that case. And D3 reverses a decision an authoritative frozen document settled on 2026-08-25 without citing it. Those are the three blocking findings; everything else is smaller.

---

## New findings

### C1 — D2, applied to the snapshot, does not produce D4's partition, and "nothing is split at the module level" forbids the reconciliation — **blocking**

D2 states the placement rule: "A type that appears in a durable record belongs to `giwri-domain`, even when it is also authored; `giwri-grammar` owns the *parse* of it, never the type". D4 then assigns whole modules, with "nothing is split at the module level".

Three grammar-group modules hold types that appear in durable records and are *reconstructed from record bytes* by consumers:

| type | module, D4 destination | where it appears in a durable record |
| --- | --- | --- |
| `SchemaVersion` | `document.rs` → grammar | `crates/giwri-history/src/record_body.rs:927-932`, `read_schema_version` — "Reads the normalization surface version a revision's normalized digests were taken under"; also `ritual_revision.rs:37,454`, `history_fixture.rs:18` |
| `DomainSchemas` | `document.rs` → grammar | `crates/giwri-definition/src/document_normalization.rs:92,230` — the record encoder takes `schemas: &DomainSchemas`; `grammar/mod.rs:23` states a record's "identity is composed from `DomainSchemas`" |
| `ViewPath` | `scope.rs` → grammar | `crates/giwri-engine/src/exec_records.rs:97,129` — `path: ViewPath` is a record field, decoded by `reader.named("path", \|path\| ViewPath::new(path).ok())`; also `:930-942`, `:985` |

`document.rs:132-144` is explicit about what `SCHEMA_TABLE` is: "Rows are append-only history: a published row's domain versions are frozen, because they are what already-computed normalized identities were taken under." That is record-identity machinery by the plan's own charter language ("the canonical bytes they are identified by"), not a parse of authored text.

The same reading also reaches `ritual.rs` — `Disposition`, `BindingKind`, `ReusePolicy`, `AmbiguousRetry` are all decoded from record bytes in `exec_records.rs:72` and below — at which point almost the whole grammar group qualifies and D2 stops discriminating at all. So D2 is either too broad to yield D4 or, read narrowly enough to spare `ritual.rs`, still contradicts D4 on `document.rs` and `scope.rs`.

This matters more than a misfiled module. The plan opens by objecting that "the crate every other crate depends on for its identity bytes is a parser crate". After the split, `giwri-history` still reaches into a crate chartered as "the two authored files as text" to reconstruct the schema version its digests were taken under. The complaint is renamed, not removed.

**Recommendation: fix**, and the fix is a decision the plan owes rather than an edit the executor can pick. Options: (a) narrow D2 to something that actually yields D4 — "a type whose *values* are stored as record members belongs to domain; a type that is a *shape of the authored document* belongs to grammar, even when a record is derived from it" — and then explain why `SchemaVersion` (stored verbatim, read back by name) is on the grammar side of that line, which I do not think it is; (b) keep D2 as written and move `SchemaVersion`/`DomainSchemas`/`SCHEMA_TABLE`/`read_schema_version` into `giwri-domain`, splitting `document.rs` and dropping "nothing is split at the module level" — which costs the neat module-level table but makes the rule true; (c) keep D2 as written, move all of `document.rs` and `scope.rs` down to `giwri-domain`, and accept that grammar shrinks. (b) is what this repository's own habit favours — one canonical home chosen by responsibility rather than by adjacency is the plan's whole thesis, and the module-level constraint is the convenience that defeats it. `defer` is not available: D2 is the claim under test, and D4's table is the deliverable.

### C2 — D3 reverses a settled, frozen decision in an authoritative document without citing it, and checklist 6.4 cannot be executed as written — **blocking**

`CLAUDE.md` names `docs/gather-population-record-encoding.md` as authoritative ("population record encoding (frozen)"). That document settles the exact question D3 decides, in the opposite direction:

`docs/gather-population-record-encoding.md:59-68`:

> **[Settled 2026-08-25]** The workspace has exactly one JCS encoder, ever … The population-record encoder is implemented in its own dedicated crate that depends on both `giwri-domain` (digest domains, identity types) and `giwri-definition` (`CanonicalJson`), **rather than moving `canonical_json.rs` into `giwri-domain`**: the separate crate keeps each existing crate's responsibility narrow and couples the population encoding to exactly the two things it actually needs.

and again as a numbered settlement at `:664-670`:

> **S2. Which crate owns the encoder — settled 2026-08-25.** … chosen over moving `canonical_json.rs` into `giwri-domain` for narrower responsibilities and less coupling.

Process §2 step 2 is explicit: "The plan is not authoritative over `docs/`; where they disagree, the document wins unless the plan explicitly proposes a correction to that document." The plan's "What is established" table does not mention S2, and D3's own rejected-alternatives paragraph argues against a *fourth encoding crate* — which is not what S2 chose; S2 chose a dedicated *population-record* crate depending on both, a different thing and a live commitment for a later slice.

Checklist item 6.4 then lists `gather-population-record-encoding.md` among docs to be "re-pointed by the D4 table, **prose unchanged**". S2's prose is a decision whose content the plan reverses; re-pointing the crate name and leaving the prose would leave a frozen document asserting that the encoder was deliberately *not* moved into `giwri-domain`, in a repository where it has been. The item is not executable.

**Recommendation: fix.** D3 must cite S2, state that it supersedes it, and give the reason the 2026-08-25 rationale no longer holds (the honest one is available: S2's "narrower responsibilities" argument was made when `giwri-domain`'s charter did not claim identity bytes, and D1 changes that charter). Checklist 6.4 must lift `gather-population-record-encoding.md` out of the "prose unchanged" list into its own item that rewrites §"Encoding contract inherited from requirement 6" and S2, and states what the population-encoder crate now depends on. `reject` — leaving the encoder in place — is defensible and would close C2 and shrink the plan, but it costs D1's `giwri-domain` charter sentence and most of D3.

### C3 — checklist 6.5 places the capture slice's `reserved.rs` where D2's own "lowest crate" clause forbids it, on the case the plan says prompted it — **blocking**

Checklist item 6.5 instructs: "`agent-plans/2026-09-17-capture-boundary-relation.md` and its parent: `capture_disposition.rs` lands in `giwri-ritual`, `reserved.rs` in `giwri-grammar/src/vocabulary/`". The Review history says the plan was "prompted by slice 1 of the capture plan placing a shared constant in the wrong crate twice."

D2's last clause: "A string that two crates both state as a fact is defined in the lowest crate that states it and re-exported upward under the vocabulary of each crate that speaks it."

On the snapshot, `.giwri` is stated as a fact in four places, and the lowest is in `giwri-domain`:

- `crates/giwri-domain/src/authority.rs:92-96` — `EnginePrivateRoot::giwri_state()` is `Self(LogicalPath::from_canonical_static(".giwri"))`
- `crates/giwri-definition/src/scope.rs:32` — `pub const ENGINE_RESERVED_CAPTURE_SEGMENTS: [&str; 2] = [".giwri", ".git"];`
- `crates/giwri-engine/src/publish.rs:2240` and `crates/giwri-lore/src/lore_store.rs:72`

`crates/giwri-domain/Cargo.toml` declares no path dependency at all, and under D1 `giwri-domain` depends on "nothing in the workspace". So a constant homed in `giwri-grammar::vocabulary::reserved` is unreachable from `giwri-domain`, exactly as it is unreachable from `giwri-definition` today — the placement checklist 6.5 prescribes reproduces the duplication the capture slice exists to remove, and D2's own clause says so. The independent round-1 review of that slice reached the same conclusion from the other side (`agent-plans/2026-09-17-capture-boundary-relation-review-round-1.md`, finding P1, on `plans/capture-allowlist-review-6`), where it is also blocking.

This is the sharpest evidence for C1's general shape: the plan states a rule, and its own checklist decides the motivating case by adjacency instead.

**Recommendation: fix.** By D2, `reserved.rs` — or at least the two segment strings — belongs in `giwri-domain`, with `giwri-grammar` re-exporting it under its vocabulary if the authored surface needs to speak it. Checklist 6.5 should say that, and D4's row for `scope.rs` has to answer the same question about `ENGINE_RESERVED_CAPTURE_SEGMENTS`. `defer` — leaving 6.5 to the capture slice's own review line — is not available while this plan is the one claiming to settle placement by rule, and while 6.5 exists at all.

### C4 — the checklist's own measurement method reports crossings that are not imports, and its tripwire fires on them — **major**

Checklist 1.3: "re-run the module import measurement (`grep -oh 'crate::[a-z_]*'` per module) and record it in this plan's evidence table as the pre-move partition; any import crossing the D4 groups is a finding, not a thing to fix silently."

Run exactly as specified, that measurement reports four crossings on the snapshot, none of which is an import:

- `crates/giwri-definition/src/grammar/mod.rs:20-27` — `[`crate::document_normalization`]`, `[`crate::elaborated_graph`]`, and `crate::record_members`, all three in the ritual group, all three inside the module's doc comment explaining why the record vocabulary is *not* imported from there. `grammar/mod.rs`'s only code is four `pub mod` lines, one `pub use crate::name::{…}` (`:37`) and `#[cfg(test)] mod tests;`.
- `crates/giwri-definition/src/error.rs:92` — `[`crate::secret_path_variable`]`, a doc link to a re-exported *function*, not a module; no module of that name exists.

So an executor following 1.3 faithfully raises a finding against `grammar/mod.rs` and stops. The measurement needs to be `use crate::…;` statements, not `crate::` occurrences — which is how I re-derived it, and on that basis the partition is clean (see "What was verified and held").

There is nevertheless a real defect underneath the false positives, and no checklist item covers it: after the split those intra-doc links become unresolvable from `giwri-grammar`, because `crate::document_normalization` will no longer exist in that crate. `rustdoc`'s `broken_intra_doc_links` is on by default, and `grammar/mod.rs:12-16`'s doc also hard-codes the old rule path (`crates/giwri-definition/src/`).

**Recommendation: fix.** Restate 1.3's measurement as `use crate::` statements, and add a checklist item for the doc-comment crossings: `grammar/mod.rs:12-16,20-27` and `record_members.rs:1-3` (which names `[`crate::grammar`]` from the other side) need their links and paths rewritten across the crate boundary or demoted to plain code spans. `defer` is not available — the links are `-D warnings` surface in the phase-7 gate.

### C5 — "345 external `use` lines" is not a count of `use` lines, and 45 of the real ones must each be split — **major**

D6's closing sentence, and the `Consumes` line's per-crate figures, treat 178 + 137 + 13 + 11 + 6 = 345 as `use` lines. Measured on the snapshot, 345 is the count of *lines mentioning* `giwri_definition` at all. The actual `use giwri_definition…` statement count is **122** (`giwri-cli` 29, `giwri-engine` 70, `giwri-sandbox` 12, `giwri-lore` 7, `giwri-history` 4); the remaining 223 are fully-qualified path expressions inside code bodies — `giwri-cli` alone spells `giwri_definition::Disposition::…` eleven times in `why_execution_command.rs`.

The part the plan does not mention at all is that **45 of the 122 `use` blocks name items from more than one destination crate**, and 8 of those name items from all three. A sample, each verified by classifying its brace list against `lib.rs:47-99` and the D4 table:

| site | groups spanned |
| --- | --- |
| `crates/giwri-engine/src/capture.rs:71` | domain + grammar + ritual (`CanonicalJson`, `authority_envelope`, `read_authority_envelope`, `AuthorityEnvelopeError` / `Capture`, `CaptureSummon`, `CaptureWarning`, `ProjectConfig` / `RefinementError`, `validate_refinement`) |
| `crates/giwri-history/src/record_body.rs:41` | domain + grammar + ritual (`ASSURANCES`, `CanonicalJson`, `EnvelopeReader`, `authority_envelope`, `principal_ref_value`, `read_authority_envelope` / `SchemaVersion` / `CANONICAL_RECORD_SCHEMA`) |
| `crates/giwri-cli/src/error_code.rs:14` | domain + grammar + ritual |
| `crates/giwri-engine/src/waking.rs:141` | grammar + ritual (`Disposition`, `Name`, `StreamName` / `EffectiveRuntime`) |
| `crates/giwri-engine/src/terminal.rs:83` | domain + grammar |

Nothing here is hard, and the plan's stated defence holds — an item assigned to the wrong crate fails to compile. But "a mechanical rewrite driven by the D4 table" describes a `sed`, and this is 45 hand-split import blocks plus 223 qualified paths, in a diff the Risks section itself calls "wide and dull, which is where mistakes hide".

**Recommendation: fix.** Correct the figure in `Consumes` and D6, state the two shapes separately (122 `use` blocks, of which 45 split; 223 qualified paths), and give phase 5 an item for the split blocks so the executor sizes the work before starting it.

### C6 — D6's history rationale is false about how git records renames, and it chooses the worse direction by its own logic — **major**

D6: "`giwri-definition` is renamed to `giwri-ritual` by `git mv` so the history of the elaboration modules is continuous, and `giwri-grammar` is carved out of it as a new crate."

Git stores no rename. `git mv` is `mv` plus `git add`/`git rm`; continuity is recomputed at diff time by content similarity (`git log --follow`, `-M`). A file that moves from `crates/giwri-definition/src/name.rs` to `crates/giwri-grammar/src/name.rs` with unchanged content is detected at 100% similarity exactly as one that moves to `crates/giwri-ritual/src/name.rs`. There is no asymmetry to preserve, so the reason D6 gives for its direction does not exist.

If the direction did matter, the plan picked the smaller half. Measured by `wc -l` on the snapshot:

| group | lines |
| --- | --- |
| grammar (incl. `grammar/` 550, `src/ritual/tests.rs` 2879, `tests/` 321) | ≈12,722 |
| ritual (incl. `graph_structural.rs` 2843) | 8,084 |
| encoder pair (`canonical_json.rs` 1276, `authority_envelope.rs` 742) | 2,018 |

The one asymmetry that is real is trivial: whichever crate keeps the directory also keeps its 22-line `Cargo.toml`'s history.

**Recommendation: fix** the reasoning, keep the mechanism. Restate D6 as a choice about which `Cargo.toml` and crate-doc survive as an edit rather than a deletion, or simply say the direction is arbitrary. `reject` is not right: the sentence is load-bearing for an executor deciding how to stage the commits, and it currently teaches something untrue about the tool.

### C7 — `giwri-domain` already declares `serde_json`; the edit is a promotion, not a gain — **minor**

Checklist 2.2: "`giwri-domain` gains the `serde_json` dependency the encoder's *scanner* half needs … and nothing else". `crates/giwri-domain/Cargo.toml:25-26` already has:

```toml
[dev-dependencies]
serde_json.workspace = true
```

so the edit is to promote it into `[dependencies]` and remove the dev entry, not to add one. The scanner surface is small and confirmed: `serde_json` appears in `canonical_json.rs` at `:91` (`fn malformed(error: &serde_json::Error)`), `:98` (a comment), and `:348` (`serde_json::Deserializer::from_slice`) — nowhere else in either moving module.

**Recommendation: fix** the wording. Leaving the dev-dependency in place alongside a real dependency is a duplicate declaration Cargo accepts silently.

### C8 — the split narrows what `portable-check.sh` reaches, and phase 2's item does not notice — **minor**

Checklist 2.3 asserts "`scripts/portable-check.sh` still cross-compiles `giwri-domain` (the encoder is pure)". True, but only transitively and by a chain the split shortens. `scripts/portable-check.sh:21` is `cargo check -p giwri-sandbox --target "${TARGET}"`; `giwri-sandbox` reaches `giwri-domain` through `giwri-definition` today. Its entire use of that crate is grammar-group:

`crates/giwri-sandbox/src/spec.rs:28` (`BindingKind`, `Capability`, `ViewPath`), `:1254` (`containment`), `protocol.rs:83`, `supervision.rs:22`, `boundary.rs:45`, `runtime_projection.rs:451`, `unsandboxed.rs:155-156` — `ViewPath`, `StreamName`, `Capability`, `BindingKind`, `containment` and nothing else.

So after the split `giwri-sandbox` depends on `giwri-grammar` alone, and `giwri-ritual` — `graph_structural.rs`, `document_normalization.rs`, `elaborated_graph.rs`, 8,084 lines — **drops out of the foreign-target check entirely**, where today it is covered. That is a real reduction in what the SHI-F2 detector incidentally proves, and `scripts/threshold-dependency-check.py`'s docstring relies on exactly this mechanism ("`giwri-domain` has a comparable property — no I/O at all — but that one is already enforced, by `scripts/portable-check.sh` compiling for a foreign target").

**Recommendation: fix** by noting it and deciding: either accept the narrowing explicitly, or add `-p giwri-ritual` to the cross-check. The narrowing is defensible — the check's stated subject is the helper binary — but it should be a decision, not a side effect.

### C9 — checklist 1.1 and checklist 7.4 contradict each other on `rules-check.test.sh` — **minor**

Checklist 1.1 requires that "the existing threshold fixtures pass unchanged". Checklist 7.4 requires `grep -rn 'giwri.definition' crates scripts docs CLAUDE.md DEFERRED.md .github` to return nothing outside this plan. One of the existing threshold fixtures is `scripts/rules-check.test.sh:410-424`:

```sh
[target.'cfg(target_os = "linux")'.dependencies]
posix = { package = "nix", version = "0.31" }
vocabulary = { package = "giwri-definition", path = "../giwri-definition" }
```

with `:423` asserting the diagnostic contains `names giwri-definition`. The fixture builds a synthetic repo, so it would keep passing unchanged — and would keep the string in `scripts/`, failing 7.4. (Its alias is also, awkwardly, `vocabulary`, the name D5 gives the real module.)

**Recommendation: fix** — give phase 1 an item that re-points this fixture's package name to a crate that will still exist, and say so in 1.1 rather than "unchanged".

### C10 — checklist 4.3 is in the wrong phase and describes a change that is not needed — **minor**

Checklist 4.3, under "### 4. `giwri-definition` becomes `giwri-ritual`": "`worked_example.rs`'s `include_str!` path to `docs/authored-surface-schema.md` is re-derived from the new crate depth".

D4 sends `worked_example.rs` to **`giwri-grammar`**, which is phase 3, not phase 4. And the path needs no re-derivation: `crates/giwri-definition/src/worked_example.rs:170` is `include_str!("../../../docs/authored-surface-schema.md")`, and `crates/giwri-grammar/src/worked_example.rs` sits at identical depth. Every candidate destination in this plan is `crates/<name>/src/`, so the literal is unchanged in all three.

**Recommendation: fix** — delete the item, or fold it into phase 3 as a check that the fidelity test (`worked_example.rs:168-175`) still passes.

### C11 — two counts in "What is established" are wrong, and one of them hides a consumer — **minor**

**`Disposition`.** The table says "`giwri_definition::Disposition` … is imported at 15 sites in `giwri-engine`". Measured: 18 occurrences of `giwri_definition::…Disposition` across the workspace, of which **5** are `use` lines in `giwri-engine` (`terminal.rs:83`, `input_conflict.rs:49`, `observation_authority_conformance.rs:41`, `waking.rs:141`, `instance_recovery.rs:113`) and **13 are fully-qualified paths in `giwri-cli`** (`why_execution_command.rs:1609,1648,1651,1652,1692,1729,5632,5687,5909,5912,5931`; `error_code.rs:763,770`). `giwri-cli` is the crate the collision analysis omits, and it is the one most likely to name a capture disposition too.

**`error.rs`.** The table calls it "the widest, importing 9 siblings". `error.rs:8-11` imports **4**: `document`, `name`, `scope`, `secret_requirement` (plus `giwri_domain` at `:12`). The other five names in a `crate::` scan are doc links, including `crate::secret_path_variable` at `:92`, which is not a module. The claim the row exists to support — that every one is parser-side — holds.

**Recommendation: fix** both figures, and name `giwri-cli` in D9's collision analysis.

### C12 — checklist 6.2 misses two `giwri-definition` references in `scripts/rules-check.sh` — **minor**

Checklist 6.2 names "the `is_production_file` and exemption cases that name `crates/giwri-definition/src/`". The crate name appears in four places in that script, and the two the item does not name are user-visible strings:

- `:194` — the rule's comment, "The authored grammar has one home, `crates/giwri-definition/src/grammar/`."
- `:216` — `crates/giwri-definition/src/grammar/*) continue ;;` (the exemption, inside `scan_production_region`, applied to *both* rules)
- `:233` — `definition_crate_source()`'s `crates/giwri-definition/src/*.rs | crates/giwri-definition/src/*/*.rs`
- `:366` — the violation message, "authored key spelled at the read site; import it from `giwri_definition::grammar`"
- `:369` — "the project manifest name is spelled in code; import `giwri_definition::grammar::documents::PROJECT_MANIFEST`"

`:366` and `:369` tell a contributor which crate and module path to import from; after D5 both are wrong twice over (crate and module). `is_production_file` (`:181-187`) itself names no crate — it matches `tests.rs` and `*/tests/*` only — so that half of the item is a misreading.

**Recommendation: fix** the item's enumeration. Checklist 7.4's grep would catch these, but only at the end of the gate.

---

## Questions

**Q1 — is D9 still needed after the split it is attached to?** D9 renames the capture slice's new type to `NodeDisposition` "so the two never share a namespace". But after this plan, `Disposition` lives in `giwri-grammar` (`ritual.rs:922`, moved by D4) and `capture_disposition.rs` lands in `giwri-ritual` (checklist 6.5) — two namespaces already. The residual collision is only in a consumer importing both unqualified, and the plan has not measured where that would be; `giwri-cli`'s 13 qualified `giwri_definition::Disposition::…` spellings (C11) would not collide at all. Is D9 a real consequence of this split, or a preference being recorded in the plan that happens to be open?

**Q2 — is editing a plan that is itself mid-review this plan's to do?** Checklist 6.5 edits `agent-plans/2026-09-17-capture-boundary-relation.md`, whose own round 1 is open with three blocking findings on `plans/capture-allowlist-review-6`, one of which turns on the same layering question as C3. A fold applied from outside a review line is a fold neither line's history records. Should 6.5 instead be a stated *prerequisite* that the capture slice's next fold consumes, leaving the edit to that line?

**Q3 — does the `giwri-grammar` charter describe the crate D4 builds?** D1 gives it "the two authored files as text … and the reserved vocabulary those files may and may not name". The reserved vocabulary is `ENGINE_RESERVED_CAPTURE_SEGMENTS`, which C3 argues belongs in `giwri-domain` by D2's own clause. If C3 is fixed by moving it down, the charter's second half is a re-export rather than a responsibility — is the sentence still one sentence about one thing?

---

## What was verified and held

The following claims were checked against `1866f7e` and are correct. They are recorded so a later round does not re-derive them.

**The partition is closed at the code level.** I extracted every `use crate::…;` statement (including multi-line brace lists) from all 33 module files — 27 top-level, 5 under `grammar/`, `src/ritual/tests.rs` — plus both integration tests. No grammar-group module has a code import of a ritual-group module; the only crossings are doc comments (C4). The full ritual→grammar edge is `path_overlap::{Containment, capture_containment, containment, equal_scope_join, refines}`, `project::Capture`, `scope::{CapturePattern, ViewPath}`, `document::{DomainSchemas, RitualDocument}`, `fault_overlay::FaultOverlay`, `name::{Name, SlotRef, RESERVED_PROJECT_SLOT}`, `error::DefinitionError`, and nineteen types from `ritual::{…}` — and I checked each one against `lib.rs:47-99`: **every item is already `pub use`d**, so the split requires no new public surface.

**`pub(crate)` closure holds.** `reader.rs`'s `TableReader`, `ValueReader`, `Keyword` and their 20 methods are named by no ritual-group module. `Ritual::parse` (`ritual.rs:1530`) and `FaultOverlay::parse` (`fault_overlay.rs:90`) are called only from `document.rs:482,484`. `document::read_schema_version` (`:432`) only from `project.rs:22,351` and `document.rs:480`. `document_normalization`'s 16 `pub(crate)` helpers and `PathSpelling` only from `elaborated_graph.rs:…`. `record_members`' five `pub(crate)` consts only from the two encoders. No visibility widening is required by the split.

**`#[cfg(test)]` closure holds.** Grepping every grammar-group file — including `src/ritual/tests.rs` (2879 lines, 76 tests) and `src/grammar/tests.rs` — for every ritual-group public name returns only doc-comment prose (`src/ritual/tests.rs:1175`). The one test that crosses is `record_members.rs:38`, which reaches from ritual *into* grammar (`use crate::grammar::ritual_document::{capture_summon, ritual, summon};`) — the permitted direction, and it becomes `giwri_grammar::vocabulary::…`. `grammar/tests.rs:110` reaches `crate::document::SCHEMA_VERSION`, grammar to grammar.

**`tests/` moves cleanly.** `tests/boundary_summon_example.rs:1` imports `BoundarySummon, InputSource, Name, RitualDocument, SlotKind`; `tests/boundary_summon_surface.rs:1-3` imports `BoundarySummon, CapturePattern, DefinitionErrorKind, Name, RitualDocument, SlotKind`. All grammar-group. D4's placement of `tests/` in `giwri-grammar` is right.

**D3's encoder claim holds.** `canonical_json.rs` has zero `use crate::` — its imports are `serde::Deserialize`, `serde::de::{…}`, `std::cmp::Ordering`, `std::fmt`, `std::fmt::Write` (`:31-35`). `authority_envelope.rs:37-45` imports `crate::canonical_json::CanonicalJson`, `giwri_domain::{…}`, `std::fmt`, `std::str::FromStr`; its test module (`:518-523`) adds only `giwri_domain` items. Neither touches `reader`, `Name`, `toml` or `unicode-normalization`. Answering the specific question: `authority_envelope.rs` uses **nothing** from the parser.

**No `giwri-domain` rule is broken by the move.** The only stated property is "no I/O at all", enforced by the foreign-target check (`scripts/threshold-dependency-check.py:15-17`); `serde_json`'s scanner use at `canonical_json.rs:348` is `from_slice`, pure Rust, and cross-compiles today inside `giwri-definition` through the same check. `docs/engineering-rules.md` states no "no serde_json" rule for that crate.

**`error.rs` does not pull ritual into grammar.** No `GraphError`, `IdentityError`, `RefinementError` or `NormalizationError` appears anywhere in the file. The embedding runs the other way: `document_identity.rs:31,43` has `Definition(DefinitionError)`.

**`ValidatedRitual::validate` is in the ritual group, not grammar.** `lib.rs:67-70` exports `ValidatedRitual` from `graph.rs`, which D4 assigns to `giwri-ritual`. `graph_structural.rs` is not a top-level module at all — `graph.rs:9-10` declares it `#[path = "graph_structural.rs"] mod structural;`, so it necessarily moves with `graph.rs`. `document_normalization.rs`, `runtime_identity.rs` and `elaborated_graph.rs` import only `pub use`d items from `document.rs`, so D4 needs no grammar export that is not already public.

**D8's counts are exact.** 354 `#[test]` in `crates/giwri-definition`, 75 in `crates/giwri-domain`. The split is grammar 209, ritual 117, encoder 28 — and the canonical-bytes fixtures the plan asks the executor to pin are 21 in `canonical_json.rs` and 7 in `authority_envelope.rs`, both of which move together into `giwri-domain`, so no pinned byte crosses a crate boundary alone.

**Consumers.** `giwri-definition` is named by exactly five manifests plus its own (`giwri-history`, `giwri-lore`, `giwri-sandbox`, `giwri-cli`, `giwri-engine`). The per-crate figures 178/137/13/11/6 are exact as *mention* counts (C5). No crate declares it in `[dev-dependencies]`. There are no doc-tests naming it — every fenced block in the crate is ```` ```text ````. `.github/` names no crate but `giwri-cli` (`ci.yml:485`, `cargo deb -p giwri-cli`). There are 10 external `giwri_definition::grammar::` paths (`giwri-cli` 7, `giwri-lore` 2, plus `ritual_command.rs:950-951` in a test module), all covered by checklist 3.2. There is no `giwri-limits` crate — it is `giwri-threshold`, which the plan correctly names.

**Documents.** `docs/technical-spec.md` names no `giwri-*` crate (its one prose mention is "the sandbox crate", `:634`). `docs/architecture-freeze-synthesis.md` names none. `docs/roadmap.md` names `giwri-sandbox` once (`:170`) as a milestone result, not a structure. The six docs checklist 6.4 lists are the complete set outside `agent-plans/`, together with `DEFERRED.md:492,494` — I re-ran the scan and found no seventh.

**The duplication ratchet is path-free.** `scripts/duplication-baseline.json` is seven scalars and a date; `scripts/duplication.sh`'s `ignore` array (`:55-57`) is empty. Moving files cannot invalidate it. The current production figure is 0.47% against a 1.5% ceiling, so the small `lib.rs` re-export blocks the split adds have ample headroom.

**#94 is as described.** `ad978ea`, "refactor: rename giwri-core to giwri-domain, giwri-exec to giwri-engine (#94)", 205 files changed, 977 insertions, 880 deletions.

**Step 10 (plan layout) passes.** `## Review history` is the last top-level section and contains all of the plan's process material. Nothing above it carries a finding id, round number, probe name or pointer into the history. Checklist items carry no references. The evidence table is design-with-measurement, which the layout rule explicitly permits.

---

## Convergence assessment

| signal | reading |
| --- | --- |
| **Blocking findings per round** | 3 in round 1. No trend yet. |
| **New findings per round** | 12 (3 blocking, 3 major, 6 minor). High for a 26-item plan, but 8 of the 12 are single-sentence corrections to measured figures or checklist items; the substance is C1–C3. |
| **Second-order share** | 0 — there is no prior fold. |
| **Checklist item count** | 26 items across 7 phases. Small, and well below the ~30-item slice size the process names as the split threshold. No split is indicated. |
| **Premise failures** | n/a (round 1). Every premise I could check was checkable by reading; four of the plan's own measured claims were wrong (C5, C6, C11 ×2) and one was a misreading of a script (C12), which is the signal to re-measure during the fold rather than to re-argue. |
| **Findings per decision** | **D2 carries C1 and C3; D4 carries C1, C4 and C10; D3 carries C2.** Three findings anchored on the D2/D4 pair is at the threshold the process names for "question the decision". |
| **Unmeasured premises carried forward** | 0. Nothing in this plan turns on a measurement nobody has taken — it is all readable from the tree. **No spike is warranted.** |

**Recommendation: another round, with the next round's brief naming D2 explicitly.**

The plan is close. Its mechanical half is measured, correct, and unusually well closed — I tried hard to break the partition and could not. Two of the three blockers (C2, C3) are bounded: cite and supersede S2, and move one constant down. The one that is not bounded is C1, and it is the plan's own claim under test: the placement rule does not decide the cases the plan applies it to, and the "nothing is split at the module level" constraint is what prevents it from doing so. That is the shape the process calls "a decision, not its implementation, under review" — D2 has accreted two findings in one round, and C3 shows it giving the wrong answer on the case the plan was written to fix.

So the fold should not patch D2 with an exception for `document.rs`. It should either narrow D2 to a rule that provably yields D4 across `SchemaVersion`, `DomainSchemas`, `ViewPath` and `ENGINE_RESERVED_CAPTURE_SEGMENTS`, or accept module-level splitting and let the rule move what it says it moves. Either way the answer belongs in D2 and D4 together, and the next round should be asked to re-derive the four cases above against whichever rule survives.

Not `freeze and execute`: against the owner's stated bar — no blocking findings before execution — three remain open, and C1 is the kind that gets executed into the tree and then costs a second 200-file diff to undo. Not `split the plan`: 26 items is small and the phases are genuinely sequential. Not `spike first`: nothing is unmeasured.
