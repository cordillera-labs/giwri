# Plan review round 3 — `agent-plans/2026-09-17-crate-responsibilities.md`

**Plan:** `agent-plans/2026-09-17-crate-responsibilities.md` ("three crates with one-sentence charters — domain, grammar, ritual")
**Snapshot:** `ba4d852` ("docs(plan): fold crate-responsibilities round 2 — the two constants move, capture_refinement is grammar"), read in the worktree `/home/sonic/Projects/Alex/giwri-crates` on branch `plans/crate-responsibilities`. `ba4d852` is `main` at `1866f7e` plus this plan and its two round files, so every code citation below is a citation of `main`.
**Round:** 3. Prior rounds: `…-review-round-1.md` (C1–C12, Q1–Q3), `…-review-round-2.md` (C13–C21). The fold is `ba4d852` (28 insertions, 23 deletions, plan file only).
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (steps 1–11, "One round", "Between rounds", "Plan layout", "Convergence assessment")
**Verdict:** `findings` — **no blocking finding remains**; 19 resolved, 2 reopened (both major), 7 new (5 major, 2 minor), 1 new question.

The structural argument is over. Round 2's blocker — a rule that sent two constants to `giwri-domain` while the table sent their modules elsewhere, with no item moving either — is closed the way round 1's option (b) proposed: "nothing is split at the module level" is gone, D4's domain row names both extractions, and phase 2 has an item for each. `CANONICAL_RECORD_SCHEMA` in domain also removes the dependency edge C13 was about: I classified all four of `giwri-history`'s `giwri_definition` `use` sites and **none of them names a ritual-group item**, so after the split `giwri-history` does not depend on `giwri-ritual` at all.

What the fold did not do is re-derive the things its own two moves invalidated. Moving `capture_refinement` from ritual to grammar and `CANONICAL_RECORD_SCHEMA` from ritual to domain changes the crate charter D1 states, the classification of two of the three import blocks the checklist names by line, and the count beside them — and none of the three was updated. Five of this round's seven new findings are of exactly that shape, which is the third consecutive round in which the fold is the dominant defect source.

---

## Prior findings

