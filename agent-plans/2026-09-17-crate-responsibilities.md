# Plan: three crates with one-sentence charters — domain, grammar, ritual

**Date:** 2026-09-17 (revised the same day after round 1)
**Status:** Not Started
**Scope:** `giwri-definition` holds three things that have nothing to do with each other: the parser and local validator for the two authored files, the elaboration of a parsed Ritual into a graph and a plan, and the canonical-JSON encoder that gives every record in the system its identity bytes. The crate's name says none of them, and the crate every other crate depends on for its identity bytes is a parser crate. This plan divides it by responsibility into two crates and moves the encoder down: **`giwri-domain`** (recorded nouns, their invariants, and the canonical bytes they are identified by), **`giwri-grammar`** (authored text, parsed and locally validated, and the reserved vocabulary), and **`giwri-ritual`** (what a Ritual means once parsed, and its identity). Every public item keeps its name and its behaviour; every test moves with its module; no record byte changes. The placement rule the split follows is written into `docs/technical-spec.md`, which today names no crate at all, and the dependency law between the crates is enforced by the checker the boundary crate already has. Moving the encoder into `giwri-domain` revises a decision `docs/gather-population-record-encoding.md` settled on 2026-08-25 against exactly that move; this plan proposes the revision explicitly (D3) rather than contradicting the document.
**Consumes:** `crates/giwri-definition/src/` as it stands on `1866f7e` (27 top-level modules, 5 in `grammar/`, 354 `#[test]`s); its 5 dependent crates (`giwri-history`, `giwri-lore`, `giwri-sandbox`, `giwri-cli`, `giwri-engine`: 122 `use giwri_definition` blocks — 29, 70, 12, 7, 4 by crate — of which 45 name items from more than one destination crate, plus 223 fully-qualified `giwri_definition::` paths in code bodies); `scripts/rules-check.sh` (the authored-grammar-home rule: comment `:194`, exemption `:216`, `definition_crate_source` `:233`, violation messages `:366,369`) and `scripts/rules-check.test.sh` (including the threshold fixture at `:410-424`, whose synthetic manifest names `giwri-definition`); `docs/gather-population-record-encoding.md` §"Encoding contract inherited from requirement 6" (`:59-68`) and S2 (`:664-670`), the settled decision D3 revises; `scripts/threshold-dependency-check.py` and the `rules-check.sh` assertion that calls it; `docs/engineering-rules.md` §"The authored grammar has one home"; the #94 rename (`ad978ea`, 205 files) as the worked precedent for a workspace-wide crate rename.
**Unblocks:** `agent-plans/2026-09-17-capture-boundary-relation.md` (slice 1), which names this plan as a prerequisite and whose two new modules land in the crates this plan creates rather than in `giwri-definition`; every later plan that has to decide where a type lives, which now has a rule to decide by.
**Does not implement:** any type rename (`DefinitionError`, `DefinitionErrorKind` keep their names and move with the parser; a later plan may rename them); any behaviour change; the reserved-name constants or their `rules-check.sh` rule (slice 1's); any change to `giwri-threshold`, `giwri-store`, `giwri-fault`, `giwri-protocol`; a facade crate or blanket `pub use` that would let a consumer keep importing everything from one name; any edit to another plan (slice 1 consumes this plan's names through its own fold, on its own review line).

## The claim under test

> After this plan, each of the three crates has a charter a reader can state in one sentence, and where a new type belongs is decided by rule rather than by which crate happened to be nearest.

The rule is the whole content of the plan; the moves are its consequence.

## What is established, and how

Measured on `1866f7e`.

