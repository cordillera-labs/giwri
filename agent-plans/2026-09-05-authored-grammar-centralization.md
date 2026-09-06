# Plan: Centralize the authored-surface grammar

**Date:** 2026-09-05
**Status:** Not Started
**Scope:** One authoritative definition of every name an author can write in `giwri.toml` and a Ritual document — table names, key names, the schema key, the manifest file name — imported by every producer and consumer of that surface (parsers, the `giwri init` template, stanza emitters, error and help text), with a mechanical gate that keeps re-spellings from returning. Owner direction of 2026-09-06: "reserved set grammar should live in a central place and be imported everywhere it's used … if we haven't centralized ritual grammar or other defs we need to do that too." The reserved-name half is carried by the Capture allowlist plan; this plan carries the rest and gives both a shared home.
**Consumes:** `crates/giwri-definition/src/reader.rs` (`TableReader::optional/required(&'static str)` and the `claimed`-set `UnknownKey` refusal, which is what makes the key set mechanically checkable), the parsers `project.rs`, `ritual.rs`, `document.rs`, `fault_overlay.rs`, the existing single-definition constants `document.rs:25 SCHEMA_VERSION`, `name.rs:15/19 RESERVED_PRODUCER_NAME/RESERVED_PROJECT_SLOT`, and the `reserved.rs` module the Capture allowlist plan introduces (`agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md`, phase 2a).
**Unblocks:** an `init` template that cannot drift from the parser (it currently does: `# [rituals.build]` at `crates/giwri-cli/src/init_command.rs:70` for a table the parser reads as `[ritual.<alias>]`); one place to read when the authored surface changes under `docs/authored-surface-schema.md`; a shared home (`grammar/`) for the Capture plan's reserved names.
**Does not implement:** any change to what authors may write (no key added, renamed, or removed; `giwri_schema` unchanged); any change to canonical record member names or record layouts (see "Authored keys are not record members"); centralizing closed keyword vocabularies that are already single-definition on their enum (`Reuse::{as_str,from_keyword}` `ritual.rs:45/67`, `file`/`tree` `ritual.rs:623`, `secret_requirement.rs:225`); CLI subcommand names (`clap` owns those); rewriting the many test fixtures that spell authored documents as literals — fixtures *are* authored documents and stay as prose.

## Survey (verified against the tree, 2026-09-05)

Where the authored grammar is spelled today, outside tests:

| Name | Definitions today |
|---|---|
| `giwri.toml` (project manifest file name) | `project_resolution.rs:32 PROJECT_MARKER`; `init_command.rs:160` and the template (`:72–80`); `ritual_command.rs:166,173,704`; `document_loading.rs:316`; `cli_error.rs:117,126,379,389,448`; `lore_error.rs:116,274`; `project.rs:332` (the parse location label) |
| `ritual.toml` | example prose only: the `init` template (`init_command.rs:72,79,80`) and the shipped `examples/*/ritual.toml`; `document_loading.rs:304,316` are tests. There is no production default document name, so no constant is introduced for it |
| `giwri_schema` | `document.rs` (`read_schema_version`, reached from `document.rs:449` and `project.rs:334`); named in prose across `document.rs`, `project.rs`, and CLI error text |
| `giwri.toml` tables and keys — `project`, `name`, `capture`, `include`, `exclude`, `ritual`, `path`, `grimoire`, `default_bloodline` | `project.rs:41,272,274,277,335,336,340`; stanza emitter `ritual_command.rs:107` (`[ritual.{alias}]`, `path`, `grimoire`); `cli_error.rs:448` and `lore_error.rs:274` (`[ritual.<alias>]`); the `init` template (`init_command.rs:58–75`, with `[rituals.build]` wrong) |
| Ritual document top level — `ritual`, `fault_overlay`, `metadata` | `document.rs:451,452,456` |
| `[ritual]` keys (about forty: `summon`, `runtime`, `expansion`, `gather`, `command`, `timeout`, `slots`, `source`, `publish`, `capabilities`, `secrets`, `reuse`, `after`, `policy`, …) | `ritual.rs` (74 `optional`/`required` reads) — one spelling each, but as string literals at the read site, not as named constants |
| `[fault_overlay]` keys — `target`, `family`, `probability`, `root_seed`, `derivation`, `rule` | `fault_overlay.rs:38,50,51,91,92,95` |
| Reserved names `.giwri`, `.git`, `giwri.toml` | carried by the Capture allowlist plan (`reserved.rs`) |