| id | round 2 | round 3 | evidence |
| --- | --- | --- | --- |
| C1 | reopened (blocking) | **resolved** | D4's closing sentence is now "Modules move whole except for the two constants D2 names, each of which leaves its module for domain and is re-exported at its old path"; "nothing is split at the module level" survives only as the table's preamble, which the following sentence qualifies. D2 states both homes. Checklist 2.2 and 2.3 are the two moves. |
| C3 | reopened (blocking) | **resolved** | Checklist 2.3 extracts `ENGINE_RESERVED_CAPTURE_SEGMENTS` into `crates/giwri-domain/src/reserved.rs`, and D4's grammar row no longer silently keeps it. Mechanically sound: `scope.rs:32` is `pub const ENGINE_RESERVED_CAPTURE_SEGMENTS: [&str; 2]`, its sole in-crate use is `scope.rs:236`'s `for reserved in ENGINE_RESERVED_CAPTURE_SEGMENTS` (a by-value `IntoIterator` over a `Copy` array yielding `&'static str`, which `CapturePatternError::EngineReserved(&'static str)` at `:182` accepts), so reading it from `giwri_domain` compiles unchanged. See C23 for which crate the *outside* consumers name. |
| C13 | blocking | **resolved** | 2.2 extracts `CANONICAL_RECORD_SCHEMA` to domain. Verified there is no other definition-internal consumer to strand: the complete set is `document_normalization.rs:19` (doc link), `:106` (decl), `:280` (`schema_marker`), `:789` (test), and `record_members.rs:6`'s `[…](crate::CANONICAL_RECORD_SCHEMA)` — nothing in `document_identity.rs` or `elaborated_graph.rs`. Both survivors are in ritual, so ritual's re-export keeps `crate::CANONICAL_RECORD_SCHEMA` resolving. |
| C14 | major | **reopened** | The clause reversed direction and now over-shoots the other way. See below. |
| C15 | major | **resolved** | D7 now says `docs/engineering-rules.md:289-297` "is revised, not preserved", and 6.5 says "its `:289-297` scoping paragraph revised per D7 with a dated note". Read `:260-300` whole: the parts 6.5 keeps "intact as its first row" are the dumping-ground rationale (`:263-278`) and the resolution rule (`:280-287`), neither of which the D7 table contradicts. (The *reason* offered for the revision is thin — C27.) |
| C16 | minor | **resolved** | 7.4's remainder now reads "the `DEFERRED.md` entry above, the dated revision notes in the two revised docs, and the historical record at `docs/engineering-rules.md:799`"; `agent-plans/` is gone. 6.6 carries the `:799` clause with #94's precedent. Checked the one uncovered mention: `docs/engineering-rules.md:382` sits under the heading at `:380` ("## The authored grammar has one home"), which 6.5's first clause re-points. |
| C17 | minor | **reopened** | The count was corrected to seven and is now five, and two of the three sites named are no longer three-crate. See below. |
| C18 | minor | **resolved** | Re-read the document: `:56` is "The implemented encoder is `crates/giwri-definition/src/canonical_json.rs`", `:60-69` is the `[Settled 2026-08-25]` paragraph. 6.4 now re-points `:56` separately, ranges `:60-69`, and ends "This document is not in the 'prose unchanged' list below"; 6.6's list no longer contains it. |
| C19 | minor | **resolved** | D7 names the per-row label (citing the `:56-59` fixed-label reasoning), the per-row diagnostic, the threshold sentence verbatim, and the four-row scope with its reason; 6.1 adds the docstring paragraph, the usage line, the call site, its argument shape and its crash message. |
| C20 | minor | **resolved** | 2.5 now ends "with its scoping comment at `:10` rewritten to say why both are named". Confirmed the comment is at `scripts/portable-check.sh:10-14` and says "Scoped to `giwri-sandbox`". |
| C21 | minor | **resolved** | All four phrases are gone. I ran the step-10 strip: nothing above `## Review history` matches the §6 residue lexicon (`rN-fM`, `qN`, `[Rr]ound [0-9]+`, `round-[0-9]+`, `.review/`, the literal "Review history"), and no checklist item does. The surviving "slice 1 of the capture plan" mentions (`:8`, `:53`, `:75`, `:90`, `:138`) name a sibling plan's content, which the `Unblocks` line does legitimately; they carry no review-process mechanism. |
| Q1 | answered | held | D9 states the measured reason and no longer describes the other plan's fold. |
| Q2 | answered | held | "Does not implement" reads "any edit to another plan". |
| Q3 | open | **answered** | The constant does move down now (2.3), so "a re-export is how grammar speaks it" is available. C23 is about which consumers travel through that re-export, not whether it exists. |
| C2, C4–C12 | resolved | **hold** | Re-checked against the fold. C5's figures are untouched by it (122 / 45 / 223). C9's fixture clause, C11's `giwri-cli` row, C12's five `rules-check.sh` line numbers, C6's reversed D6 and corrected git claim, C7's `serde_json` promotion, C8/C20's portable-check row, C10's deleted item, C2's D3 citations and 6.4 — all still present and correct. C4's `use crate::…;` measurement survives, with the caveat in C26. |

### C14, reopened — the clause now says record member names are `giwri-domain`'s, and D4 sends them to `giwri-ritual` — **major**

Round 2's C14 was that D2's "even where a record repeats it" sent every recorded authored key to grammar, which `record_members.rs` forbids. The fold rewrote the clause, and the replacement over-corrects past the target:

> the record's own layout — **its member names** and `CANONICAL_RECORD_SCHEMA` — is the record's … The two are different things: the value's type is grammar, **the layout it sits in is domain**.

In a plan whose entire subject is which crate a thing lives in, and whose same sentence means *the crate* by "grammar", "is domain" reads as `giwri-domain`. But D4's ritual row contains `record_members`, and it has to: `crates/giwri-definition/src/record_members.rs:34` is `use crate::grammar::ritual_document::{capture_summon, ritual, summon};` — the test that "pins each pair as equal today" (`:10-12`). Under D7's own table `giwri-domain` "may name none", so a `record_members` in domain could not compile the test that is the module's whole point. The rule, applied literally to the one module it cites as its evidence, contradicts both the table and the dependency law two decisions later.

`CANONICAL_RECORD_SCHEMA` genuinely is domain's; the member names are not — they are `pub(crate)` constants read only by `document_normalization.rs:96` and `elaborated_graph.rs:100`, both ritual. The distinction the sentence wants is between the *authored surface* and *record layout*, which is a versioning boundary, not a crate boundary; `docs/authored-surface-schema.md:9` states it as "record layout is versioned separately from the authored surface", naming a file, not a crate.