| Claim | Evidence |
|---|---|
| `giwri-definition` holds three unrelated responsibilities | Its 27 modules fall into three closed groups by their `crate::` imports (table under D4): parser/validator modules import only each other; elaboration modules import the parser group and the encoder; the encoder (`canonical_json.rs`, 1276 lines) imports nothing, and `authority_envelope.rs` imports only it and `giwri_domain` |
| A settled decision placed the encoder's home | `docs/gather-population-record-encoding.md:59-68` and S2 `:664-670` (settled 2026-08-25): the population encoder gets its own crate "rather than moving `canonical_json.rs` into `giwri-domain`", for narrower responsibilities; the premise is that `giwri-definition` remains the encoder's home |
| The encoder is consumed as identity machinery by crates that are not parsers | `giwri_definition::CanonicalJson` is imported at 11 sites outside the crate: `giwri-engine/src/{runtime_resolution,terminal,input_conflict,runtime_realization,reuse_decision,git_provenance,stdio_fragment,record_encoding}.rs`, `giwri-history/src/record_body.rs` (whose doc calls it "the repository's single JCS encoder"); `AuthorityEnvelope*` at 2 sites in `giwri-history` |
| The encoder can move down without dragging anything | `grep -c 'use crate' canonical_json.rs` → 0; `authority_envelope.rs` imports `crate::canonical_json` and `giwri_domain` only; `record_members.rs` imports `document_normalization` and `elaborated_graph` and so stays with elaboration |
| The parser group depends on nothing in the elaboration group | Every `crate::` import in `authored_duration, byte_limit, document, error, fault_overlay, grammar/*, name, path_overlap, project, reader, ritual, runtime_source, scope, secret_requirement, worked_example` names a module in that same list (D4 table). `error.rs` is the widest, importing 4 siblings (`document`, `name`, `scope`, `secret_requirement`), all parser-side; the other `crate::` mentions in it are intra-doc links |
| The elaboration group depends on the parser group and the encoder, never the reverse | `capture_refinement, document_identity, document_normalization, elaborated_graph, graph, graph_error, graph_structural, record_members, runtime_identity, static_plan`: every import is a parser-group module, the encoder, or another elaboration module |
| `giwri-domain`'s charter already covers identity bytes | Its crate doc: "recorded domain nouns and the invariants that hold them true: identities, digests, content refs, logical paths, principals, authority, observations, time, tree, and record"; it holds `digest.rs`, `record.rs`, `tree.rs`, `content_ref.rs` |
| `docs/technical-spec.md` names no crate | `grep -n 'giwri-[a-z]*' docs/technical-spec.md` → nothing. The only statement of any crate's responsibility is its own `lib.rs` doc comment |
| A workspace-wide crate rename is a known, mechanical shape | #94 (`ad978ea`): 205 files, 977 insertions, 880 deletions; `scripts/rules-check.sh`, `rules-check.test.sh`, `require-git-floor.sh`, `pre-commit.test.sh` each touched once |
| The dependency law can be enforced with a tool that exists | `scripts/threshold-dependency-check.py` already parses a crate manifest, resolves workspace inheritance, and refuses named dependencies; it is scoped to one crate by a fixed label |
| One public name would be ambiguous in a consumer of both new crates | `giwri_definition::Disposition` (`ritual.rs:922`, "the closed terminal disposition vocabulary") is imported by 5 `use` lines in `giwri-engine` and spelled as a qualified path 13 times in `giwri-cli`; slice 1 of the capture plan names its relation's answer `Disposition` too, and `giwri-engine` will import both crates |
| Two grammar modules hold types that records store and decoders read back | `SchemaVersion` (`document.rs`) is decoded by `giwri-history/src/record_body.rs:927-932`; `ViewPath` (`scope.rs`) by `giwri-engine/src/exec_records.rs:97,129`; so are `Disposition`, `BindingKind`, `ReusePolicy`, `AmbiguousRetry` (`ritual.rs`) at `exec_records.rs:72`. Records store authored values; a rule that sent every recorded value to domain would empty grammar |
| Intra-doc links cross the groups where code does not | `grammar/mod.rs:20-27` links `crate::document_normalization`, `crate::elaborated_graph`, `crate::record_members`; `record_members.rs:1-3` links `crate::grammar`; these break under `-D warnings` once the crate boundary is between them |
| Grammar is the larger half | ≈12,722 lines (with `grammar/` 550, `src/ritual/tests.rs` 2879, `tests/` 321) against 8,084 ritual and 2,018 encoder |
| `giwri-domain` already declares `serde_json` | `crates/giwri-domain/Cargo.toml:25-26`, as a dev-dependency |
| `scripts/portable-check.sh` reaches definition only through `giwri-sandbox` | `:21` checks `-p giwri-sandbox`, whose definition imports are all grammar-group; after the split no ritual module is cross-compiled unless named |
| The duplication ratchet keys on totals, not paths | `scripts/duplication-baseline.json` contains no crate path; moving files does not invalidate it |

