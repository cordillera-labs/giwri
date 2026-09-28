# Plan review round 4 — `agent-plans/2026-09-17-crate-responsibilities.md`

**Plan:** `agent-plans/2026-09-17-crate-responsibilities.md` ("three crates with one-sentence charters — domain, grammar, ritual")
**Snapshot:** `f592b2c` ("docs(plan): fold crate-responsibilities round 3"), read in the worktree `/home/sonic/Projects/Alex/giwri-crates` on branch `plans/crate-responsibilities`. `f592b2c` is `main` at `1866f7e` plus this plan and its three round files, so every code citation below is a citation of `main`.
**Round:** 4. Prior rounds: `…-review-round-1.md` (C1–C12, Q1–Q3), `…-review-round-2.md` (C13–C21), `…-review-round-3.md` (C22–C28, Q4). The fold is `f592b2c` (17 insertions, 15 deletions, plan file only).
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (steps 1–11, "One round", "Between rounds", "Plan layout", "Convergence assessment")
**Verdict:** `findings` — **no blocking finding exists**; 6 of round 3's 7 resolved, 2 reopened (one major, one minor), 4 new (2 major, 2 minor).

Round 3 asked the fold to re-derive what its own moves had invalidated. It did, and the two hardest re-derivations came out right: I re-ran the consumer classification by script against the final D4 table and got **122 blocks, 44 multi-crate, 5 three-crate**, at exactly the five sites the plan now names. C14's layout sentence is also right this time, and checked against both `record_members.rs` and the record encoders in `giwri-history` and `giwri-engine`, which the earlier rounds never looked at.

What is left is smaller than any previous round and is of one kind: **the fold corrected a claim in one place and left the same claim standing in another.** The two extracted constants are now imported from `giwri_domain` by the sentence under D4's table and from `giwri-grammar` by the row above it (C23, reopened); the block counts are stated three times with three different numbers (C30); `serde` is still named as a dependency of a crate no longer containing the only file that uses it (C25, reopened). None of it is structural, and none of it would send an executor into a tree that compiles wrongly.

---

## Prior findings