**Recommendation: fix.** Say what the sentence actually needs to say — a record's member names are versioned by the record's own schema, never imported from grammar, and live with the encoder that writes them (`giwri-ritual` for the Ritual-document encoders; `giwri-domain` for the schema constant that versions them) — and check the result against `record_members`'s row in D4 before it goes into `docs/technical-spec.md`. `reject` is not available for the same reason round 2 gave: the clause is the deliverable.

### C17, reopened — "the seven three-crate ones" is now five, and two of the three sites named by line are two-crate — **major**

I classified each of round 2's seven against `lib.rs:47-99` and the **post-fold** D4 table:

| site | items → crates | crates |
| --- | --- | --- |
| `giwri-engine/src/capture.rs:71` | `AuthorityEnvelopeError`, `CanonicalJson`, `authority_envelope`, `read_authority_envelope` → domain; `Capture`, `CaptureWarning`, `ProjectConfig` (`project.rs`), `CaptureSummon` (`ritual.rs`), **`RefinementError`, `validate_refinement` (`capture_refinement.rs` — grammar since this fold)** → grammar | **2** |
| `giwri-history/src/record_body.rs:41` | `ASSURANCES`, `EnvelopeReader`, `authority_envelope`, `principal_ref_value`, `read_authority_envelope`, `read_principal_reference` (`authority_envelope.rs`), `CanonicalJson`, **`CANONICAL_RECORD_SCHEMA` (domain since this fold)** → domain; `SchemaVersion` (`document.rs`) → grammar | **2** |
| `giwri-cli/src/error_code.rs:14` | `CanonicalJsonError` → domain; `CaptureWarningKind`, `DefinitionErrorKind` → grammar; `GraphErrorKind`, `NormalizationErrorKind` → ritual | 3 |
| `giwri-engine/src/input_resolution.rs:54` | `CanonicalJson` → domain; `AccessMode` (`ritual.rs`), `Name`, `ViewPath` → grammar; `EdgeBinding`, `ValueSource` (`graph_structural.rs`) → ritual | 3 |
| `runtime_realization.rs:70`, `runtime_resolution.rs:87` | `CanonicalJson` → domain; `Name` → grammar; `EffectiveRuntime` (`runtime_identity.rs`) → ritual | 3 each |
| `secret_resolution.rs:64` | `CanonicalJson` → domain; `Name`, `SecretDelivery`, `SecretRequirement`, `ViewPath` → grammar; `EffectiveRuntime` → ritual | 3 |

Both moves this fold made can only *reduce* a block's crate count, so five is the whole set. Checklist 5.1 still reads "the seven three-crate ones first: `giwri-engine/src/capture.rs:71`, `giwri-history/src/record_body.rs:41`, `giwri-cli/src/error_code.rs:14`, and four more", and D6 still says "(7 name all three)". Two of the three worked examples the executor is told to do first are no longer in the class the item describes.

**Recommendation: fix** — five, and name all five (`error_code.rs:14`, `input_resolution.rs:54`, `runtime_realization.rs:70`, `runtime_resolution.rs:87`, `secret_resolution.rs:64`); correct D6's parenthesis. Whether 45 blocks still span more than one crate is unchanged by either move (both former three-crate sites remain two-crate), but the fold should re-derive it rather than inherit it.

---

## New findings

### C22 — `giwri-grammar`'s charter sentence no longer describes the crate D4 gives it — **major**

D1's charter is the plan's deliverable ("each of the three crates has a charter a reader can state in one sentence") and is copied into `docs/technical-spec.md` by 6.3:

> `giwri-grammar` | The two authored files as text: parsed one key at a time, rejected where the surface does not define them, and the reserved vocabulary those files may and may not name.

This fold moved `capture_refinement` into that crate, and `capture_refinement` is not text, not parsing, and not vocabulary. It is a relation and a validator over two already-parsed authored tables: `capture_refinement.rs:55-57` imports `path_overlap::{Containment, capture_containment}`, `project::Capture`, `scope::CapturePattern`, and `lib.rs:56` exports `RefinementError` and `validate_refinement`, whose one production caller is `giwri-engine/src/capture.rs:859`. D2 was updated for the move — "and the relations over the authored tables (`capture_refinement`, and the capture boundary relation slice 1 of the capture plan adds)" — and D1 was not.