## Decisions

**D1 — three crates, three charters.** The name of a crate is its responsibility, and the responsibility is one sentence:

| crate | charter | depends on |
|---|---|---|
| `giwri-domain` | The recorded nouns of GIWRI history, the invariants that hold them true, and the canonical bytes they are identified by. | nothing in the workspace |
| `giwri-grammar` | The two authored files as text: parsed one key at a time, rejected where the surface does not define them, and the reserved vocabulary those files may and may not name. | `giwri-domain` |
| `giwri-ritual` | What a parsed Ritual means: its elaborated graph, its static plan, its Capture boundary, and the identity of the documents that define it. | `giwri-grammar`, `giwri-domain` |

`giwri-definition` ceases to exist. Its name described a position between domain and engine, not a responsibility, which is why three responsibilities accreted under it.

**D2 — the placement rule.** `giwri-domain` holds what is true of records regardless of what any authored file says: identity primitives, record structure, the bytes a record is identified by, and the facts about a project root the engine states on its own authority (`LogicalPath`, `ContentDigest`, `RecordId`, `EnginePrivateRoot`, the engine-reserved names). `giwri-grammar` holds what the authored files can say — their keys, their closed vocabularies, their schema versions — **even where a record repeats it**: a record that stores a `Disposition`, a `BindingKind`, or the `SchemaVersion` its digests were taken under is recording authored provenance, and the vocabulary it records is grammar's. `giwri-ritual` holds what is derived from a parsed Ritual. "Appears in a record" is therefore not the test; "would exist if no file were ever authored" is. Applied to the contested cases: `SchemaVersion` and `DomainSchemas` are the authored surface's own version history and stay in grammar, read back by history as provenance; `ViewPath` is the authored spelling of a path inside a Waking's view and stays in grammar; `ENGINE_RESERVED_CAPTURE_SEGMENTS` is a fact about every project root whether or not a `giwri.toml` exists and belongs in domain, with grammar re-exporting it as vocabulary the files must respect. A string that two crates both state as a fact is defined in the lowest crate that states it and re-exported upward. This rule and these four cases are recorded in `docs/technical-spec.md` beside the charters, so the next placement question is answered by reading rather than by review.

**D3 — the encoder goes down, not sideways, and the settled decision that said otherwise is revised.** `docs/gather-population-record-encoding.md` settled on 2026-08-25 (`:59-68`, S2 `:664-670`) that the population encoder would be its own crate "rather than moving `canonical_json.rs` into `giwri-domain`", to keep each existing crate's responsibility narrow. That decision's premise — that `giwri-definition` exists and is the encoder's home — is what this plan removes, so the decision is revised rather than contradicted: the document's two passages gain a dated revision note saying the encoder's home is `giwri-domain`, chartered for canonical bytes, and that the population-encoder crate depends on `giwri-domain` alone for both its digest domains and its encoder. The "one JCS encoder, ever" law in the same passage is untouched and is, if anything, easier to hold from the bottom crate. Owner decision, 2026-09-17. `canonical_json.rs` and `authority_envelope.rs` move into `giwri-domain`. The JCS bytes are what a digest is computed over, and domain already holds the digest; a record's identity bytes are an invariant of the record, which is domain's charter verbatim. A fourth "encoding" crate was considered and rejected: it would have one consumer relationship (everything depends on it) identical to domain's, and a name for it — canon, encoding, identity — would either mean nothing or collide with what domain already means. `document_normalization.rs` and `document_identity.rs` do **not** move down: they normalize *Ritual documents* and depend on the parser, so they are Ritual identity and go to `giwri-ritual`.