| id | round 3 | round 4 | evidence |
| --- | --- | --- | --- |
| C14 | reopened (major) | **resolved** | D2 now reads "its member names belong to the encoder that writes the family (`record_members.rs`, which names the Ritual-document records' members and stays with those encoders in ritual) … the number that versions every layout is domain's". Checked against the module it cites: `record_members.rs:1-3` names its two encoders as `crate::document_normalization` and `crate::elaborated_graph`, both D4-ritual; `:18-22` are `pub(crate)`, so nothing outside the crate reads them; `:14-16` states the reason they are one home ("Both encoders read these names from here"). Checked against the other record families, which the earlier rounds did not: `giwri-history` has **no** member-name constants at all (`grep -rn 'const .*: &str = "' crates/giwri-history/src` → nothing) and spells its own family's members inline (`record_body.rs:300` `"schema".to_owned()`, `:442` `reader.integer("schema")`), as does `giwri-engine` (`exec_records.rs` has 70 `member("…")` literals, `record_encoding.rs` 12). "Member names belong to the encoder that writes the family" is therefore descriptive of the tree, not a new rule, and it no longer sends `record_members` anywhere D4's ritual row or D7's table forbids. |
| C17 | reopened (major) | **resolved** | I re-ran the classification myself rather than trusting the fold's script: every `use giwri_definition::…;` block (single-line and brace-list) in the five consumer crates, each item mapped to its destination through `giwri-definition/src/lib.rs:47-99` and the final D4 table (`capture_refinement` → grammar, both constants → domain). Result: **122** blocks, **44** naming more than one destination crate, **5** naming all three — `giwri-cli/src/error_code.rs:14`, `giwri-engine/src/{input_resolution.rs:54, runtime_resolution.rs:87, runtime_realization.rs:70, secret_resolution.rs:64}`. That is the list 5.1 now names, item for item. The classification is right; only its statement is not (C30). |
| C22 | major | **resolved** | D1's grammar row now reads "…; the relations between their tables that hold before any Ritual is elaborated (a Capture selection refining a grant); and the reserved vocabulary…". Checked the clause against the module it is about: `capture_refinement.rs:55-57` imports `path_overlap`, `project::Capture`, `scope::CapturePattern` only, and its public entry takes `&Capture` (parsed `giwri.toml`) and the `source`/`include`/`exclude` of a `CaptureSummon` (parsed Ritual document, `ritual.rs`) — `giwri-engine/src/capture.rs:859-864`. Both operands are parse outputs; nothing in the module reaches `ValidatedRitual`, an elaborated graph, or a plan. "Hold before any Ritual is elaborated" is exactly true of it, and the clause is one clause of one sentence, which keeps D1's own constraint. |
| C23 | major | **reopened** | Half fixed. `CANONICAL_RECORD_SCHEMA`'s route is now unambiguous and correct. `ENGINE_RESERVED_CAPTURE_SEGMENTS`'s is stated twice and differently, in the same decision. See below. |
| C24 | major | **resolved** | Phase 2 names no crate that does not exist at phase 2. 2.1 and its three clauses name `giwri-domain`; 2.2 names "domain's `lib.rs`", `document_normalization.rs`, `record_members.rs:6` and "the `giwri-definition` `lib.rs`"; 2.3 names `crates/giwri-domain/src/reserved.rs`, "domain's `lib.rs`", `scope.rs` and "the `giwri-definition` `lib.rs`"; 2.4 `giwri-definition/Cargo.toml`. `grep -n 'giwri-grammar\|giwri-ritual' ` over the phase-2 block returns only 2.3's "which phase 3 carries into `giwri-grammar` unchanged" (a forward reference, not an instruction) and 2.5's `-p giwri-ritual`, which is an edit to `scripts/portable-check.sh` text and not a crate edit — the script is not run until 7.3. The compile claim ("so history and engine compile unchanged") is gone. |
| C25 | major | **reopened** | The two the parser needs were added; `serde`, which the parser does not use, was not removed. See below. |
| C26 | minor | **resolved** | 1.3 now reads "any `use` from a grammar module into a ritual module, or from either encoder module into anything above domain, is a finding … (ritual importing grammar is the permitted direction and is what phase 4 rewrites)". The tripwire is now directional and the nine permitted crossings round 3 listed no longer trip it. "Either encoder module" is the right scope for a *pre-move* measurement: on this tree the two constants still sit in `scope.rs` and `document_normalization.rs`, which the grammar-into-ritual clause already covers. |
| C27 | minor | **resolved** | D7's dated note now gives the measurable reason: "`giwri-grammar` is itself pure — no `std::fs`, `std::io`, `std::process` or `std::net` anywhere in it — so domain depending on grammar would cross-compile cleanly and only a manifest check can refuse it". Verified: `grep -rn 'std::fs\|std::io\|std::process\|std::net' crates/giwri-definition/src crates/giwri-definition/tests` → **0** lines. The charter-based reason, which did not engage `:289-297`'s "already enforced" argument, is gone. |
| C28 | minor | **resolved** | D5 no longer places slice 1's `reserved.rs` in the vocabulary family: it reads "and any re-export module a later plan adds there", followed by "Constants whose home is domain are re-exported from here, never defined here". 2.3's parenthesis is now "a later plan may add named constants beside it", in `giwri-domain`. One home, stated once. |
| Q4 | open | **answered** | D9 now cites `agent-plans/2026-09-17-capture-boundary-relation.md` "(on its own branch)" and says what *this* plan requires of it ("should therefore not name its answer `Disposition`") rather than asserting what that plan already did. The `Unblocks` line may name a plan on another branch, which the process's convention permits. No claim about this tree rests on it. |
| C1, C3, C13, C15, C16, C18–C21 | resolved | **hold** | Re-checked the ones the fold touched. C1/C3: D4's closing sentence still qualifies the table's preamble, and 2.2/2.3 are still the two moves (their wording changed; their existence did not). C13: 2.2 puts `CANONICAL_RECORD_SCHEMA` in domain and `giwri-history` still names no ritual-group item, so the edge stays removed — and the fold makes that explicit in D4's row ("so history depends on ritual for nothing"). C16: 7.4's remainder text is unchanged, but see C31 for what it does not cover. C19/C15/C20/C21: untouched by this fold and still correct; I re-ran the step-10 strip (below). |
| C2, C4–C12 | resolved | **hold** | Untouched by this fold except C5's figures, which C30 is about. The 223 qualified paths still measure as 222 lines carrying `giwri_definition::` outside a `use` line, which is within the counting difference between lines and occurrences and is not worth an item. |