The gap matters more than a wording slip because D9 now expects the *next* such relation to be added "beside `capture_refinement`" in the same crate, so the charter will keep being read as the placement authority for a class of module it does not mention.

**Recommendation: fix** — add the clause to D1's grammar row, in D2's words: "…and the relations that hold between those tables". Keeping the charter at one sentence is the constraint the plan set itself, and this fits inside it.

### C23 — the two extractions are described as invisible to consumers, and the visible route offered for one of them re-creates the dependency C13 removed — **major**

2.2 and 2.3 both promise the consumers see nothing:

- 2.2: "`document_normalization.rs` and `giwri-ritual`'s `lib.rs` re-export it at its current path **so history and engine compile unchanged**"
- 2.3: "`giwri-grammar`'s `lib.rs` re-exports it at its current path" / D4: "re-exported at its old path **so no consumer changes**"

No consumer of either constant compiles unchanged, because `giwri-definition` ceases to exist (D1). `crates/giwri-history/src/record_body.rs:41` and `crates/giwri-engine/src/record_encoding.rs:38` name `giwri_definition::{… CANONICAL_RECORD_SCHEMA …}`; `crates/giwri-engine/src/reserved_name_policy.rs:11` names `use giwri_definition::ENGINE_RESERVED_CAPTURE_SEGMENTS;` and spells the qualified path at `:82`, `:101`, `:104`, `:118`, with a doc link at `crates/giwri-engine/src/publish.rs:2389`. Every one of those lines changes; the only question is *to which crate*, and the plan answers it twice and differently. 5.1 says "rewritten to the owning crate" — `giwri_domain` for both. 2.2's re-export route says `giwri_ritual::CANONICAL_RECORD_SCHEMA`, which would give `giwri-history` a manifest dependency on `giwri-ritual` for that constant alone — precisely the edge C13 was raised about, and the phase-5 item "each manifest names only the crates it now imports from" would then record it as correct.

The re-exports are still right, for a reason the items do not state: they keep the *in-crate* paths and intra-doc links working — `document_normalization.rs:19`'s `[`CANONICAL_RECORD_SCHEMA`]`, `:280`'s `schema_marker`, `record_members.rs:6`'s `crate::CANONICAL_RECORD_SCHEMA`, `lib.rs:62` and `lib.rs:92`'s existing crate-root exports, and `scope.rs:236`.

**Recommendation: fix** — say that both constants are imported from `giwri_domain` by every consumer outside the crate that re-exports them, and that the re-exports exist so the in-crate paths and intra-doc links above keep resolving. Add, as the positive result worth pinning, that `giwri-history`'s manifest names `giwri-domain` and `giwri-grammar` only.

### C24 — phase 2's two new items instruct edits to `giwri-grammar` and `giwri-ritual`, which phases 3 and 4 create — **major**

Phase 2 runs before the rename (phase 3, "`giwri-definition` becomes `giwri-grammar`") and before the carve (phase 4, "`giwri-ritual` is carved out"). At phase 2 the only crates that exist are `giwri-domain` and `giwri-definition`. Yet 2.2 tells the executor to edit "`giwri-ritual`'s `lib.rs`" and 2.3 "`giwri-grammar`'s `lib.rs`", and 2.2 asserts a compile state ("so history and engine compile unchanged") that phase 2 cannot have, since 2.1 has just removed `CanonicalJson` from the crate every consumer imports it from.

2.1, 2.4 and 2.5 are ordered correctly — they name `giwri-domain`, `giwri-definition/Cargo.toml` and a script — so the defect is confined to the two items the fold added.

**Recommendation: fix.** Either phrase both items against the crate that exists at that point ("`giwri-definition`'s `lib.rs` re-exports it at its current path; the re-export travels with the parser half in phase 3, and phase 4 adds ritual's"), or move the `CANONICAL_RECORD_SCHEMA` extraction into phase 4 beside the module it leaves. The first is smaller and keeps both extractions in the phase whose title is "The encoder goes down". Either way, drop the compile claim or attach it to phase 5, which is where the tree can build again.

### C25 — 3.1's dependency list names the two crates only the departing encoder used, and omits the two the parser needs — **major**

3.1: "`Cargo.toml` depends on `giwri-domain`, `serde`, `serde_json` as the parser needs".