**D4 — the module inventory.** Every module of `giwri-definition` moves to exactly one place; nothing is split at the module level.

| destination | modules |
|---|---|
| `giwri-domain` | `canonical_json`, `authority_envelope` |
| `giwri-grammar` | `authored_duration`, `byte_limit`, `document` (the schema table and the Ritual-document reader), `error`, `fault_overlay`, `grammar/` (renamed, see D5), `name`, `path_overlap`, `project`, `reader`, `ritual`, `runtime_source`, `scope`, `secret_requirement`, `worked_example`, and the crate's `tests/` directory |
| `giwri-ritual` | `capture_refinement`, `document_identity`, `document_normalization`, `elaborated_graph`, `graph`, `graph_error`, `graph_structural`, `record_members`, `runtime_identity`, `static_plan` |

The measured import graph (What is established) is what makes the table a partition: counted as `use crate::…;` statements — not as `crate::` mentions, which include intra-doc links — no grammar module imports a ritual module, and the two domain-bound modules import nothing above domain. The executor re-runs that measurement before moving and treats any new cross-group `use` as a finding. Intra-doc links that cross (`grammar/mod.rs`, `record_members.rs`) are rewritten at the boundary, which is a checklist item, not a finding. Under D2 as narrowed, the module-level table is the partition; nothing needs splitting.

**D5 — the vocabulary family keeps its role and loses a tautology.** `crates/giwri-definition/src/grammar/` — the key-constant family the authored-grammar plan created, with `documents.rs`, `project_config.rs`, `ritual_document.rs`, `fault_overlay.rs`, and (after slice 1) `reserved.rs` — becomes `crates/giwri-grammar/src/vocabulary/`. `giwri_grammar::grammar::documents` would say the same word twice; `giwri_grammar::vocabulary::documents` says what the module is. The `rules-check.sh` authored-grammar-home rule follows: authored key literals are permitted under `crates/giwri-grammar/src/vocabulary/` and nowhere else in that crate. Its `rules-check.test.sh` fixtures re-point with it.

**D6 — mechanism: rename, then carve.** `giwri-definition` is renamed to `giwri-grammar` — the larger half by lines keeps the directory, its `Cargo.toml`, and its crate doc as edits rather than deletions — and `giwri-ritual` is carved out of it as a new crate. Git records no renames, so file-level history is recovered by content similarity in either direction and the choice costs nothing there. The encoder modules move to domain in the same change. Every consumer re-points its imports to the crate that owns the item; there is no facade and no blanket re-export from `giwri-ritual` of `giwri-grammar`'s items, because a facade would let the split be cosmetic and the import line is where a reader learns which responsibility they are touching. Public item names are unchanged: `giwri_definition::Name` becomes `giwri_grammar::Name`, `giwri_definition::CanonicalJson` becomes `giwri_domain::CanonicalJson`, `giwri_definition::ValidatedRitual` becomes `giwri_ritual::ValidatedRitual`. The consumer rewrite is driven by the D4 table but is not a `sed`: 122 `use` blocks, of which 45 name items from two or three destination crates and are split by hand, plus 223 fully-qualified paths.

**D7 — the dependency law is enforced, not documented.** `scripts/threshold-dependency-check.py` generalizes to a table: for each of `giwri-domain`, `giwri-grammar`, `giwri-ritual`, `giwri-threshold`, the set of workspace crates its manifest may name, in any dependency table, resolved through workspace inheritance exactly as today. `giwri-domain` and `giwri-threshold` may name none; `giwri-grammar` may name `giwri-domain`; `giwri-ritual` may name `giwri-grammar` and `giwri-domain`. The threshold rule's fixtures keep passing; the new rows get their own. The script is renamed to say what it now is (`scripts/crate-dependency-check.py`), and `docs/engineering-rules.md`'s section on the boundary crate's ban becomes the general layering section with the threshold ban as its first row.