### C23, reopened — D4 gives `ENGINE_RESERVED_CAPTURE_SEGMENTS` two different consumer crates, one sentence apart — **major**

The fold settled the `CANONICAL_RECORD_SCHEMA` half exactly as C23 asked. The other half now disagrees with itself inside D4:

- the table row: "`ENGINE_RESERVED_CAPTURE_SEGMENTS` (from `scope.rs`, into a new `reserved.rs`, **re-exported by grammar so `reserved_name_policy.rs`'s import needs only the crate name changed**)" (`:61`);
- the sentence under the same table: "each of which leaves its module for domain; **consumers import them from `giwri_domain`**, exactly as they will import the encoder" (`:65`);
- checklist 5.1: the remaining blocks and qualified paths "are rewritten to **the owning crate**" (`:107`), which D4's own row makes `giwri-domain`.

The consumer in question is one file and six lines: `crates/giwri-engine/src/reserved_name_policy.rs:11` (`use giwri_definition::ENGINE_RESERVED_CAPTURE_SEGMENTS;`), `:82`, `:101`, `:104`, `:118` (qualified), and the doc link at `crates/giwri-engine/src/publish.rs:2389`. Every one changes; the plan says both `giwri_grammar` and `giwri_domain` and the executor has no tie-breaker. The row's stated reason does not discriminate either: `giwri_domain::ENGINE_RESERVED_CAPTURE_SEGMENTS` is *also* "only the crate name changed".

It matters beyond tidiness for the same reason C23 mattered the first time: 5.1's closing clause is "each manifest names only the crates it now imports from", so the choice is recorded in `giwri-engine/Cargo.toml` as if it were the decision, and D2's own rule — "defined in the lowest crate that states it and re-exported upward" — is the thing being read two ways. D5's new sentence ("Constants whose home is domain are re-exported from here") adds a third possible location for the re-export itself, since 2.3 routes it through `scope.rs` and `lib.rs` rather than through `vocabulary/`.

**Recommendation: fix**, and fix it the way the CRS half was fixed. `giwri-engine` imports the array from `giwri_domain`, because that is where D2 puts the fact and because engine is not reading it as authored vocabulary — `reserved_name_policy.rs:6` calls it "the one authored" name the engine refuses, and `publish.rs:2389` is about names on disk. The grammar re-export then exists for the reason C23 established for the other constant — keeping the in-crate path resolving — which for this one means `scope.rs:236`'s loop and `lib.rs:92`'s existing crate-root export, and the row should say that rather than naming an outside consumer. `reject` is available and defensible (grammar genuinely does state these names as vocabulary the files must respect), but it contradicts the sentence the fold just wrote under the table, so one of the two must go either way.

### C25, reopened — `serde` is still named as a dependency of `giwri-grammar`, and it leaves with the encoder — **minor**

3.1 now reads: "`Cargo.toml` depends on `giwri-domain`, `serde`, `toml`, `unicode-normalization` (what the parser uses on the `0.4.0` tree), and `serde_json` only if a grammar module still names it once the encoder has left (the executor greps)".

Two of the three corrections C25 asked for landed. The third did not, and it is measurable now rather than by a later grep: **`serde` and `serde_json` appear in exactly one file between them**, `canonical_json.rs` — `:31` `use serde::Deserialize as _;`, `:32` `use serde::de::{…}`, `:91`, `:98`, `:103`, `:121-147`, `:348`. `grep -ln serde` over `crates/giwri-definition/src/*.rs`, `src/grammar/*.rs` and `tests/*.rs` returns that one file. 2.1 moves it to `giwri-domain`. So after the split `giwri-grammar` uses neither, the conditional on `serde_json` resolves to "no", and `serde` is simply wrong.

