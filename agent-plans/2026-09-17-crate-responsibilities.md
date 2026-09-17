# Plan: three crates with one-sentence charters — domain, grammar, ritual

**Date:** 2026-09-17
**Status:** Not Started
**Scope:** `giwri-definition` holds three things that have nothing to do with each other: the parser and local validator for the two authored files, the elaboration of a parsed Ritual into a graph and a plan, and the canonical-JSON encoder that gives every record in the system its identity bytes. The crate's name says none of them, and the crate every other crate depends on for its identity bytes is a parser crate. This plan divides it by responsibility into two crates and moves the encoder down: **`giwri-domain`** (recorded nouns, their invariants, and the canonical bytes they are identified by), **`giwri-grammar`** (authored text, parsed and locally validated, and the reserved vocabulary), and **`giwri-ritual`** (what a Ritual means once parsed, and its identity). Every public item keeps its name and its behaviour; every test moves with its module; no record byte changes. The placement rule the split follows is written into `docs/technical-spec.md`, which today names no crate at all, and the dependency law between the crates is enforced by the checker the boundary crate already has.
**Consumes:** `crates/giwri-definition/src/` as it stands on `1866f7e` (27 top-level modules, 5 in `grammar/`, 354 `#[test]`s); its 6 dependent crates (`giwri-cli` 178 use lines, `giwri-engine` 137, `giwri-sandbox` 13, `giwri-lore` 11, `giwri-history` 6, plus itself); `scripts/rules-check.sh` (the authored-grammar-home rule at `:194-233`) and `scripts/rules-check.test.sh`; `scripts/threshold-dependency-check.py` and the `rules-check.sh` assertion that calls it; `docs/engineering-rules.md` §"The authored grammar has one home"; the #94 rename (`ad978ea`, 205 files) as the worked precedent for a workspace-wide crate rename.
**Unblocks:** `agent-plans/2026-09-17-capture-boundary-relation.md` (slice 1), whose two new modules land in the crates this plan creates rather than in `giwri-definition` — it is sequenced after this plan and its paths are re-derived once this lands; every later plan that has to decide where a type lives, which now has a rule to decide by.
**Does not implement:** any type rename (`DefinitionError`, `DefinitionErrorKind` keep their names and move with the parser; a later plan may rename them); any behaviour change; the reserved-name constants or their `rules-check.sh` rule (slice 1's); any change to `giwri-threshold`, `giwri-store`, `giwri-fault`, `giwri-protocol`; a facade crate or blanket `pub use` that would let a consumer keep importing everything from one name.

## The claim under test

> After this plan, each of the three crates has a charter a reader can state in one sentence, and where a new type belongs is decided by rule rather than by which crate happened to be nearest.

The rule is the whole content of the plan; the moves are its consequence.

## What is established, and how

Measured on `1866f7e`.

| Claim | Evidence |
|---|---|
| `giwri-definition` holds three unrelated responsibilities | Its 27 modules fall into three closed groups by their `crate::` imports (table under D4): parser/validator modules import only each other; elaboration modules import the parser group and the encoder; the encoder (`canonical_json.rs`, 1276 lines) imports nothing, and `authority_envelope.rs` imports only it and `giwri_domain` |
| The encoder is consumed as identity machinery by crates that are not parsers | `giwri_definition::CanonicalJson` is imported at 11 sites outside the crate: `giwri-engine/src/{runtime_resolution,terminal,input_conflict,runtime_realization,reuse_decision,git_provenance,stdio_fragment,record_encoding}.rs`, `giwri-history/src/record_body.rs` (whose doc calls it "the repository's single JCS encoder"); `AuthorityEnvelope*` at 2 sites in `giwri-history` |
| The encoder can move down without dragging anything | `grep -c 'use crate' canonical_json.rs` → 0; `authority_envelope.rs` imports `crate::canonical_json` and `giwri_domain` only; `record_members.rs` imports `document_normalization` and `elaborated_graph` and so stays with elaboration |
| The parser group depends on nothing in the elaboration group | Every `crate::` import in `authored_duration, byte_limit, document, error, fault_overlay, grammar/*, name, path_overlap, project, reader, ritual, runtime_source, scope, secret_requirement, worked_example` names a module in that same list (D4 table). `error.rs` is the widest, importing 9 siblings, all parser-side |
| The elaboration group depends on the parser group and the encoder, never the reverse | `capture_refinement, document_identity, document_normalization, elaborated_graph, graph, graph_error, graph_structural, record_members, runtime_identity, static_plan`: every import is a parser-group module, the encoder, or another elaboration module |
| `giwri-domain`'s charter already covers identity bytes | Its crate doc: "recorded domain nouns and the invariants that hold them true: identities, digests, content refs, logical paths, principals, authority, observations, time, tree, and record"; it holds `digest.rs`, `record.rs`, `tree.rs`, `content_ref.rs` |
| `docs/technical-spec.md` names no crate | `grep -n 'giwri-[a-z]*' docs/technical-spec.md` → nothing. The only statement of any crate's responsibility is its own `lib.rs` doc comment |
| A workspace-wide crate rename is a known, mechanical shape | #94 (`ad978ea`): 205 files, 977 insertions, 880 deletions; `scripts/rules-check.sh`, `rules-check.test.sh`, `require-git-floor.sh`, `pre-commit.test.sh` each touched once |
| The dependency law can be enforced with a tool that exists | `scripts/threshold-dependency-check.py` already parses a crate manifest, resolves workspace inheritance, and refuses named dependencies; it is scoped to one crate by a fixed label |
| One public name would collide across the split | `giwri_definition::Disposition` (`ritual.rs:922`, "the closed terminal disposition vocabulary") is imported at 15 sites in `giwri-engine`; slice 1 of the capture plan names its relation's answer `Disposition` too |
| The duplication ratchet keys on totals, not paths | `scripts/duplication-baseline.json` contains no crate path; moving files does not invalidate it |

## Decisions

**D1 — three crates, three charters.** The name of a crate is its responsibility, and the responsibility is one sentence:

| crate | charter | depends on |
|---|---|---|
| `giwri-domain` | The recorded nouns of GIWRI history, the invariants that hold them true, and the canonical bytes they are identified by. | nothing in the workspace |
| `giwri-grammar` | The two authored files as text: parsed one key at a time, rejected where the surface does not define them, and the reserved vocabulary those files may and may not name. | `giwri-domain` |
| `giwri-ritual` | What a parsed Ritual means: its elaborated graph, its static plan, its Capture boundary, and the identity of the documents that define it. | `giwri-grammar`, `giwri-domain` |

`giwri-definition` ceases to exist. Its name described a position between domain and engine, not a responsibility, which is why three responsibilities accreted under it.

**D2 — the placement rule.** A type that appears in a durable record belongs to `giwri-domain`, even when it is also authored; `giwri-grammar` owns the *parse* of it, never the type (`LogicalPath` is the worked case: authored in both files, present in every tree entry, and it stays in domain). A type that exists only to read or validate authored text belongs to `giwri-grammar`. A type derived from a parsed Ritual belongs to `giwri-ritual`. A string that two crates both state as a fact is defined in the lowest crate that states it and re-exported upward under the vocabulary of each crate that speaks it. This rule is recorded in `docs/technical-spec.md` beside the charters, so the next placement question is answered by reading rather than by review.

**D3 — the encoder goes down, not sideways.** `canonical_json.rs` and `authority_envelope.rs` move into `giwri-domain`. The JCS bytes are what a digest is computed over, and domain already holds the digest; a record's identity bytes are an invariant of the record, which is domain's charter verbatim. A fourth "encoding" crate was considered and rejected: it would have one consumer relationship (everything depends on it) identical to domain's, and a name for it — canon, encoding, identity — would either mean nothing or collide with what domain already means. `document_normalization.rs` and `document_identity.rs` do **not** move down: they normalize *Ritual documents* and depend on the parser, so they are Ritual identity and go to `giwri-ritual`.

**D4 — the module inventory.** Every module of `giwri-definition` moves to exactly one place; nothing is split at the module level.

| destination | modules |
|---|---|
| `giwri-domain` | `canonical_json`, `authority_envelope` |
| `giwri-grammar` | `authored_duration`, `byte_limit`, `document` (the schema table and the Ritual-document reader), `error`, `fault_overlay`, `grammar/` (renamed, see D5), `name`, `path_overlap`, `project`, `reader`, `ritual`, `runtime_source`, `scope`, `secret_requirement`, `worked_example`, and the crate's `tests/` directory |
| `giwri-ritual` | `capture_refinement`, `document_identity`, `document_normalization`, `elaborated_graph`, `graph`, `graph_error`, `graph_structural`, `record_members`, `runtime_identity`, `static_plan` |

The measured import graph (What is established) is what makes the table a partition: no grammar module imports a ritual module, and the two domain-bound modules import nothing above domain. The executor re-runs the import measurement before moving and treats any new cross-group import as a finding.

**D5 — the vocabulary family keeps its role and loses a tautology.** `crates/giwri-definition/src/grammar/` — the key-constant family the authored-grammar plan created, with `documents.rs`, `project_config.rs`, `ritual_document.rs`, `fault_overlay.rs`, and (after slice 1) `reserved.rs` — becomes `crates/giwri-grammar/src/vocabulary/`. `giwri_grammar::grammar::documents` would say the same word twice; `giwri_grammar::vocabulary::documents` says what the module is. The `rules-check.sh` authored-grammar-home rule follows: authored key literals are permitted under `crates/giwri-grammar/src/vocabulary/` and nowhere else in that crate. Its `rules-check.test.sh` fixtures re-point with it.

**D6 — mechanism: rename, then carve.** `giwri-definition` is renamed to `giwri-ritual` by `git mv` so the history of the elaboration modules is continuous, and `giwri-grammar` is carved out of it as a new crate. The encoder modules move to domain in the same change. Every consumer re-points its imports to the crate that owns the item; there is no facade and no blanket re-export from `giwri-ritual` of `giwri-grammar`'s items, because a facade would let the split be cosmetic and the import line is where a reader learns which responsibility they are touching. Public item names are unchanged: `giwri_definition::Name` becomes `giwri_grammar::Name`, `giwri_definition::CanonicalJson` becomes `giwri_domain::CanonicalJson`, `giwri_definition::ValidatedRitual` becomes `giwri_ritual::ValidatedRitual`. The 345 external `use` lines are a mechanical rewrite driven by the D4 table.

**D7 — the dependency law is enforced, not documented.** `scripts/threshold-dependency-check.py` generalizes to a table: for each of `giwri-domain`, `giwri-grammar`, `giwri-ritual`, `giwri-threshold`, the set of workspace crates its manifest may name, in any dependency table, resolved through workspace inheritance exactly as today. `giwri-domain` and `giwri-threshold` may name none; `giwri-grammar` may name `giwri-domain`; `giwri-ritual` may name `giwri-grammar` and `giwri-domain`. The threshold rule's fixtures keep passing; the new rows get their own. The script is renamed to say what it now is (`scripts/crate-dependency-check.py`), and `docs/engineering-rules.md`'s section on the boundary crate's ban becomes the general layering section with the threshold ban as its first row.

**D8 — no behaviour change, pinned by three counts.** The workspace `#[test]` count is unchanged (354 leave `giwri-definition`; the same 354 arrive across the three destinations); every existing canonical-bytes fixture in `giwri-history`, `giwri-engine`, and the moved `canonical_json` tests decodes and re-encodes to identical bytes; and `cargo test --workspace` passes with no test edited beyond its `use` lines. A move that needs a test rewritten is a finding.

**D9 — the name collision is resolved on the newer type.** `giwri_grammar::Disposition` is the terminal disposition vocabulary and keeps its name. The capture plan's relation answer is renamed `NodeDisposition` in slice 1 before it is written, so the two never share a namespace; that is an edit to the capture plan, recorded there, not here.

## Implementation checklist

### 1. The law, as failing checks

- [ ] `scripts/rules-check.test.sh`: fixtures for the generalized dependency check — a `giwri-grammar` manifest naming `giwri-ritual` fails; a `giwri-ritual` manifest naming `giwri-engine` fails; a `giwri-domain` manifest naming `giwri-grammar` fails; each naming only its permitted set passes; the existing threshold fixtures pass unchanged; a manifest for a crate not in the table is not checked
- [ ] `scripts/rules-check.test.sh`: the authored-grammar-home rule re-pointed — an authored key literal under `crates/giwri-grammar/src/vocabulary/` passes, one elsewhere under `crates/giwri-grammar/src/` fails, and the old `crates/giwri-definition/src/grammar/` fixtures are retired (the path no longer exists to exempt)
- [ ] re-run the module import measurement (`grep -oh 'crate::[a-z_]*'` per module) and record it in this plan's evidence table as the pre-move partition; any import crossing the D4 groups is a finding, not a thing to fix silently
- [ ] record the three counts D8 pins: workspace `#[test]` total, the list of canonical-bytes fixtures, and the per-crate test totals for `giwri-domain` (75) and `giwri-definition` (354)

### 2. The encoder goes down

- [ ] move `canonical_json.rs` and `authority_envelope.rs` into `crates/giwri-domain/src/`; `lib.rs` exports `CanonicalJson`, `CanonicalJsonError`, and the `AuthorityEnvelope*` items under their existing names; their tests move with them; `giwri-domain`'s crate doc gains "and the canonical bytes they are identified by"
- [ ] `giwri-domain` gains the `serde_json` dependency the encoder's *scanner* half needs (the manifest comment in `giwri-definition/Cargo.toml` about read-direction-only moves with it), and nothing else
- [ ] `scripts/portable-check.sh` still cross-compiles `giwri-domain` (the encoder is pure)

### 3. `giwri-grammar` is carved out

- [ ] create `crates/giwri-grammar` with `Cargo.toml` (depends on `giwri-domain`, `serde`, `serde_json` as the parser needs), `src/lib.rs` carrying the parser half of `giwri-definition`'s crate doc, and the D4 grammar modules moved by `git mv`; `crates/giwri-definition/tests/` moves here
- [ ] `src/grammar/` becomes `src/vocabulary/`; every `crate::grammar::` path inside the crate and every `giwri_definition::grammar::` path outside it follows
- [ ] `lib.rs` re-exports every public item of the moved modules under its existing name (the list is `giwri-definition/src/lib.rs:47-99` filtered by the D4 table)
- [ ] the workspace `Cargo.toml` members list gains the crate in dependency order

### 4. `giwri-definition` becomes `giwri-ritual`

- [ ] `git mv crates/giwri-definition crates/giwri-ritual`; package name, `lib.rs` doc (the elaboration half), and workspace members entry follow; `Cargo.toml` depends on `giwri-grammar` and `giwri-domain`
- [ ] the D4 ritual modules' `crate::` imports of moved modules become `giwri_grammar::` and `giwri_domain::` imports; `lib.rs` re-exports only what remains
- [ ] `worked_example.rs`'s `include_str!` path to `docs/authored-surface-schema.md` is re-derived from the new crate depth

### 5. Consumers re-point

- [ ] `giwri-cli`, `giwri-engine`, `giwri-sandbox`, `giwri-lore`, `giwri-history`: every `giwri_definition::` path rewritten to the owning crate per D4 (`grep -rn giwri_definition crates` → nothing when done); each manifest names only the crates it now imports from
- [ ] doc comments that name `giwri_definition::CanonicalJson` as "the repository's single JCS encoder" (`giwri-history/src/record_body.rs:12`, `giwri-engine/src/record_encoding.rs:5,30`) name `giwri_domain::CanonicalJson`

### 6. Scripts and documents

- [ ] `scripts/threshold-dependency-check.py` → `scripts/crate-dependency-check.py` with the D7 table; `scripts/rules-check.sh` calls it once for the table rather than once for one crate; phase-1 fixtures green
- [ ] `scripts/rules-check.sh` authored-grammar-home rule: paths per D5; the `is_production_file` and exemption cases that name `crates/giwri-definition/src/` re-pointed; phase-1 fixtures green
- [ ] `docs/technical-spec.md`: a "Crates" section with the D1 table and the D2 placement rule
- [ ] `docs/engineering-rules.md`: §"The authored grammar has one home" re-pointed to `giwri-grammar/src/vocabulary/`; §"`giwri-threshold` names no GIWRI crate" becomes §"Crate layering" with the D7 table, the threshold ban as its first row and its existing rationale intact
- [ ] every other doc that names `giwri-definition` (`authored-surface-schema.md`, `storage-and-execution-view-semantics.md`, `architecture-test-contract-assessment.md`, `effect-authority-semantics.md`, `persistence-schema-freeze-requirements.md`, `gather-population-record-encoding.md`) and the two `DEFERRED.md` lines: re-pointed by the D4 table, prose unchanged
- [ ] `agent-plans/2026-09-17-capture-boundary-relation.md` and its parent: `capture_disposition.rs` lands in `giwri-ritual`, `reserved.rs` in `giwri-grammar/src/vocabulary/`, the relation answer is `NodeDisposition` (D9); one revision note in each plan's `## Review history`

### 7. Validation

- [ ] the D8 counts: workspace `#[test]` total unchanged; `giwri-domain` + `giwri-grammar` + `giwri-ritual` tests = 75 + 354; every canonical-bytes fixture identical
- [ ] `scripts/check.sh` (rules, alias, duplication ratchet, fmt, pedantic clippy `-D warnings`, workspace tests, coverage gate: 100% function coverage, zero uncovered lines in the LCOV export, the documented ≥99% region threshold)
- [ ] `scripts/dylint.sh`, `scripts/portable-check.sh`, `scripts/complexity.sh`, `scripts/rules-check.test.sh`
- [ ] `grep -rn 'giwri.definition' crates scripts docs CLAUDE.md DEFERRED.md .github` → only this plan and the review round files
- [ ] `cargo clean` in the worktree after the gate

## Risks

**The move is wide and the diff is dull, which is where mistakes hide.** #94 touched 205 files. The defence is D4's partition, measured before and after, and D8's counts: a module that lands in the wrong crate fails to compile (the dependency law forbids the import it would need), and a test that goes missing changes a count.

**Coverage is exact.** A `pub use` that nothing outside the crate consumes is not itself a coverage miss, but a moved module whose only callers were in a module that moved elsewhere can leave a function reachable by no test in its new crate. The per-crate test totals in D8 exist to make that visible before the gate does.

**`DefinitionError` in a crate called grammar reads oddly.** Renaming it is a second wide diff over the same files and is deliberately not this plan's; the non-goal says so, and a one-line `DEFERRED.md` entry records that the rename is available once this has landed.

## Non-goals

No type renames. No behaviour change. No facade. No change to the reserved names (slice 1's) or to `giwri-threshold` (already correct). Not a scale-motivated change: `FUTURE_SCALING_CONCERNS.md` has no entry it touches.

## Review history

Written 2026-09-17 from a conversation about the difference in responsibility between `giwri-domain` and `giwri-definition`, prompted by slice 1 of the capture plan placing a shared constant in the wrong crate twice. No round yet.