**D8 — no behaviour change, pinned by three counts.** The workspace `#[test]` count is unchanged (354 leave `giwri-definition`; the same 354 arrive across the three destinations); every existing canonical-bytes fixture in `giwri-history`, `giwri-engine`, and the moved `canonical_json` tests decodes and re-encodes to identical bytes; and `cargo test --workspace` passes with no test edited beyond its `use` lines. A move that needs a test rewritten is a finding.

**D9 — the name collision is resolved on the newer type, by the plan that owns it.** `giwri_grammar::Disposition` is the terminal disposition vocabulary and keeps its name. After the split it and the capture relation's answer would live in different crates, but `giwri-engine` imports both crates and `giwri-cli` spells the terminal one 13 times, so a bare `Disposition` in either consumer would need qualifying to read. This plan therefore states, as an input the capture slice's own fold consumes, that the relation's answer should be `NodeDisposition`; it edits no other plan.

## Implementation checklist

### 1. The law, as failing checks

- [ ] `scripts/rules-check.test.sh`: fixtures for the generalized dependency check — a `giwri-grammar` manifest naming `giwri-ritual` fails; a `giwri-ritual` manifest naming `giwri-engine` fails; a `giwri-domain` manifest naming `giwri-grammar` fails; each naming only its permitted set passes; a manifest for a crate not in the table is not checked; the existing threshold fixtures keep their verdicts, with the one at `:410-424` re-pointed from `giwri-definition` to a crate that still exists and its `vocabulary` alias renamed so it does not share a name with the D5 module
- [ ] `scripts/rules-check.test.sh`: the authored-grammar-home rule re-pointed — an authored key literal under `crates/giwri-grammar/src/vocabulary/` passes, one elsewhere under `crates/giwri-grammar/src/` fails, and the old `crates/giwri-definition/src/grammar/` fixtures are retired (the path no longer exists to exempt)
- [ ] re-run the module import measurement as `use crate::…;` statements per module (multi-line brace lists included) and record it in this plan's evidence table as the pre-move partition; any `use` crossing the D4 groups is a finding, not a thing to fix silently; separately list the intra-doc links that cross (`grammar/mod.rs:12-16,20-27`, `record_members.rs:1-3`) for phase 3 and 4 to rewrite
- [ ] record the three counts D8 pins: workspace `#[test]` total, the list of canonical-bytes fixtures, and the per-crate test totals for `giwri-domain` (75) and `giwri-definition` (354)

### 2. The encoder goes down

- [ ] move `canonical_json.rs` and `authority_envelope.rs` into `crates/giwri-domain/src/`; `lib.rs` exports `CanonicalJson`, `CanonicalJsonError`, and the `AuthorityEnvelope*` items under their existing names; their tests move with them; `giwri-domain`'s crate doc gains "and the canonical bytes they are identified by"
- [ ] `giwri-domain` promotes `serde_json` from dev-dependency to dependency for the encoder's *scanner* half (the manifest comment in `giwri-definition/Cargo.toml` about read-direction-only moves with it), and gains nothing else
- [ ] `scripts/portable-check.sh` still cross-compiles `giwri-domain` (the encoder is pure), and names `-p giwri-ritual` beside `-p giwri-sandbox` so the elaboration half stays under the foreign-target check it reaches today only through sandbox's grammar imports

### 3. `giwri-definition` becomes `giwri-grammar`