The consequence is one unused dependency that nothing catches: `[workspace.lints.rust]` (root `Cargo.toml:128-133`) sets `unsafe_code`, `unexpected_cfgs` and nothing about unused crates, D7's table governs only `giwri-` names, and the manifest travels with the `git mv` so no one re-reads it.

**Recommendation: fix** — "`giwri-domain`, `toml`, `unicode-normalization`; both `serde` entries leave with the encoder in phase 2, with the read-direction comment 2.4 moves". That also lets 4.1's "what the elaboration modules need" keep the answer round 3 measured (`toml`, plus the two GIWRI crates).

---

## New findings

### C29 — 2.3's re-export cannot be kept "unchanged" if `scope.rs` reads the constant privately — **minor**

2.3: "`scope.rs` reads it from domain and the `giwri-definition` `lib.rs` **keeps its `pub use` of it, which phase 3 carries into `giwri-grammar` unchanged**".

`lib.rs:92` is `pub use scope::{CapturePattern, CapturePatternError, ENGINE_RESERVED_CAPTURE_SEGMENTS, ViewPath, ViewPathError};` — it re-exports the name *through `scope`*. Once `scope.rs:32`'s `pub const` is gone and `scope.rs` merely "reads it from domain", the name in `scope` is an import, and a private one unless written otherwise; re-exporting a private import is rejected (`error[E0365]: ' … ' is only public within the crate, and cannot be re-exported`). So the item as written does not compile: either `scope.rs` writes `pub use giwri_domain::ENGINE_RESERVED_CAPTURE_SEGMENTS;`, or `lib.rs` drops the name from the `scope` list and re-exports it from `giwri_domain` directly.

This is thirty seconds at the keyboard, but it is the one mechanical claim in phase 2 that is false, and the phrase "unchanged" is what stops the executor from looking.

**Recommendation: fix** — say which of the two, in the item. The first keeps `lib.rs:92` literally unchanged and is the smaller edit; the second puts the re-export where a reader looks for it. Either is consistent with C23's resolution, and the choice is coupled to C23's: if the outside consumer imports from `giwri_domain` (recommended above), the grammar re-export exists only for `scope.rs:236` and `lib.rs:92`'s existing surface, and the first option is the natural one.

### C30 — the consumer-block counts are stated three times with three different numbers — **major**

The fold re-measured, and then recorded the measurement in one of the three places the plan states it:

| where | what it says |
| --- | --- |
| `Consumes` (`:6`) | "about 120 `use giwri_definition` blocks, of which 44 name items from more than one destination crate under the D4 table as it stands" |
| D6 (`:69`) | "122 `use` blocks, of which 45 name items from two or three destination crates (5 name all three)" |
| 5.1 (`:107`) | "**the 45** `use giwri_definition::{…}` blocks that name items from more than one destination crate are split by hand … (re-classified against the final D4 table before starting — on the table as it stands, **44** blocks span crates and five span all three: …)" |

5.1 contradicts itself within one sentence. Measured on `1866f7e` by classifying every block's items through `lib.rs:47-99` and the final D4 table: **122 blocks; 44 multi-crate; 5 three-crate**. So D6's 122 is right and its 45 is wrong; `Consumes`'s 44 is right and its "about 120" is a precise number made vague; 5.1's parenthetical is right and its leading "45" is wrong.

The deleted per-crate breakdown deserves a note, because deleting it was half-justified: the old text read "`giwri-history`, `giwri-lore`, `giwri-sandbox`, `giwri-cli`, `giwri-engine`: 122 blocks — 29, 70, 12, 7, 4 by crate", and those five numbers are correct but listed in the **opposite** order to the crates beside them (measured: engine 70, cli 29, sandbox 12, lore 7, history 4). That is a reason to reorder it, not to replace a measured 122 with "about 120".

**Recommendation: fix** — one number in three places: 122 blocks, 44 of them multi-crate, 5 three-crate; restore the breakdown in the order the crate list names (4, 7, 12, 29, 70). D8's counts are pinned to the digit and these are the figures the executor's own first phase re-derives, so vagueness here is the one place in the plan that reads as if a count were an estimate.