`crates/giwri-definition/Cargo.toml:11-21` declares `giwri-domain`, `serde`, `serde_json`, `toml`, `unicode-normalization`. Measured use across the crate's sources:

- `serde` and `serde_json` appear in exactly one file, `canonical_json.rs` (`:91`, `:98`, `:348`) — the module 2.1 moves to `giwri-domain`. The manifest comment at `:13-17` that 2.4 moves with it is about that same `serde_json` scanner.
- `toml` is the parser's own input format; `unicode_normalization` is used by `name.rs` and `secret_requirement.rs`, both grammar-group.

So `giwri-grammar`'s manifest should name `giwri-domain`, `toml` and `unicode-normalization`, and should *drop* `serde` and `serde_json`. 3.1 states the exact inverse. Because 3.1 is a `git mv` of the directory the manifest travels with, the practical outcome is two unused dependencies in the new crate — which D7's table does not catch (it only governs `giwri-` names) and which nothing else in the checklist would notice.

**Recommendation: fix** — correct the list, and say the two `serde` entries leave with the encoder. The same sentence is the natural place to resolve 4.1's "what the elaboration modules need", which is measurable and is not nothing: `document_normalization.rs` reaches `toml::` directly (as `reader.rs` and `document.rs` do), so `giwri-ritual` carries `toml` as well as `giwri-grammar` and `giwri-domain`, and nothing else.

### C26 — 1.3 tells the executor to treat the expected import direction as a finding — **minor**

1.3: "re-run the module import measurement as `use crate::…;` statements per module … **any `use` crossing the D4 groups is a finding**, not a thing to fix silently".

D4's actual invariant is directional — "no grammar module imports a ritual module, and the two domain-bound modules import nothing above domain". Crossings in the permitted direction are the normal case and are exactly what 4.2 rewrites: `document_identity.rs:25-31`, `document_normalization.rs:91-101`, `elaborated_graph.rs:90-101`, `graph.rs:17-19`, `graph_error.rs:9-11`, `graph_structural.rs:13-20`, `runtime_identity.rs:41-44`, `static_plan.rs:48-49` and `record_members.rs:34` all cross from ritual into grammar or domain. As written, phase 1 produces nine "findings" that are the design.