- [ ] `git mv crates/giwri-definition crates/giwri-grammar`; package name, workspace members entry, and `lib.rs` doc (the parser half) follow; `Cargo.toml` depends on `giwri-domain`, `serde`, `serde_json` as the parser needs; `tests/` stays where it is; the D4 ritual modules and the two encoder modules leave in phases 2 and 4
- [ ] `src/grammar/` becomes `src/vocabulary/`; every `crate::grammar::` path inside the crate and every `giwri_definition::grammar::` path outside it follows; `vocabulary/mod.rs`'s doc (`grammar/mod.rs:12-16,20-27` today) rewrites its rule path and its links to the record vocabulary as `giwri_ritual::…` code spans, since intra-doc links cannot cross downward; the `worked_example.rs` fidelity test still passes at the unchanged `include_str!` depth
- [ ] `lib.rs` re-exports only the grammar items under their existing names (the list is `giwri-definition/src/lib.rs:47-99` filtered by the D4 table)

### 4. `giwri-ritual` is carved out

- [ ] create `crates/giwri-ritual` with `Cargo.toml` (depends on `giwri-grammar`, `giwri-domain`, and what the elaboration modules need), `src/lib.rs` carrying the elaboration half of the old crate doc, and the D4 ritual modules moved by `git mv` (`graph_structural.rs` travels with `graph.rs`, which `#[path]`-includes it); the workspace `Cargo.toml` members list gains the crate in dependency order
- [ ] the moved modules' `crate::` imports of grammar and encoder items become `giwri_grammar::` and `giwri_domain::` imports; `record_members.rs:1-3`'s link to `crate::grammar` becomes a `giwri_grammar::vocabulary` code span; `lib.rs` re-exports the ritual items under their existing names

### 5. Consumers re-point

- [ ] `giwri-cli`, `giwri-engine`, `giwri-sandbox`, `giwri-lore`, `giwri-history`: the 45 `use giwri_definition::{…}` blocks that name items from more than one destination crate are split by hand per the D4 table (the three-crate ones first: `giwri-engine/src/capture.rs:71`, `giwri-history/src/record_body.rs:41`, `giwri-cli/src/error_code.rs:14`, and five more); the remaining 77 blocks and the 223 qualified paths are rewritten to the owning crate; `grep -rn giwri_definition crates` → nothing when done; each manifest names only the crates it now imports from
- [ ] doc comments that name `giwri_definition::CanonicalJson` as "the repository's single JCS encoder" (`giwri-history/src/record_body.rs:12`, `giwri-engine/src/record_encoding.rs:5,30`) name `giwri_domain::CanonicalJson`

### 6. Scripts and documents

- [ ] `scripts/threshold-dependency-check.py` → `scripts/crate-dependency-check.py` with the D7 table; `scripts/rules-check.sh` calls it once for the table rather than once for one crate; phase-1 fixtures green
- [ ] `scripts/rules-check.sh` authored-grammar-home rule: the comment at `:194`, the exemption at `:216`, `definition_crate_source` at `:233` (renamed for the crate it now scans), and the two violation messages at `:366,369` that tell a contributor which path to import from — all re-pointed per D5; phase-1 fixtures green
- [ ] `docs/technical-spec.md`: a "Crates" section with the D1 table, the D2 placement rule, and its four worked cases
- [ ] `docs/gather-population-record-encoding.md`: the passage at `:59-68` and S2 at `:664-670` gain a dated revision note per D3 — the encoder's home is `giwri-domain`; the population-encoder crate depends on `giwri-domain` alone; the one-encoder law stands
- [ ] `docs/engineering-rules.md`: §"The authored grammar has one home" re-pointed to `giwri-grammar/src/vocabulary/`; §"`giwri-threshold` names no GIWRI crate" becomes §"Crate layering" with the D7 table, the threshold ban as its first row and its existing rationale intact
- [ ] every other doc that names `giwri-definition` (`authored-surface-schema.md`, `storage-and-execution-view-semantics.md`, `architecture-test-contract-assessment.md`, `effect-authority-semantics.md`, `persistence-schema-freeze-requirements.md`, `gather-population-record-encoding.md`) and the two `DEFERRED.md` lines: re-pointed by the D4 table, prose unchanged
- [ ] `DEFERRED.md`: one entry recording that `DefinitionError`/`DefinitionErrorKind` now live in `giwri-grammar` under their old names and that a rename is available once this plan has landed