### C31 — fifteen doc comments in the consumer crates name `giwri-definition`, no item re-points them, and 7.4's remainder says they are not there — **major**

7.4 is the plan's closing tripwire: "`grep -rn 'giwri.definition' crates scripts docs CLAUDE.md DEFERRED.md .github` → only the `DEFERRED.md` entry above, the dated revision notes in the two revised docs, and the historical record at `docs/engineering-rules.md:799`".

That pattern matches the hyphenated spelling too, and outside `crates/giwri-definition/` the hyphen appears on **20 lines**: 5 manifest lines (covered by 5.1's "each manifest names only the crates it now imports from") and **15 doc comments**, of which 5.2 names only three (`record_body.rs:12`, `record_encoding.rs:5,30`). The other twelve are ordinary prose that names the crate as an authority and each needs classifying by the same D4 table the imports do:

- → grammar: `giwri-cli/src/cli_error.rs:2` ("already rejects while parsing and validating"), `giwri-cli/src/init_command.rs:116`, `giwri-cli/src/awaken_command.rs:2235`, `giwri-engine/src/process_environment.rs:23,77,601` (`RuntimeDefinition::env`, the authored surface), `giwri-engine/src/projection.rs:36` and `view_assembly.rs:12` (`containment`, `equal_scope_join`, `refines` — `path_overlap`), `giwri-cli/tests/boundary_summon_execution.rs:13` (a path under the crate's `tests/`, which 3.1 keeps);
- → ritual: `giwri-engine/src/input_resolution.rs:37` ("already enforces statically"), `giwri-engine/src/terminal.rs:27`, `giwri-engine/src/lib.rs:173` ("pinned Runtime definition"), `giwri-engine/src/provider_neutrality_conformance.rs:522`;
- → domain: `giwri-engine/src/record_encoding.rs:480` ("the envelope's members and vocabularies"), `giwri-history/src/record_body.rs:775` ("beside the encoder").

Round 2's C16 and round 3 both read 7.4's remainder against `docs/` and neither looked inside `crates/`, so this is first-order and has survived three rounds. The failure mode is mild — 7.4 is the gate and it fails loudly — but it fails at the end of a 205-file change, after `scripts/check.sh` has already run, and the work it uncovers is a classification job, not a `sed`.

**Recommendation: fix** — give phase 5 an item beside 5.2 covering every prose mention of `giwri-definition` in the consumer crates, classified by D4 (the three encoder sentences 5.2 already names are the domain rows of that same item), and leave 7.4's remainder as it stands, which then becomes true.

### C32 — 2.2's "six sites" names the six lines that do *not* change — **minor**

2.2 ends: "the `giwri-definition` `lib.rs` re-export is removed (phase 5 re-points history's and engine's **six sites** to `giwri_domain`)".

Six is the count from the evidence table's row ("read by `giwri-history/src/record_body.rs:28,301,443` and `giwri-engine/src/record_encoding.rs:59,199,235`"), and those six are precisely the *unqualified* uses and one intra-doc link, which resolve through the import and need no edit. The lines that change are two: the brace lists at `record_body.rs:42` and `record_encoding.rs:38`. (The complete set of mentions outside the crate is nine — add `record_body.rs:449`, a format-string use, which also needs nothing.)

Phase 5 does cover the work: both lines sit in blocks 5.1 rewrites. So nothing is lost — `record_body.rs:41` is one of the 44 multi-crate blocks (round 3's table classifies it as domain + grammar) and `record_encoding.rs:36-39` is a single-crate block (`CANONICAL_RECORD_SCHEMA`, `CanonicalJson`, `CanonicalJsonError`, `EnvelopeReader` — all four domain) that 5.1's "the remaining blocks … rewritten to the owning crate" covers. But an executor who goes looking for six sites to edit finds two, and the discrepancy costs a re-derivation that this plan has now paid for three rounds running.

**Recommendation: fix** — "phase 5 re-points the two `use` blocks that name it (`giwri-history/src/record_body.rs:42`, `giwri-engine/src/record_encoding.rs:38`) to `giwri_domain`; the unqualified uses beneath them resolve through the import unchanged".

---

## Questions

None. Q1–Q3 were answered in rounds 2 and 3; Q4 is answered above.

---

## What was verified and held

Checked against `f592b2c` (and therefore `1866f7e`); recorded so a fifth round need not re-derive it.

**The consumer classification, measured independently.** 122 `use giwri_definition::…;` blocks outside the crate (`giwri-engine` 70, `giwri-cli` 29, `giwri-sandbox` 12, `giwri-lore` 7, `giwri-history` 4); 44 name items from more than one destination crate; 5 name all three, at the five paths 5.1 lists. One block resisted automatic classification — `giwri-cli/src/init_command.rs:214`, which names `grammar::project_config` leaves — and is single-crate (grammar) by inspection. The five three-crate sites' brace lists check out item by item against the final D4 table: each carries `CanonicalJson` or `CanonicalJsonError` (domain), at least one of `Name`/`ViewPath`/`AccessMode`/`SecretDelivery`/`DefinitionErrorKind`/`CaptureWarningKind` (grammar), and at least one of `EffectiveRuntime`/`EdgeBinding`/`ValueSource`/`GraphErrorKind`/`NormalizationErrorKind` (ritual).

**D2's layout sentence against the tree.** `record_members.rs:18-22` is five `pub(crate)` constants; its only readers are `document_normalization.rs:96` and `elaborated_graph.rs:100`, both ritual; its test (`:34`) reaches `crate::grammar::ritual_document::{capture_summon, ritual, summon}`, which 4.2 rewrites to `giwri_grammar::vocabulary::…`. `docs/authored-surface-schema.md:9` states the same separation in the same words the plan uses and names files, not crates, so 6.5's re-point of that line is a path change and nothing more.

**`capture_refinement` is a parse-stage relation.** `capture_refinement.rs:1-53` is the module doc; `:47-53` says in its own words what D1's new clause says ("It does not evaluate the boundary"). Its imports are three grammar modules; `lib.rs:56` exports `RefinementError` and `validate_refinement`; the production caller is `giwri-engine/src/capture.rs:859`, which passes `&config.capture` and a `&CaptureSummon`'s three fields — both parsed, neither elaborated.

**The two constants' in-crate surfaces.** `ENGINE_RESERVED_CAPTURE_SEGMENTS`: declared `scope.rs:32`, used `scope.rs:236`, re-exported `lib.rs:92`. `CANONICAL_RECORD_SCHEMA`: declared `document_normalization.rs:106`, doc-linked `:19`, used `:280` and `:789`, re-exported `lib.rs:62`, doc-linked `record_members.rs:6` as `crate::CANONICAL_RECORD_SCHEMA` (which 2.2 re-points) and mentioned in backticks at `grammar/mod.rs:23` (which needs nothing). 2.2 and 2.3 name every one of these except the `pub use` mechanics C29 is about.

**The document remainder.** Outside `crates/`, `giwri-definition` appears in `scripts/rules-check.sh`, `scripts/rules-check.test.sh` (6.1, 6.2), `docs/engineering-rules.md:382` (6.5's first clause) and `:799` (exempted), `docs/gather-population-record-encoding.md:56,66,665,667` — inside 6.4's `:56`, `:60-69` and `:664-670` ranges — `docs/authored-surface-schema.md:9`, `docs/storage-and-execution-view-semantics.md:580,581`, `docs/architecture-test-contract-assessment.md:257,362,367,508,602`, `docs/effect-authority-semantics.md:256`, `docs/persistence-schema-freeze-requirements.md:148` (all 6.6), and `DEFERRED.md:492,494` — exactly the "two `DEFERRED.md` lines" 6.6 names. `.github` carries none. The `docs/` half of 7.4's remainder is complete; the `crates/` half is C31.

**Grammar's purity, measured.** `grep -rn 'std::fs\|std::io\|std::process\|std::net' crates/giwri-definition/src crates/giwri-definition/tests` → 0 lines, which is D7's new revision reason verbatim.

**Step 10, the strip.** I removed everything from `## Review history` (`:140`) down and re-read the remainder. No finding id, round number, probe label, record path or "see Review history" appears above the cut; the §6 residue lexicon (`rN-fM`, `qN`, "round N", "round-N", `.review/`, the literal "Review history") matches nothing. The word "finding" appears three times (`:65`, `:73`, `:83`) in the executor's own sense — "a new cross-group `use` is a finding", "a move that needs a test rewritten is a finding" — which is an instruction to the executor about what to escalate, not a pointer into the history, and reads correctly with the history gone. The `Unblocks` line and D9 name a sibling plan, which the convention permits.

**Checklist shape.** 28 items across 7 phases, unchanged in count from round 3; the fold rewrote five items and added none. Every item names a file, a path, a command or a measurable count. Phase order is executable as written: phase 1 writes failing checks and records the three counts; phase 2 touches only `giwri-domain`, `giwri-definition` and two scripts (C24); phase 3 renames; phase 4 carves; phase 5 re-points consumers (the first phase after which the workspace builds again); phase 6 scripts and documents; phase 7 validates with `scripts/check.sh` and ends in `cargo clean`, as `CLAUDE.md` requires. No item depends on an artifact a later phase creates.

---

## Convergence assessment

| signal | reading |
| --- | --- |
| **Blocking findings per round** | 3 → 3 → 0 → **0**. Two consecutive rounds with no blocker. The owner's stated bar for execution is met. |
| **New findings per round** | 12 → 9 → 7 → **4** (2 major, 2 minor). Falling, and for the first time the fall is steep. With the two reopenings, 6 outstanding items against round 3's 9. |
| **Second-order share** | **3 of 4** (C29, C30, C32 cite text this fold wrote; C31 is first-order, on an item untouched since round 2). Counting the two reopenings, 5 of 6. Still above half — but the character has changed: these are not new defects introduced by fixes, they are the *same* fix applied in one place and not its duplicate. Every one is a one-line edit with the correct value already measured in this file. |
| **Checklist item count** | 26 → 26 → 28 → **28**. Stable across two rounds. No split indicated. |
| **Premise failures** | 0, for the fourth round running. The fold disproved no round-3 premise, and every figure I re-measured independently (122/44/5, the five sites, 354 tests, grammar's purity, the document remainder) matched what the plan or the prior round claimed, except the three C30 is about. |
| **Findings per decision** | D4 now carries C13, C23 (twice) and C30 — four findings against one table. But three of them are about the *same* row (the two extracted constants) and the fourth is a count; the table's content has not been contested since round 3. D2, which carried findings in three consecutive rounds, carried none this round. |
| **Unmeasured premises carried forward** | 0. Everything outstanding is readable from the tree and is measured above. No spike warranted. |

**Recommendation: one mechanical fold, then freeze and execute.**

Nothing outstanding is about what the three crates are for, where a module goes, which crate a consumer depends on in the dependency law, or whether a decision is being reversed honestly. The plan's argument closed in round 3 and stayed closed under a fourth reading: I independently re-derived the two measurements the fold was asked to re-derive and both are right, and I checked D2's layout rule against three record families rather than one and it holds.

What remains is six edits, and this file carries the correct value for every one: C23 (name `giwri_domain` in D4's reserved row, and say the grammar re-export serves `scope.rs:236` and `lib.rs:92`), C25 (drop `serde`), C29 (say which `pub use`), C30 (122 / 44 / 5, and the breakdown in order), C31 (an item for the twelve prose mentions, listed above by destination), C32 (two `use` blocks, not six sites). None of them is a decision; all six are the plan agreeing with a number or a sentence it already contains elsewhere.

A fifth round would therefore only confirm those six edits, which is a worse use of a reviewer than execution is: `scripts/check.sh`, the D8 counts and 7.4's own grep are a stricter reader of a 205-file mechanical change than another pass over the prose. Not `converged`, because two findings are reopened and four are new; not `another round`, because the reviewer has nothing left to find that the gate will not; not `question the decision`, `split the plan` or `spike first`, for the reasons round 3 gave and which still hold.