I ran the measurement myself on `1866f7e` and the directional invariant holds under the post-fold table: no module in the grammar group imports a ritual-group module (`path_overlap.rs:17`'s `ritual::BindingKind`, `document.rs:18`'s `ritual::Ritual` and `graph_error.rs:10`'s `ritual::{…}` are all `ritual.rs`, the authored-Ritual parser, which is grammar), and `scope.rs` and `canonical_json.rs` import nothing above domain.

**Recommendation: fix** — "any `use` from a grammar module into a ritual module, or from either constant's new home upward, is a finding".

### C27 — D7's stated reason for revising the scoping paragraph does not engage that paragraph's argument, and the sharper reason is measurable — **minor**

D7 revises `docs/engineering-rules.md:289-297` with "a dated note that the scoping decision recorded there was made before these crates had charters". The paragraph's argument is not about charters:

> `giwri-domain` has a comparable property — no I/O at all — but that one is **already enforced**, by `scripts/portable-check.sh` compiling it for a foreign target: a crate that does not touch the operating system fails to build for a target with no matching filesystem or process model the moment it depends on one that does.

That argument fails under the new layout for a reason the tree states plainly: `giwri-grammar` will itself be a pure crate — `grep -rn 'std::fs|std::io|std::process|std::net' crates/giwri-definition/src` returns nothing — so `giwri-domain` could take a dependency on `giwri-grammar` and the foreign-target check would stay green. The D7 `giwri-domain` row is therefore not a redundancy the charters merely made tidy; it covers a class `portable-check.sh` provably cannot see, which is the honest answer to "already enforced" and the one a reader of the revised section will need.

**Recommendation: fix** — state that reason in D7 (and, per 6.5's dated note, in the document), in place of or beside the charter one.

### C28 — the plan gives slice 1's reserved-name constants two different homes — **minor**

2.3 creates `crates/giwri-domain/src/reserved.rs` "(the array only; **slice 1 of the capture plan adds the named constants beside it**)" — i.e. in `giwri-domain`.

D5 describes the vocabulary family as "`documents.rs`, `project_config.rs`, `ritual_document.rs`, `fault_overlay.rs`, and **(after slice 1) `reserved.rs`**" and says it "becomes `crates/giwri-grammar/src/vocabulary/`" — i.e. slice 1's `reserved.rs` is in `giwri-grammar`.

Both sentences are about the same file from the same slice, and they name different crates. D5 is unchanged text; 2.3 is this fold's. The plan's own "Does not implement" says the reserved-name constants are slice 1's, so this is a decision the plan should either make once or not make at all — and it is the decision the Review history says the whole plan exists to stop being made twice.

**Recommendation: fix** — pick one and say it in both places. D2's own rule decides it: the engine-reserved names are "a fact about every project root whether or not a `giwri.toml` exists", so they are domain's and grammar re-exports them, which means D5 should drop `reserved.rs` from the vocabulary family and 2.3's parenthesis stands.

---

## Questions

**Q4 — the plan the `Unblocks` line names does not exist at this snapshot.** `agent-plans/2026-09-17-capture-boundary-relation.md` is absent from `ba4d852` (the only capture plans present are `2026-08-27-standalone-capture.md`, `2026-09-03-descriptor-anchored-walk-and-capture-refinement.md`, `2026-09-05-capture-allowlist-and-unmapped-paths.md`). Three sentences depend on it: `Unblocks`, D9's "the capture plan's slice 1 already does", and the fold's stated reason for moving `capture_refinement` ("slice 1's round 3 found that leaving it in ritual made `useless_narrowing` (grammar) unable to reach the relation it must call"). Round 2 answered Q1 by reading that plan at `19a3754`, outside the review snapshot, so the claims are checkable — but not here, and the `capture_refinement` move is now load-bearing for C22. Not a finding: the process's `Consumes`/`Unblocks` convention permits naming a plan on another line, and no claim about this tree rests on it. Worth confirming that the two plans agree on which crate holds the relation before either executes.

---

## What was verified and held

Checked against `ba4d852` (and therefore `1866f7e`); recorded so a fourth round need not re-derive it.

**The partition still closes after the `capture_refinement` move.** I re-ran the `use crate::…;` measurement across all 27 modules plus `grammar/*` and `ritual/tests.rs`. `capture_refinement.rs:55-57` imports `path_overlap`, `project`, `scope` — all grammar — and nothing else; `capture_refinement.rs:260-262` (its own test) imports only itself and two grammar modules. Nothing in the ritual group imports it: the only references outside the module are `lib.rs:24,56`, `giwri-engine/src/capture.rs:73,859`, and `giwri-cli/src/capture_command.rs:238`'s qualified `giwri_definition::RefinementError`. In the other direction, every grammar-group `use crate::` names a grammar-group module. D4's table is a partition as stated.

**Both constant extractions are mechanically sound.** `ENGINE_RESERVED_CAPTURE_SEGMENTS`: see C3. `CANONICAL_RECORD_SCHEMA` (`document_normalization.rs:106`, `pub const … : i32 = 1`): its old public path is the crate root (`lib.rs:62`), which is what `giwri-history/src/record_body.rs:42` and `giwri-engine/src/record_encoding.rs:38` import, so a ritual `lib.rs` re-export reproduces the *spelling* exactly (the block at `record_body.rs:41` names it on `:42`) — the crate segment is the only thing that changes (C23). `grammar/mod.rs:23` mentions it in backticks, not as a link, so the grammar side needs nothing.

**`record_members.rs`'s links survive the carve as 4.2 describes.** `:1-3` links `crate::document_normalization` and `crate::elaborated_graph` (both ritual, unaffected) and `crate::grammar` (the one 4.2 rewrites); `:6`'s `crate::CANONICAL_RECORD_SCHEMA` resolves through 2.2's ritual re-export. Its test's `use crate::grammar::ritual_document::{capture_summon, ritual, summon}` (`:34`) reaches items that are `pub` inside `pub mod` blocks of a `pub mod grammar` (`lib.rs:31`), so `giwri_grammar::vocabulary::ritual_document::…` is reachable from `giwri-ritual` after the split.

**D8's three counts are right.** `grep -rc '#\[test\]'` over `crates/giwri-definition/src` + `tests` gives **354**; over `crates/giwri-domain/src`, **75**.

**`docs/technical-spec.md` still names no crate** (`grep -n 'giwri-[a-z]'` → nothing), so 6.3 writes onto a blank surface as the evidence row claims.

**`docs/gather-population-record-encoding.md`'s ranges are now exact.** `:56` is the `[Derived]` encoder-path sentence; `:60-69` is the `[Settled 2026-08-25]` paragraph, whose "one JCS encoder, ever" occupies `:60-63` and is untouched by the move.

**D5's re-point covers both halves of the `rules-check.sh` rule.** The authored-key half is scoped by `definition_crate_source` (`:233-238`, `crates/giwri-definition/src/*.rs`), but the exemption at `:216` (`crates/giwri-definition/src/grammar/*`) and the manifest-name half (`any_crate_source`, over `crates/*/src/**`) both key on the same directory, so the `grammar/` → `vocabulary/` rename touches a workspace-wide rule, not only the one crate D5's sentence mentions. 6.2 enumerates the exact lines (`:194`, `:216`, `:233`, `:366`, `:369`), so the item is executable; only D5's summary sentence understates the scope.

**Checklist shape.** 28 items across 7 phases, +2 from round 2 — the two extractions, both accounted for. Every item names a file, a path, or a command. No item cites a round, a finding id, or another plan's execution state (2.3's and D2's "slice 1 of the capture plan" name a sibling plan's content, which C28 is about, not residue). Phase 1 is failing-checks-first and phase 7 is validation with `scripts/check.sh` and `cargo clean`, as `CLAUDE.md` requires. Ordering is right everywhere except the two items in C24.

---

## Convergence assessment

| signal | reading |
| --- | --- |
| **Blocking findings per round** | 3 → 3 → **0**. The plateau broke. C1, C3 and C13 closed together on one structural change, as round 2 predicted they would. |
| **New findings per round** | 12 → 9 → 7 (5 major, 2 minor). Falling, but not steeply, and the majors are no longer one defect wearing three hats — they are six independent local errors. |
| **Second-order share** | **5 of 7** (C22, C23, C24, C27, C28 cite text this fold wrote; C25 and C26 are first-order, on items untouched since round 1). With the two reopenings counted, 7 of 9. Third round running above half. |
| **Checklist item count** | 26 → 26 → **28**. Both new items are the fix round 2 asked for, not accretion. Stable; no split indicated. |
| **Premise failures** | 0. The fold disproved no round-2 premise, and every figure I re-measured that the fold did not touch still holds. Two figures the *fold* invalidated were not re-derived (C17, and D6's parenthesis). |
| **Findings per decision** | D2 carries C1, C14 (twice), C22-adjacent — three rounds of findings against one sentence. D4's phase-2 items carry C23 and C24. No decision is accreting *mechanism*, which is what the "question the decision" signal is for; D2 is accreting *precision*, and C14's second reversal says the sentence is being tuned rather than settled. |
| **Unmeasured premises carried forward** | 0. Everything here is readable from the tree; Q4's plan is readable from another branch. No spike is warranted. |

**Recommendation: fold once, with the fold's own invalidations re-derived mechanically, then one short round.**

The plan's argument is finished. Nothing left open is about what the three crates are for, where a module goes, or whether a decision is being reversed honestly — all of that closed this round, and the two constants D4 now extracts are the right two for the right reasons. What remains is seven pieces of local text that a fold can fix in an hour.

But the second-order share has now been 7/9, 7/9 and 5/7 across three rounds, and the cause is the same each time and is narrow: **this fold moves things and does not re-run the measurements those moves invalidate.** Moving `capture_refinement` changed the charter (C22) and two block classifications (C17); moving `CANONICAL_RECORD_SCHEMA` changed a third (C17) and the consumer story (C23); neither was re-derived. The counter is not another reviewer — it is three greps before the fold is written: reclassify the `use` blocks against the current table, re-read D1 and D5 against the current D4 rows, and check each new checklist item against the phase it sits in. C25 and C26 show the same discipline applied to the items nobody has re-read since round 1 would have found those too.

Not `freeze and execute`: five major findings, and three of them (C23, C24, C25) are instructions an executor would follow into a wrong tree — a manifest with the wrong dependencies, a re-export route that recreates the dependency edge the plan exists to remove, and two items naming crates that do not yet exist. Not `question the decision`: no decision is accreting mechanism; D2's sentence needs one more pass, not deletion. Not `split the plan`: 28 items, stable, sequential. Not `spike first`: nothing is unmeasured.