### 7. Validation

- [ ] the D8 counts: workspace `#[test]` total unchanged; `giwri-domain` + `giwri-grammar` + `giwri-ritual` tests = 75 + 354; every canonical-bytes fixture identical
- [ ] `scripts/check.sh` (rules, alias, duplication ratchet, fmt, pedantic clippy `-D warnings`, workspace tests, coverage gate: 100% function coverage, zero uncovered lines in the LCOV export, the documented ≥99% region threshold)
- [ ] `scripts/dylint.sh`, `scripts/portable-check.sh`, `scripts/complexity.sh`, `scripts/rules-check.test.sh`
- [ ] `grep -rn 'giwri.definition' crates scripts docs CLAUDE.md DEFERRED.md .github` → only the `DEFERRED.md` entry above, the revision notes, and `agent-plans/`
- [ ] `cargo clean` in the worktree after the gate

## Risks

**The move is wide and the diff is dull, which is where mistakes hide.** #94 touched 205 files. The defence is D4's partition, measured before and after, and D8's counts: a module that lands in the wrong crate fails to compile (the dependency law forbids the import it would need), and a test that goes missing changes a count.

**Coverage is exact.** A `pub use` that nothing outside the crate consumes is not itself a coverage miss, but a moved module whose only callers were in a module that moved elsewhere can leave a function reachable by no test in its new crate. The per-crate test totals in D8 exist to make that visible before the gate does.

**`DefinitionError` in a crate called grammar reads oddly.** Renaming it is a second wide diff over the same files and is deliberately not this plan's; the non-goal says so, and a one-line `DEFERRED.md` entry records that the rename is available once this has landed.

## Non-goals

No type renames. No behaviour change. No facade. No change to the reserved names (slice 1's) or to `giwri-threshold` (already correct). Not a scale-motivated change: `FUTURE_SCALING_CONCERNS.md` has no entry it touches.

## Review history

Written 2026-09-17 from a conversation about the difference in responsibility between `giwri-domain` and `giwri-definition`, prompted by slice 1 of the capture plan placing a shared constant in the wrong crate twice.

**Round 1** (`agent-plans/2026-09-17-crate-responsibilities-review-round-1.md`, 2026-09-17, on `2457852`'s parent): 12 findings (3 blocking, 3 major, 6 minor), 3 questions; recommendation another round with D2 named. Fold, same day, every premise re-checked and held:

- C1 (D2 did not yield D4) — three options: narrow D2 to a rule that yields D4 without splitting modules; keep D2 and split `document.rs`/`scope.rs` to move the recorded types down; move both modules down whole. The first was taken: the test is "would exist if no file were ever authored", not "appears in a record", because records store authored values and the broad test would have emptied grammar (the reviewer's own observation about `ritual.rs`). The four contested cases are answered in D2 and go into the spec.
- C2 (settled decision uncited) — D3 now cites the two passages and proposes their revision explicitly; a doc item carries it. The alternative, a dedicated encoder crate honouring the settled decision, was put to the owner and declined: the encoder goes in domain (owner decision, 2026-09-17).
- C3 — the constants' home is domain; the vocabulary module re-exports. The item that edited the capture slice is removed (Q2: that slice folds on its own line and names this plan as a prerequisite). Q3: the grammar charter's second half is what grammar *speaks*, and a re-export is how it speaks it; the sentence stands.
- C4 — measurement restated as `use` statements; the crossing intra-doc links get items in phases 3 and 4. C5 — figures corrected and the 45 split blocks get an item. C6 — direction reversed, rationale corrected. C7, C8, C9, C10, C11, C12 — the figures, the `serde_json` promotion, the portable-check row, the threshold fixture, the deleted `worked_example` item, and the five `rules-check.sh` sites. Q1 — D9 kept as an input to slice 1, with the reason measured (`giwri-engine` imports both crates).