Already single-definition and staying where they are unless this plan moves them into `grammar/` for discoverability: `SCHEMA_VERSION` (`document.rs:25`), `RESERVED_PRODUCER_NAME`/`RESERVED_PROJECT_SLOT` (`name.rs:15,19`).

## Decision record

1. **One module owns the authored grammar.** New `crates/giwri-definition/src/grammar/` with `mod.rs` and per-domain submodules: `grammar::documents` (`PROJECT_MANIFEST = "giwri.toml"`, `SCHEMA_KEY = "giwri_schema"`), `grammar::project` (every `giwri.toml` table and key, grouped by table: `project::TABLE`, `project::NAME`, `capture::TABLE`, `capture::INCLUDE`, `ritual_binding::TABLE`, `ritual_binding::PATH`, …), `grammar::ritual` (the Ritual document's top-level tables and every `[ritual]` construct key, grouped by construct: `summon::COMMAND`, `summon::TIMEOUT`, `runtime::CAPABILITIES`, …), `grammar::fault_overlay`. Every constant is `pub const … : &str` with a one-line doc naming the table it belongs to. The Capture allowlist plan's `reserved.rs` becomes `grammar::reserved`; whichever plan lands first creates `grammar/` and the other joins it (recorded as a cross-reference in both plans, not as a dependency).
2. **Parsers import, never spell.** Every `TableReader::optional(…)` / `required(…)` argument in non-test `giwri-definition` code is a `grammar::` path, never a string literal. Because `TableReader::finish` refuses unclaimed keys, "the parser accepts exactly the grammar" becomes testable: for each table, a document containing every declared key parses without `UnknownKey`, and a document containing one undeclared key is refused.
3. **Emitters and messages import too.** `ritual_command.rs:107`'s stanza, `cli_error.rs`/`lore_error.rs`'s `[ritual.<alias>]` and `giwri.toml` text, and `project_resolution.rs`'s marker are `format!`-ed from `grammar::` constants. `PROJECT_MARKER` and `ENGINE_ROOT`-style local duplicates are deleted, not aliased.
4. **The `init` template stays prose and is proven by parsing.** Assembling the template from forty placeholders would destroy its readability. Instead a test strips the comment markers from every commented stanza in `init_command.rs`'s template and parses the result as a `giwri.toml`; the current `[rituals.build]` fails that test today (`UnknownKey("rituals")`), which is the red step. The template's `[rituals.build]` → `[ritual.build]` fix moves here from the Capture plan's phase 2 (that item is left in place there marked as carried by this plan, so neither plan silently drops it).
5. **Authored keys are not record members.** `document_normalization.rs` (`:199,:203,:339,:375,:397,:403`) and `elaborated_graph.rs` (`:121,:149,:202,:224,:242`) spell `runtime`, `summon`, `include`, `command`, `timeout` as *canonical record member names*. Those records are frozen encodings under `docs/persistence-schema-freeze-requirements.md`; their member names coincide with authored keys today by design but are versioned separately — an authored-key rename (a `giwri_schema` change) must never silently alter record bytes. The encoders therefore do **not** import `grammar::`. A test asserts each mirrored pair is equal today so any future divergence is a deliberate, reviewed act. *Flagged for the owner:* this is the one place where "imported everywhere it's used" is deliberately not followed; the alternative (encoders import `grammar::`) couples record layout to authored spelling, which the freeze policy forbids.
6. **The gate is mechanical, and scoped to what a scan can decide.** `scripts/rules-check.sh` gains one rule: in non-test Rust under `crates/giwri-definition/src/`, outside `grammar/`, a call `.optional("` or `.required("` with a string-literal argument is an error (identifier arguments only). A literal scan for the forty key *names* is not attempted — `name`, `path`, `source` are ordinary words and a scan would either miss or drown. The manifest and schema-key literals (`giwri.toml`, `giwri_schema`) join the Capture plan's reserved-name literal scan (non-test Rust, outside `grammar/`), which is extended rather than duplicated.
7. **Docs are prose, checked by the worked example, not by constants.** `docs/authored-surface-schema.md` gains a short "where the grammar lives" note pointing at `grammar/`; no doc is generated from code. `worked_example.rs` already ties the documented example to the parser and is enough.

## Non-goals

- Changing any authored name. Nothing in this plan moves `giwri_schema`.
- Touching record member names or any canonical encoder (decision 5).
- Centralizing enum keyword vocabularies that already live on their type.
- Rewriting test fixtures that spell authored documents.
- Replacing `clap`'s command grammar.

## Implementation checklist

### 1. Tests first (red)

- [ ] `grammar/` module tests: every declared constant is a valid TOML bare key (or a file name for `documents`), no two constants in one table module share a spelling, and every table module declares exactly the keys its parser test below exercises
- [ ] `project.rs` tests: a `giwri.toml` spelling every `grammar::project` key (for `[project]`, `[capture]`, `[ritual.<alias>]`) parses; one undeclared key per table is refused with `UnknownKey`
- [ ] `ritual.rs` / `document.rs` / `fault_overlay.rs` tests: the same accept-all / refuse-one pair per construct table (`summon`, `runtime`, `expansion`, `gather`, `slots`, `publish`, `policy`, `fault_overlay`, `metadata`)
- [ ] `init_command.rs` test: strip `# ` from every commented stanza of the template, concatenate with the uncommented body, parse as `giwri.toml`; this fails today on `[rituals.build]`
- [ ] `ritual_command.rs` test: the emitted `[ritual.<alias>]` stanza round-trips through the `giwri.toml` parser and its keys are exactly `grammar::project::ritual_binding::{PATH,GRIMOIRE,DEFAULT_BLOODLINE}`
- [ ] `document_normalization.rs` / `elaborated_graph.rs` tests: each record member name that mirrors an authored key equals its `grammar::` constant today (decision 5), with the module-doc sentence stating that inequality is deliberate divergence, not a bug
- [ ] `scripts/rules-check.test.sh` fixtures: a non-test `giwri-definition` file calling `.optional("literal")` fails; the same call with an identifier passes; a `"giwri_schema"` literal outside `grammar/` fails
- [ ] a test that `project_resolution.rs` locates the manifest through `grammar::documents::PROJECT_MANIFEST` (delete-the-constant-and-it-fails is enough: the tests reference the constant, not a re-spelled literal)

### 2. The module

- [ ] add `crates/giwri-definition/src/grammar/{mod,documents,project,ritual,fault_overlay}.rs`; export `grammar` from `lib.rs`; if the Capture plan's `reserved.rs` has landed, move it to `grammar/reserved.rs` keeping every public name; if not, note in that plan that `reserved.rs` is created as `grammar/reserved.rs`
- [ ] move `SCHEMA_VERSION` to `grammar::documents` with a `pub use` at its old path (callers unchanged); leave `RESERVED_PRODUCER_NAME`/`RESERVED_PROJECT_SLOT` in `name.rs` with a `grammar::` re-export, since they are `Name` invariants rather than TOML keys
- [ ] `grammar/mod.rs` module doc: the authored surface is defined here and only here; record member names are not (decision 5, cross-referencing `docs/persistence-schema-freeze-requirements.md`)

### 3. Parsers import

- [ ] `project.rs`: every `optional`/`required` argument becomes a `grammar::project::` path; the `parse_document("giwri.toml", …)` location label becomes `grammar::documents::PROJECT_MANIFEST`
- [ ] `ritual.rs`: all 74 reads; `document.rs`: `ritual`, `fault_overlay`, `metadata`, and `read_schema_version` through `grammar::documents::SCHEMA_KEY`; `fault_overlay.rs`: six reads
- [ ] confirm `TableReader::optional/required` keep `&'static str` (constants satisfy it); no reader API change

### 4. Emitters, messages, resolution, template

- [ ] `ritual_command.rs:107` stanza and `:166,:173,:704` text from constants; `cli_error.rs` and `lore_error.rs` `[ritual.<alias>]` / `giwri.toml` text from constants (`giwri-lore` already depends on `giwri-definition`, `crates/giwri-lore/Cargo.toml:13`; no new edge)
- [ ] `project_resolution.rs`: delete `PROJECT_MARKER`, import; `init_command.rs:160`: import
- [ ] `init_command.rs` template: `# [rituals.build]` → `# [ritual.build]`; the template text otherwise stays prose (decision 4)

### 5. Gate and documentation

- [ ] `scripts/rules-check.sh`: the literal-argument rule for `.optional("`/`.required("` in non-test `giwri-definition` Rust outside `grammar/`; extend the reserved-name literal scan (if the Capture plan has landed) or add it (if not) to cover `giwri_schema`; tests from phase 1 go green
- [ ] `docs/authored-surface-schema.md`: "where the grammar lives" note; `docs/engineering-rules.md`: the two new rules-check rules stated in one sentence each

### 6. Validation

- [ ] `scripts/check.sh` in full: alias-check and rules-check self-tests, rules-check, duplication, `cargo fmt --check`, pedantic Clippy with warnings denied, the complete workspace test suite, `scripts/coverage.sh` (100% functions, zero uncovered lines, region threshold as documented); fix every failure before ticking
- [ ] `cargo clean` in the working tree after the gate
