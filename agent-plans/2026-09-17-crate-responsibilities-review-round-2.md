# Plan review round 2 — `agent-plans/2026-09-17-crate-responsibilities.md`

**Plan:** `agent-plans/2026-09-17-crate-responsibilities.md` ("three crates with one-sentence charters — domain, grammar, ritual")
**Snapshot:** `e7b1ddb` ("docs(plan): fold crate-responsibilities round 1 — the encoder goes in domain"), read in the worktree `/home/sonic/Projects/Alex/giwri-crates` on branch `plans/crate-responsibilities`. `e7b1ddb` is `main` at `1866f7e` plus this plan and its round-1 file, so every code citation below is a citation of `main`.
**Round:** 2. Prior round: `agent-plans/2026-09-17-crate-responsibilities-review-round-1.md` (C1–C12, Q1–Q3). The fold is `e7b1ddb` (43 insertions, 31 deletions, plan file only).
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (steps 1–11, "Between rounds", "Plan layout", "Convergence assessment")
**Verdict:** `findings` — 2 reopened (both blocking), 10 resolved, and 9 new findings (1 blocking, 2 major, 6 minor).

The fold is good work on eleven of twelve findings. Every corrected figure I re-measured is now right (122 `use` blocks, 45 spanning, 223 qualified paths, 5 + 13 `Disposition` sites, `error.rs`'s 4 sibling imports, the `serde_json` dev-dependency, the `≈12,722` / `8,084` / `2,018` line split), D3 now cites and explicitly supersedes the settled decision it reverses, the rename direction is reversed with the git claim corrected, and the item that edited another plan is gone.

What did not close is the shape round 1 named: **D2 and D4 still disagree, and the disagreement is now inside D2's own text.** D2 states that `ENGINE_RESERVED_CAPTURE_SEGMENTS` "belongs in domain"; D4 sends its module, `scope`, to grammar, asserts "nothing is split at the module level", and closes with "Under D2 as narrowed, the module-level table is the partition; nothing needs splitting". No checklist item moves the constant. The same collision reappears on a constant round 1 did not test: `CANONICAL_RECORD_SCHEMA`, which versions every record body in the engine and in history, lives in `document_normalization.rs` and would land in `giwri-ritual`.

I applied the narrowed rule myself to all 27 modules and to `giwri-domain`'s own types. It yields D4 cleanly everywhere except those two constants and one clause; the detail is under C1 and C13–C14.

---

## Prior findings

| id | round 1 | round 2 | evidence |
| --- | --- | --- | --- |
| C1 | blocking | **reopened** | D2 now says the constant belongs in domain; D4 still says `scope` → grammar and "nothing needs splitting". See below. |
| C2 | blocking | **resolved** | D3 quotes `:59-68` and S2 `:664-670`, names the premise that fails, and checklist 6.4 is a dedicated item rewriting both passages. The document's own precedent for a dated reconciliation note is `gather-population-record-encoding.md:21-31`. |
| C3 | blocking | **reopened** | The half that closed: checklist 6.5 no longer edits another plan, and D2 states the constants' home. The half that did not: C3's recommendation was "D4's row for `scope.rs` has to answer the same question about `ENGINE_RESERVED_CAPTURE_SEGMENTS`", and D4's row does not. |
| C4 | major | **resolved** | 1.3 now measures `use crate::…;` statements "(multi-line brace lists included)" and separately lists the crossing intra-doc links; 3.2 and 4.2 rewrite them. |
| C5 | major | **resolved** | Re-measured: 122 `use giwri_definition` blocks (121 plain plus `giwri-engine/src/process_environment.rs:80`'s `pub use`), 29/70/12/7/4 by crate, 345 total mentions → 223 qualified paths. 45 blocks span more than one destination. 5.1 gives the split blocks their own item. |
| C6 | major | **resolved** | D6 is reversed, and the git claim is now correct ("Git records no renames … recovered by content similarity in either direction"). Phases 3 and 4 follow the new direction consistently — see "What was verified and held". |
| C7 | minor | **resolved** | 2.2 reads "promotes `serde_json` from dev-dependency to dependency". |
| C8 | minor | **resolved** | 2.3 names `-p giwri-ritual` beside `-p giwri-sandbox`, with the reason. (New: C20.) |
| C9 | minor | **resolved** | 1.1 re-points the `:410-424` fixture and renames its `vocabulary` alias. |
| C10 | minor | **resolved** | The mis-phased item is deleted; 3.2 ends with the fidelity test at the unchanged `include_str!` depth. Confirmed: `worked_example.rs:170` is `include_str!("../../../docs/authored-surface-schema.md")` and every destination is `crates/<name>/src/`. |
| C11 | minor | **resolved** | Both figures re-measured and correct: 5 `use` lines in `giwri-engine`, 13 qualified spellings in `giwri-cli`; `error.rs:8-11` imports 4 siblings. `giwri-cli` is now named in the row. |
| C12 | minor | **resolved** | 6.2 enumerates `:194`, `:216`, `:233`, `:366`, `:369`. |
| Q1 | question | **answered** | D9 keeps the rename and states the measured reason. Outside this snapshot, the capture slice has consumed it on its own line (`19a3754`, whose `Consumes` reads "its relation answer is named `NodeDisposition` for the reason that plan measures"), so nothing is double-decided. |
| Q2 | question | **answered** | Checklist 6.5 is gone; "Does not implement" now says "any edit to another plan". |
| Q3 | question | **open** | The fold answers "a re-export is how grammar speaks it". That answer is only available if the constant actually moves down, which under C1/C3 it currently does not. Carried forward with C1. |

---

## New findings

### C13 — `CANONICAL_RECORD_SCHEMA` lands in `giwri-ritual`, so `giwri-history` reaches into the Ritual-elaboration crate to encode every record body — **blocking**

D4 sends `document_normalization` to `giwri-ritual`. `CANONICAL_RECORD_SCHEMA` is declared there (`crates/giwri-definition/src/document_normalization.rs:106`) and is not a Ritual-elaboration fact:

- `crates/giwri-history/src/record_body.rs:28` — "Every body carries [`CANONICAL_RECORD_SCHEMA`] as its `schema` member"; used at `:301` when writing and `:443,449` when reading.
- `crates/giwri-engine/src/record_encoding.rs:59,199,235` — the engine's generic body encoder and its version gate.
- `docs/persistence-schema-freeze-requirements.md:150` — "It is not only a record-layout marker: `document_normalization.rs`'s `schema_marker()` puts it inside the normalized-definition, normalized-run-metadata, normalized-fault-overlay and elaborated-graph records, which are *content identities*, so bumping it … would have re-identified every `DocumentIdentity` in GIWRI."

Under D2 as narrowed the answer is unambiguous: a Capture observation record body carries this member and would exist if no file were ever authored, so the constant is "true of records regardless of what any authored file says" — `giwri-domain`. Under D4 it goes to `giwri-ritual`, and `giwri-history` acquires a manifest dependency on `giwri-ritual` for it alone (its only other `giwri-definition` imports at `record_body.rs:41` are domain-group and `SchemaVersion`).

That is the plan's opening complaint relocated, not removed: "the crate every other crate depends on for its identity bytes is a parser crate" becomes "the crate history depends on for its record-layout version is the Ritual-elaboration crate", against a `giwri-ritual` charter that says "what a parsed Ritual means". And it cannot be reconciled inside D4, because the constant shares `document_normalization.rs` with the three Ritual-document encoders, which D3 correctly keeps in ritual.

**Recommendation: fix**, as one decision with C1. Either the plan admits a named exception list — two constants extracted to `giwri-domain` while their modules move up, dropping "nothing is split at the module level" — or D2's narrowed rule has to be restated so that it genuinely predicts `giwri-ritual` for a constant three crates use to version every record family, which I do not think it can. `defer` is not available: this is a crate-dependency edge the executor will create silently, and the phase-5 item "each manifest names only the crates it now imports from" will simply record it.

### C14 — D2's "even where a record repeats it" clause contradicts a normative rule that `record_members.rs` exists to hold — **major**

D2: "`giwri-grammar` holds what the authored files can say — their keys, their closed vocabularies, their schema versions — **even where a record repeats it**".

`record_members.rs` is precisely a record repeating authored keys, and the repository's normative position is the opposite of D2's:

- `crates/giwri-definition/src/record_members.rs:1-16` — the member names "are deliberately **not** imported from there … an authored-key rename — a `giwri_schema` change — must never silently alter recorded bytes"; the module's test pins the coincidence so a future divergence is deliberate.
- `docs/authored-surface-schema.md:9` — "Canonical *record member* names deliberately do not import from there: record layout is versioned separately from the authored surface … They have their own one home, `crates/giwri-definition/src/record_members.rs`".

D4 places `record_members` in `giwri-ritual`, which is where it belongs by its imports. But D2's clause, read as written and written into `docs/technical-spec.md` as the rule future placement questions are answered by, sends every recorded authored key to grammar — which is the one placement `authored-surface-schema.md` forbids. The rule the plan ships is a rule that, applied by the next author, recreates the coupling the repository already decided against.

**Recommendation: fix.** The clause needs its exception stated where the rule is stated: a record's own *member names* are record layout and are homed with the encoder that writes them, never imported from grammar, even when they spell the same word. `reject` is not available — the clause is going into the authoritative spec, and a rule that is wrong in a document is worse than one that is wrong in a plan.

### C15 — D7 puts a `giwri-domain` row in a rule whose documented rationale says that crate needs none, and checklist 6.5 preserves that rationale "intact" — **major**

D7 generalizes the checker to four crates, `giwri-domain` among them ("`giwri-domain` and `giwri-threshold` may name none"). Checklist 6.5: "§`giwri-threshold` names no GIWRI crate becomes §"Crate layering" with the D7 table, the threshold ban as its first row and **its existing rationale intact**".

The existing rationale contains this (`docs/engineering-rules.md:289-297`):

> The ban is scoped to `giwri-threshold` alone, deliberately. `giwri-domain` has a comparable property — no I/O at all — but that one is already enforced, by `scripts/portable-check.sh` compiling it for a foreign target … Whether any other crate should carry a dependency ban of its own is a later question and not this rule's; see `agent-plans/2026-09-09-anchored-walk-to-threshold.md` (decision D11) for the scoping decision as made.

`scripts/threshold-dependency-check.py:14-17` says the same thing in its docstring. So 6.5 is not executable as written: keeping that paragraph intact beside the D7 table leaves the document asserting both that the ban is scoped to one crate and that it covers four, and it leaves a citation to a prior plan's decision D11 that D7 supersedes. This is C2's shape on a different document — a settled scoping decision reversed without being cited.

**Recommendation: fix.** Either D7 cites D11 and states why the scoping decision no longer holds (the honest reason is available: D11 scoped the ban when there was one crate whose layering was worth naming, and this plan creates three whose layering is the deliverable), and 6.5 rewrites rather than preserves that paragraph; or D7 drops the `giwri-domain` row and enforces only the two new crates, leaving `portable-check.sh` as domain's existing enforcement. Either is defensible; silently contradicting the paragraph is not.

### C16 — the phase-7 grep's allowed remainder omits a `giwri-definition` mention that must survive, and names a path the grep does not scan — **minor**

Checklist 7.4: `grep -rn 'giwri.definition' crates scripts docs CLAUDE.md DEFERRED.md .github` → "only the `DEFERRED.md` entry above, the revision notes, and `agent-plans/`".

Two problems. First, `agent-plans/` is not one of the scanned paths, so it cannot appear in the remainder. Second, `docs/engineering-rules.md:799` reads "one command-field refusal in `giwri-definition`" inside the duplication rule's historical record ("At the adoption branch point (`7247f20`, 2026-09-07)"), a passage that also still names `giwri-core` and `giwri-exec` — the crates #94 renamed and deliberately left standing there, which is the precedent this plan cites for the whole exercise. That line must stay and will fail 7.4 as stated. `docs/engineering-rules.md` is also absent from checklist 6.6's list of docs to re-point, and 6.5 covers only its two named sections, so nothing else reaches it.

**Recommendation: fix** the remainder: name `docs/engineering-rules.md:799` as a historical record left unchanged, on #94's precedent, and drop `agent-plans/`.

### C17 — "and five more" over-counts the three-crate import blocks by one — **minor**

Checklist 5.1 names three three-crate sites "and five more", i.e. eight. Classifying every one of the 122 blocks' brace lists against `lib.rs:47-99` and the D4 table gives **seven**:

`giwri-cli/src/error_code.rs:14`, `giwri-engine/src/capture.rs:71`, `giwri-engine/src/input_resolution.rs:54`, `giwri-engine/src/runtime_realization.rs:70`, `giwri-engine/src/runtime_resolution.rs:87`, `giwri-engine/src/secret_resolution.rs:64`, `giwri-history/src/record_body.rs:41`.

The three named are correct — I read each one. The figure came from round 1, which said "8 of those name items from all three"; the 45 in the same sentence re-measures exactly.

**Recommendation: fix** — "and four more", or name all seven.

### C18 — `gather-population-record-encoding.md` is in two checklist items with opposite instructions, and D3's cited range misses the sentence that names the encoder's file — **minor**

Checklist 6.4 gives the document a dated revision note. Checklist 6.6 lists the same document among "every **other** doc that names `giwri-definition` … re-pointed by the D4 table, **prose unchanged**". Round 1's C2 asked for exactly this separation, and the fold added 6.4 without removing the document from 6.6's list.

The ranges are also slightly off. The `[Settled 2026-08-25]` paragraph is `:60-69`, not `:59-68`. More substantively, the file path that the move falsifies is at `:56`, in the `[Derived]` paragraph above the settled one: "The implemented encoder is `crates/giwri-definition/src/canonical_json.rs`". Neither `:59-68` nor `:664-670` contains it.

On the substance, the revision D3 proposes does leave the rest of that contract true: "one JCS encoder, ever" is `:60-63` and is untouched; the dedicated population-encoder crate survives and merely narrows from two dependencies to one; no digest domain, member order, or number rule is touched, so the freeze banner's "changing any frozen decision requires a new digest derivation context" is not engaged. The document's own 2026-08-29 boundary-Summon reconciliation note (`:21-31`) is the precedent for the form. No other document restates S2 or the encoder's home: `persistence-schema-freeze-requirements.md:148` names `giwri_definition::authority_envelope` (a path 6.6 re-points), `storage-validation-and-verification.md` and `architecture-freeze-synthesis.md` name no crate at all.

**Recommendation: fix** — remove the document from 6.6's list, correct the range to `:56-69`, and say the `[Derived]` sentence's path is re-pointed as part of 6.4.

### C19 — generalizing the checker to a table changes machinery that D7 and 6.1 do not mention — **minor**

`scripts/threshold-dependency-check.py` is written around one crate in ways a table cannot inherit:

- `:56-59` — `THRESHOLD_LABEL = "crates/giwri-threshold/Cargo.toml"`, "the label is fixed rather than derived from the path argument, which may be an absolute or repo-relative path depending on the caller's working directory". A table needs a per-row label, and the reason the label was fixed still applies to each row.
- `:146-149` — the diagnostic sentence is threshold-specific ("the operating-system boundary crate depends on no GIWRI crate, in any dependency table"), and the rule itself is deny-all-`giwri-`, not the per-crate allow-list D7 describes.
- `:123` — the usage line; `:14-17` — the "Scoped to `giwri-threshold` alone, deliberately" paragraph that D7 reverses (see C15); `scripts/rules-check.sh:73,89,94` — the call site, its two-argument shape and its crash message.

`scripts/rules-check.test.sh` pins only `"[dev-dependencies] names giwri-domain"` (`:402`), `"names giwri-domain"` (`:454`) and `"names giwri-definition"` (`:423`), so the diagnostic's crate-specific tail is free to change — but `giwri-threshold`'s row should keep its existing sentence, since that sentence is what tells a contributor which rule they hit.

Whether the table should also carry `giwri-store`, `giwri-history` and `giwri-engine` rows: four crates reads as the deliberate scope (the three the plan creates or renames, plus the one that already has the rule), and I would not widen it — but D7 does not say so, and after C15 the document will no longer say "a later question" either.

**Recommendation: fix** — D7 or 6.1 should name the per-row label and per-row message, say the threshold row keeps its wording verbatim, and state that four rows is the scope and why.

### C20 — adding `-p giwri-ritual` falsifies `portable-check.sh`'s own scoping comment, and no item updates it — **minor**

`scripts/portable-check.sh:10-14`: "Scoped to `giwri-sandbox`, and to its lib + bins (no `--all-targets`), on purpose: the helper binary is the SHI-F2 subject, and excluding the crate's TLS test dev-dependencies … keeps a C crypto library out of the cross check". Checklist 2.3 adds a second package and leaves the comment.

The addition is right — I confirmed the narrowing C8 reported: `giwri-sandbox`'s definition imports are `ViewPath`, `StreamName`, `Capability`, `BindingKind`, `containment`, all grammar-group, so `giwri-ritual` would otherwise leave the foreign-target check. Naming `giwri-ritual` is also sufficient for the whole tree: `giwri-ritual` → `giwri-grammar` → `giwri-domain`, so grammar needs no row of its own even if `giwri-sandbox` later stops importing it. The defect is only that the script will then say it is scoped to one crate while checking two.

**Recommendation: fix** — 2.3 should say the header comment is rewritten to state two subjects and why each is checked.

### C21 — review-process vocabulary above the `## Review history` cut — **minor**

Step 10 strips `## Review history` and reads what remains as a guided execution plan. Four phrases above the cut do not survive that strip:

- D4's last sentence: "Under **D2 as narrowed**, the module-level table is the partition" — a reader of the stripped plan has no narrowing event to refer to; D2 simply is what it is.
- D3: "Owner decision, 2026-09-17." — a record of who decided, which is history.
- D9: "as an input the capture slice's **own fold** consumes".
- "Does not implement": "slice 1 consumes this plan's names **through its own fold, on its own review line**".

The `**Date:**` line's "(revised the same day after round 1)" is precedented (`2026-09-01-duplication-gate.md:3`, `2026-09-05-authored-grammar-centralization.md:3`) and I do not raise it.

**Recommendation: fix** — drop "as narrowed", move the owner-decision attribution into the history section, and say in D9 and the non-goal that the other plan consumes this one as a prerequisite, without naming the mechanism.

---

## C1, reopened — the narrowed rule applied to every module

I applied "would exist if no file were ever authored" myself, module by module, rather than taking D4's table as its output.

**It yields D4 for 25 of the 27 modules, and for the three contested cases the fold answers.**

| case | rule's answer | plan's answer | agree |
| --- | --- | --- | --- |
| `SchemaVersion`, `DomainSchemas` (`document.rs`) | the authored surface's own version history; no authored file, no `giwri_schema` → grammar | grammar | yes |
| `ViewPath` (`scope.rs`) | grammar | grammar | yes |
| `LogicalPath`, `ContentDigest`, `RecordId` (domain today) | domain | domain (unmoved) | yes |
| `Name`, `AuthoredDuration`, `ByteLimit`, `SecretRequirement`, `RuntimeSource`, `FaultOverlay`, `CapturePattern`, `path_overlap` | authored spellings and the relations over them → grammar | grammar | yes |
| `CanonicalJson` (`canonical_json.rs`) | a general encoding of records, independent of any file → domain | domain | yes |
| `authority_envelope` | the envelope every authority-bearing record carries → domain | domain | yes |
| `capture_refinement`, `document_identity`, `document_normalization`, `elaborated_graph`, `graph`, `graph_error`, `runtime_identity`, `static_plan` | derived from a parsed Ritual → ritual | ritual | yes |
| `record_members` | ritual (the record of a Ritual document), but see C14 for the clause that says otherwise | ritual | table yes, clause no |
| **`ENGINE_RESERVED_CAPTURE_SEGMENTS` (`scope.rs:32`)** | **domain** (D2 says so itself) | **grammar**, by D4's row for `scope` | **no** |
| **`CANONICAL_RECORD_SCHEMA` (`document_normalization.rs:106`)** | **domain** (C13) | **ritual**, by D4's row | **no** |

`ViewPath` is genuinely authored, and I checked it the way the brief asks. `scope.rs:1-25` calls both types "the authored path scopes" and "the authored spelling, digested verbatim by the normalized document record". `ViewPath::new` is called from the parser at `crates/giwri-definition/src/reader.rs:113-116` (`ValueReader::view_path`, raising `DefinitionErrorKind::InvalidViewPath`). Every other production call is a read-back of an authored value from record bytes (`giwri-engine/src/exec_records.rs:129,985`) or the constant `ViewPath::root()` (`giwri-sandbox/src/spec.rs:817`); the rest are tests and fixtures. Grammar is right.

So the rule holds, with two exceptions — and the plan cannot state them, because D4 says "Every module of `giwri-definition` moves to exactly one place; nothing is split at the module level" and closes with "nothing needs splitting". For `ENGINE_RESERVED_CAPTURE_SEGMENTS` the plan contradicts itself in two adjacent decisions, and no checklist item moves the constant: phase 2 moves `canonical_json.rs` and `authority_envelope.rs` and nothing else, phase 3 `git mv`s the whole directory, phase 4 carves out the ten ritual modules. "Does not implement" then defers "the reserved-name constants … (slice 1's)", so within this plan nobody moves it and the duplication against `giwri-domain`'s own `.giwri` (`crates/giwri-domain/src/authority.rs:92-96`, `EnginePrivateRoot::giwri_state`) survives the split — which is the exact defect the Review history says prompted the plan.

The constant is genuinely double-natured, and the plan owes the decision either way: `scope.rs:30-32` calls it "Engine-private project directories that Capture never traverses and that configuration therefore may not mention" (a fact about the root), while `crates/giwri-engine/src/reserved_name_policy.rs:6-7` calls it "the one authored vocabulary of engine-reserved names". D2 picked the first reading; D4 was not updated to match.

**Recommendation: fix**, and this time as the structural choice round 1's C1 option (b) named. Drop "nothing is split at the module level", state the two extracted constants in D4 as named exceptions with their new homes and their re-exports, and give phase 2 the items that move them. Keeping the module-level constraint means D2 has to be rewritten so that it predicts grammar for `ENGINE_RESERVED_CAPTURE_SEGMENTS` and ritual for `CANONICAL_RECORD_SCHEMA`, which would make the rule describe the table rather than decide it — and the plan's claim under test is that placement is "decided by rule rather than by which crate happened to be nearest".

---

## What was verified and held

Checked against `e7b1ddb` (and therefore `1866f7e`); recorded so round 3 need not re-derive it.

**The corrected consumer figures are exact.** 122 `use giwri_definition` blocks outside the crate — 121 matching `^\s*use giwri_definition` plus `crates/giwri-engine/src/process_environment.rs:80`'s `pub use giwri_definition::secret_path_variable;` — distributed 29 `giwri-cli`, 70 `giwri-engine`, 12 `giwri-sandbox`, 7 `giwri-lore`, 4 `giwri-history`, exactly as `Consumes` states. 345 total mentions, so 223 qualified paths. 45 blocks span more than one destination crate. No block uses nested braces, so the classification is unambiguous.

**The three named three-crate sites are correct.** `giwri-engine/src/capture.rs:71` — `AuthorityEnvelopeError`, `CanonicalJson`, `authority_envelope`, `read_authority_envelope` (domain) / `Capture`, `CaptureSummon`, `CaptureWarning`, `ProjectConfig` (grammar) / `RefinementError`, `validate_refinement` (ritual). `giwri-history/src/record_body.rs:41` — `ASSURANCES`, `CanonicalJson`, `EnvelopeReader`, `authority_envelope`, `principal_ref_value`, `read_authority_envelope`, `read_principal_reference` (domain) / `SchemaVersion` (grammar) / `CANONICAL_RECORD_SCHEMA` (ritual). `giwri-cli/src/error_code.rs:14` — `CanonicalJsonError` / `CaptureWarningKind`, `DefinitionErrorKind` / `GraphErrorKind`, `NormalizationErrorKind`.

**Phases 3 and 4 follow D6's reversed direction consistently.** Phase 3 is titled "`giwri-definition` becomes `giwri-grammar`" and does the `git mv` of the directory; phase 4 is "`giwri-ritual` is carved out" and creates the new crate. `tests/` stays in phase 3, matching D4's row. `lib.rs` re-export items appear on both sides (3.3 grammar, 4.2 ritual). The workspace members entry is named in both (3.1 "workspace members entry … follow", 4.1 "gains the crate in dependency order"); the list is dependency-ordered today (`Cargo.toml:2-14`, `giwri-domain` first). `graph_structural.rs` travels with `graph.rs` (`graph.rs:9-10`, `#[path]`), which 4.1 states. No sentence anywhere still says the old direction.

**Phase ordering works.** Phase 2 moves the encoder out before phase 3 renames the directory, and the only in-crate users of `crate::canonical_json` / `crate::authority_envelope` are `document_identity.rs`, `document_normalization.rs`, `elaborated_graph.rs` and `authority_envelope.rs` itself — all ritual-group or moving, so phase 4.2's rewrite item covers every one. No grammar-group module imports the encoder.

**D3's revision leaves the rest of the encoding contract true.** See C18 for the ranges. The one-encoder law, the population-encoder crate, the digest domain and every byte rule survive; the freeze banner's new-derivation-context requirement is not engaged by a crate move.

**No other document restates S2 or the encoder's home.** `docs/persistence-schema-freeze-requirements.md`, `docs/storage-validation-and-verification.md` and `docs/architecture-freeze-synthesis.md` were read for it; the first names `giwri_definition::authority_envelope` at `:148` as a path, the other two name no crate.

**The complete `giwri-definition` mention set outside `crates/` and `agent-plans/` is:** `docs/engineering-rules.md:382,799`, `docs/storage-and-execution-view-semantics.md:580,581`, `docs/architecture-test-contract-assessment.md:257,362,367,508,602`, `docs/authored-surface-schema.md:9`, `docs/persistence-schema-freeze-requirements.md:148`, `docs/effect-authority-semantics.md:256`, `docs/gather-population-record-encoding.md:56,66,665,667`, `DEFERRED.md:492,494`, and `scripts/rules-check.sh:194,216,233,366,369` plus `scripts/rules-check.test.sh` (the authored-grammar-home fixtures at `:248-369` and the threshold fixture at `:416,423`). `.github/` and `CLAUDE.md` name it nowhere. Checklist 6.2–6.6 covers all of it except `docs/engineering-rules.md:799` (C16).

**The checker's generalization is mechanically possible.** `scripts/threshold-dependency-check.py` already resolves `{ workspace = true }` and member-level `package =` through the workspace manifest and walks target-gated tables, which is what the new rows need; only the label, the message and the allow-list are crate-specific (C19).

**Checklist shape.** 26 items across 7 phases, unchanged from round 1. Every item names a file or a command; phase 1 is the failing-checks step and phase 7 the validation step, as `CLAUDE.md` requires. No item references a round, a finding id, or another plan's state. The `DEFERRED.md` entry for `DefinitionError`/`DefinitionErrorKind` is item 6.7 and is properly a record of an available follow-up rather than an owed obligation — the non-goal and the Risks paragraph agree with it.

---

## Convergence assessment

| signal | reading |
| --- | --- |
| **Blocking findings per round** | 3 → 3 (C1 and C3 reopened, C13 new). A plateau after round 2 is the strongest non-convergence signal the process names. All three are one defect: D4's module-level constraint against D2's rule. |
| **New findings per round** | 12 → 9 (1 blocking, 2 major, 6 minor). Falling, and six of the nine are one-sentence corrections. |
| **Second-order share** | **7 of 9** (C13, C14, C16, C17, C18, C20, C21 all cite text the fold introduced). Well above the half the process calls the point at which the folds are themselves the defect source. C15 and C19 are first-order, on D7, which round 1 did not examine. |
| **Checklist item count** | 26 → 26. Stable. No split indicated. |
| **Premise failures** | None of round 1's premises was disproved by the fold, and the fold's re-measurements hold. Two round-1 figures were themselves slightly wrong and are now in the plan: the eight three-crate blocks (seven — C17) and "the six docs … are the complete set" (`docs/engineering-rules.md` is a seventh — C16). |
| **Findings per decision** | **D4 carries C1, C3 and C13**; D2 carries C1 and C14; D7 carries C15 and C19. Three against D4 is the threshold the process names for "question the decision". |
| **Unmeasured premises carried forward** | 0. Everything here is readable from the tree. No spike is warranted. |

**Recommendation: question the decision — specifically "nothing is split at the module level" — then one more round.**

The plan is closer than the count suggests. Eleven of twelve round-1 findings closed cleanly, the mechanical half is measured and correct, and D3's handling of the settled decision is now exactly what the process asks for. But the fold answered round 1's C1 by narrowing the rule so that it would fit the table, and the table is what keeps failing: two constants that the narrowed rule sends to `giwri-domain` are sitting in modules the table sends elsewhere, and the constraint that forbids extracting them is stated twice in D4 and defended nowhere. Round 1 offered that choice as option (b) and the fold took option (a); the second round is the evidence that (a) does not hold. Two extracted constants, named in D4 with their re-exports and given two checklist items in phase 2, would close C1, C3 and C13 together and would cost the plan one sentence of neatness.

The second-order share is the other thing to weigh: seven of nine new findings cite text written in the fold. That is the pattern "Between rounds" exists to counter, and the six minors are cheap precisely because the fold moved fast. A third round should be brief.

Not `freeze and execute`: three blocking findings remain, and C1/C13 are the kind that get executed into the tree and then cost a second workspace-wide diff to undo. Not `split the plan`: 26 items, stable, genuinely sequential. Not `spike first`: nothing is unmeasured.
