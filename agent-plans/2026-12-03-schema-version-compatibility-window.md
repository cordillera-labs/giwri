# Plan: Schema-version compatibility window and version-independent fixtures

**Date:** 2026-12-03
**Status:** Not Started
**Scope:** Replace exact-equality acceptance of the authored `giwri_schema` with a **patch compatibility window**: a build at `0.6.P` accepts every declared `0.6.x` with `x ≤ P`. Each document is parsed, gated and normalized under its **declared** version: per-domain versions come from the declared version's row of the schema table, and an element added in a later patch is refused at its key when the document declares an earlier patch. `RitualRevision.normalization_schema` records the declared version, and `giwri ritual verify` accepts any recorded schema in the window and checks it as a derived claim. Separately, Rust test fixtures stop repeating the version literal. They spell it through one macro, converted by a script that can be rerun, with a rules-check guard and a one-time perturbation probe that proves which tests really depend on the version.
**Consumes:** `docs/authored-surface-schema.md` §"Schema versions" and §"Explicitly rejected"; `docs/definition-revision-store.md` ("Across a schema change", verify); `docs/workflow-definition-lineage.md` ("Lineage spans schema evolution"); `docs/persistence-schema-freeze-requirements.md` (encoding contract); `docs/causal-history-and-convergence-semantics.md` (derived claims are functions of content); `DEFERRED.md` "Cross-schema Ritual lineage and explicit schema migration".
**Unblocks:** Additive surface changes landing as patch bumps without editing every fixture. The first such change is the `name_service` follow-up (§7).
**Does not implement:** A migration command, acceptance across minors or majors, any rewrite of recorded history, a post-1.0 compatibility rule, or moving `name_service` to `0.6.1`. See §8.

## 1. Where things stand (measured on `origin/main` a0da95ef)

**Acceptance.** `giwri_grammar::document::read_schema_version` refuses every `giwri_schema` that is not textually equal to `SCHEMA_VERSION` (`"0.6.0"`, defined in `crates/giwri-grammar/src/vocabulary/documents.rs`). It always returns `CURRENT_SCHEMAS`, the newest row of `SCHEMA_TABLE`. Both authored files read the version through this one function: Ritual root documents (`ConsumerRitualDocument::parse`) and `giwri.toml` (`ProjectConfig::parse`). The fault overlay is a table inside the Ritual document and has no key of its own. `giwri_local_schema` (`crates/giwri-cli/src/local_config.rs`, `"0.1.0"`) is a separate, machine-local, never-recorded surface with its own equality check.

**What identities carry.** The normalized records carry the **mapped per-domain** versions (`ritual_schema` and `fault_overlay_schema` members, from `DomainSchemas`), never the authored constant. They also carry the record-layout marker `"schema": CANONICAL_RECORD_SCHEMA` (`1`) (`crates/giwri-ritual/src/document_normalization.rs`). No record carries the project domain version: `giwri.toml` is parsed but never normalized into a digested record. A `RitualRevision` records `normalization_schema`. Today that is `giwri_ritual::NORMALIZATION_SCHEMA`, which *is* `SCHEMA_VERSION`, the build constant (`crates/giwri-ritual/src/document_identity.rs:40`). `LoreStore::check_derived_identity` (`crates/giwri-lore/src/lore_store.rs:1070`) refuses any recorded schema `!= NORMALIZATION_SCHEMA` with `unsupported_normalization_schema` before it recomputes the digests.

**Places that report the build constant where they mean the document's version.** `validate_payload` (`crates/giwri-cli/src/validate_command.rs:28`) and `static_topology` (`crates/giwri-cli/src/graph_command.rs:359`) both report `SCHEMA_VERSION`. Under equality the two values coincide. Under a window they do not.

**Places where docs and code already disagree:**
- `definition-revision-store.md` promises a `status` `schema_change: { scion, working }` member. Nothing emits it (only `revision_tests.rs:243` asserts its absence).
- `workflow-definition-lineage.md` and `definition-revision-store.md` say verify reports an unsupported recorded schema with the code `unsupported_schema_version`. The code is `unsupported_normalization_schema` (`crates/giwri-lore/src/lore_error.rs:80`, pinned by tests).
- `authored-surface-schema.md` says a Ritual omitting `env` is "byte-identical" across the `0.2.1` row. That is not true of a document that re-declares `0.2.1`, because its `ritual_schema` member moves. The same doc says a working file on another schema than its Scion "is always at level 3 in the `ritual` domain". That is false whenever the two rows map the same Ritual-domain version: rows `0.4.0` and `0.5.0` moved only the project domain.

**Fixture literals.** `git grep -F 0.6.0` finds 716 occurrences in 139 tracked files. Classified by lexical context (measurement script described in §4.6):

| Where | Occurrences | Files | Disposition |
| --- | --- | --- | --- |
| Rust string literals beginning with `giwri_schema = "0.6.0"` — plain `"…"` (75 in expressions, 91 inside `concat!`) | 166 | ~60 | converted (`schema_line!`) |
| — raw `r#"…"#` in expressions (first line, sometimes after a leading `\n`) | 72 | 21 | converted |
| — first argument of `format!` (34 plain + 4 raw) | 38 | 27 | converted (named format argument) |
| — inside `concat!` that is itself `format!`'s format string | 10 | 6 | converted (splice into the `concat!`) |
| — byte string `b"…"` (`crates/giwri-engine/src/capture.rs:2805`) | 1 | 1 | flagged, hand-converted |
| Bare `"0.6.0"` in Rust: `assert_eq!` subjects, `"valid: schema 0.6.0"`, `.replace("0.6.0", "0.5.1")`, error-message tests, the constant itself | 23 | 13 | not converted by the script; the probe (§4.7) decides each one |
| Rust comments and doc comments (including `cli.rs` clap help "a 0.6.0 Ritual") | 8 | 5 | wording edited by hand where it states a policy |
| `crates/giwri-ritual/src/admission_conformance/reference_model_expectations.toml` — **generated** by `scripts/record-admission-expectations.sh` from `spikes/admission-model/src/record.rs:291` | 305 | 1 (+1 source) | stays literal (§4.6) |
| `crates/giwri-cli/tests/fixtures/*.toml` (`include_str!` sources of goldens) | 11 | 11 | stays literal |
| `crates/giwri-cli/src/graph_command/goldens/*.json` (`"giwri_schema": "0.6.0"`) | 7 | 7 | stays literal (golden output) |
| `examples/*/{giwri.toml,ritual.toml}`, `examples/README.md` | 13 | 13 | stays literal (shipped) |
| `docs/`, `agent-plans/`, `DEFERRED.md` | 58 | 18 | policy text edited in §5 Phase 7; history left alone |
| `scripts/desktop-screenshot.sh` (writes a demo document) | 1 | 1 | stays literal |
| `Cargo.lock`, `apps/giwri-desktop/src-tauri/Cargo.lock`, `pnpm-lock.yaml` (unrelated packages) | 5 | 3 | not ours |

Rust accounts for 317 occurrences in 86 files, and every one falls in a row above. The remaining 399 are TOML, JSON, Markdown, lock files and one shell script. Of the 86 Rust files, 61 are in `giwri-cli`.

**Why the window alone does not solve the fixture problem.** Under the window, a literal-`0.6.0` fixture stays valid for every `0.6.x` build. Patch bumps therefore stop touching fixtures with or without conversion. The edit storm returns at the next **minor** bump (`0.7.0`), and that is what the conversion removes. Afterwards a minor bump edits only version-subject tests, goldens, the 11 TOML fixtures, the examples, one spike line plus a regeneration, and the docs. That is roughly 40 files, not 139, and every remaining edit is one a reviewer has to look at anyway, because each of them pins an identity or documents a surface.

## 2. Semantics (owner-approved direction, made precise)

### 2.1 The window

- A version `v` is **admitted** by a build at `b` iff `v.major == b.major && v.minor == b.minor && v.patch ≤ b.patch` **and** `SCHEMA_TABLE` has a row for `v`. A table invariant (test T5) guarantees that the build's minor has a row for every patch `0..=P`, so the second condition is a safety net rather than policy. It also gives one refusal branch, not two.
- Anything else is the existing `unsupported_schema_version` refusal, located at the key: another minor, another major, a newer patch than the build, or a malformed spelling (which stays `malformed_schema_version`). The message names the window (`this build accepts 0.6.0`, or `0.6.0 through 0.6.P` once `P > 0`).
- The window resets at every minor bump. A build at `0.7.0` admits exactly `0.7.0`, and every `0.6.x` document is refused as it is today. Breaking changes behave exactly as they do now.
- The predicate is written as "same major and minor, patch not newer". That is the owner's pre-1.0 rule. After 1.0 it is still safe, because it never admits more than semver would, but it is not a decision about post-1.0 compatibility (§8).
- **One implementation.** The parser, `giwri ritual verify`, and the CLI refusal message all call one grammar function, for example `giwri_grammar::admitted_schemas(version) -> Option<DomainSchemas>`, backed by the build's `SchemaWindow`. No second statement of the rule may exist (CLAUDE.md, shared invariants).

### 2.2 Which version applies to what

| Domain | Where the version is declared | How the window applies | Identity consequence |
| --- | --- | --- | --- |
| `[ritual]` | the Ritual document's `giwri_schema` | admitted per §2.1; gated per §2.3 | record carries `row(declared).ritual` |
| `[fault_overlay]` | the same key (the overlay has no key of its own) | same | record carries `row(declared).fault_overlay` |
| `[metadata]` | the same key | unconstrained table, so no gates | no version member |
| `giwri.toml` | its own `giwri_schema` | admitted per §2.1, independently of any Ritual document; gated per §2.3 | none: no digested project record exists |
| `giwri.local.toml` (`giwri_local_schema`) | its own key | **unchanged**: exact equality on `0.1.0`; it is machine-local, never recorded, and not part of the authored surface | none |

`giwri.toml` and a Ritual document **may declare different admitted patches**. They are separate documents, and no record links their declared versions. This is not new freedom: they have never been required to agree, only both required to equal the one accepted value. The rule reserved for the multi-file definition layout (`authored-surface-schema.md`, "every file of one authored definition declares the same `giwri_schema`") is unchanged. It means the same **exact** version, not the same window, because one definition's domains must be normalized under one row.

### 2.3 Declared-version feature gating

- Every element a patch adds — a key of a closed table, a keyword spelling of a closed vocabulary, or any other value-grammar addition — records the patch that introduced it. A document whose declared version is older than that patch and that uses the element is refused with a new located error, `DefinitionErrorKind::RequiresSchemaVersion { required, declared }` (CLI code `requires_schema_version`), at the key or value. The message reads, for example: "`name_service` requires giwri_schema 0.6.1 or later; this document declares 0.6.0".
- The declared version therefore stays truthful about the surface a document uses. A `0.6.0`-declared document accepted by a `0.6.P` build is a document every `0.6.0` build also accepts. That is also what makes §2.4 hold.
- **Mechanism (structural, not by convention).** Every `ValueReader` and `TableReader` carries the document's declared version, and child readers inherit it. A reader cannot be built without one, so the declared version reaches every read site. The single gate is `ValueReader::require_surface(since) -> Result<()>`, and everything else calls it:
  - **Keys:** `TableReader::optional_since(key, since)` / `required_since`, where `since` comes from a typed vocabulary constant (`vocabulary::Added { key, since }`) listed in one `vocabulary::ADDITIONS` registry.
  - **Keyword values:** `Keyword` gains `fn since(&self) -> SchemaVersion`. Its default is the floor of the build's minor, so it is always admitted. `ValueReader::keyword()` calls the gate on every keyword read, which makes the gate part of every production parse rather than dead code.
  - **Other value grammar:** call `require_surface` directly at the read site.
- **Fragment entry points.** Each grammar type keeps its public `from_authored(value, location)`, used by cross-crate conformance tests to parse fragments that have no document. It parses at the **build's** version. Inside `giwri-grammar` production code, the existing internal re-wrapping calls (`X::from_authored(entry.value(), entry.location())` in `document.rs:574`, `consumer_control.rs:52/56/65`, `admission_predicate.rs:109/112`, `input_declaration.rs:233`) become `X::parse(&entry)`, so the declared version propagates. A new `rules-check.sh` rule forbids `::from_authored(` calls in the grammar crate's production region; definitions and tests are exempt.
- **Forgetting to gate is caught.** A vocabulary test holds the surface to a **floor snapshot**: the closed-table key sets (`CLOSED_TABLES`) and the `Keyword` spellings as of the minor's `.0`. Any key or keyword spelling that is not in the floor must appear in `ADDITIONS` (keys) or report a `since` newer than the floor (keywords). Otherwise the test fails with an instruction to gate it. The snapshot is a checked-in text file, regenerated only at a minor bump under `GIWRI_BLESS_GOLDENS=1`, following the existing convention (`crates/giwri-cli/tests/feature_loop_overlay.rs:192`). Value-grammar additions that are neither keys nor `Keyword`s are not covered by the snapshot. The policy text says such an addition must call `require_surface` and must have a refusal test at the preceding patch.
- `0.6.0` has no gated elements. `ADDITIONS` starts empty, and `optional_since` has no production caller until the first gated key. It carries `#[cfg_attr(not(test), expect(dead_code, reason = "first caller is the first patch-added key; see §7"))]`, which the `name_service` follow-up removes. Its behaviour is fully tested now (T12).

### 2.4 Identity: the document's own version, never the build's

Every derived identity claim is a function of the document's bytes, not of the build that computed it.

1. **The normalized records** (`normalized-definition`, `normalized-fault-overlay`) carry `row(declared)`'s per-domain versions. They do not carry the build's row (`CURRENT_SCHEMAS`) or the authored constant. `read_schema_version` returns `(declared, row(declared))`.
2. **`RitualRevision.normalization_schema` records the declared `giwri_schema`.** `DocumentIdentity` stores it, and `normalization_schema()` returns that `SchemaVersion` instead of a build-wide `&'static str`. `NORMALIZATION_SCHEMA` is removed. Its only readers were the lore check and tests, which switch to the window function (§2.1). Every revision recorded so far says `0.6.0` and its text declares `0.6.0`, so all existing history already satisfies the new law.
3. **Byte-stability across builds.** A `0.6.0`-declared document normalizes to the same bytes under every `0.6.P` build because:
   - (a) row `0.6.0` is frozen, as rows are append-only already;
   - (b) by §2.3 the document cannot contain any later addition;
   - (c) the record omits absent elements, as the encoder's existing "Absence" rule does;
   - (d) the encoding of every element admitted at `0.6.0` is unchanged within the minor;
   - (e) `CANONICAL_RECORD_SCHEMA` does not move.

   (d) and (e) become **stated policy**. A patch may only add elements. It may not change how an already-admitted element is spelled, defaulted, validated, or encoded. A change that needs a different encoding of existing content, or a record-layout change, is a minor bump, because a layout bump re-identifies every `DocumentIdentity`. The same must hold for every identity derived from a document without the addition: Runtime identity, exact-reuse key, `StaticTopology`. Each addition's own plan owns that proof. This plan states the rule and pins it with the existing goldens plus the probe (§4.7).
4. **`CANONICAL_RECORD_SCHEMA` is unchanged.** The window changes which row is looked up and what is admitted. It changes no record layout. Records already carry the per-domain version inside the digested bytes, which is what makes per-document rows possible without a layout bump.
5. **Consequences that readers will see.** Re-declaring a document from `0.6.0` to `0.6.1` with no other edit:
   - always changes `definition_text` and `normalization_schema`;
   - changes the normalized Ritual identity **iff** `row(0.6.1).ritual ≠ row(0.6.0).ritual` (and likewise for the overlay).

   Normalized identities stay schema-scoped exactly as `workflow-definition-lineage.md` states. The over-strong "always level 3" sentence is corrected (Phase 7). `awaken` keeps associating runs with revisions by normalized definition. A run of a `0.6.1`-declared copy can therefore link to a `0.6.0` revision only when the rows map the same Ritual-domain version, which is the case where the two definitions are semantically one Ritual. Exact reuse keys on the process-visible contract, not on schema, so it is unaffected.
6. **Verify.** `check_derived_identity`:
   - (i) refuses a recorded schema that is not admitted, located at `:normalization_schema` with `unsupported_normalization_schema`. This covers older minors, newer patches and nonsense alike, and the message names the window.
   - (ii) recomputes the identity from the preserved text.
   - (iii) compares the **whole derived claim** — the three normalized digests **and** `normalization_schema` — against the recomputation in one comparison. A record claiming `0.6.1` over text declaring `0.6.0` is therefore refused like any forged digest. At `P = 0` the schema half of that comparison cannot differ for parseable text, so it is one branch, covered by the existing mislabelled-digest test, and needs no unreachable arm.

   A revision recorded by a `0.6.P` build verifies on every `0.6.Q` build with `Q ≥ its declared patch`. On an older build it fails closed. Nothing is skipped (owner decision 2026-11-27 stands).
7. **Resume and history association** re-parse pinned definition text through the same `DocumentIdentity::compute`, so they inherit the window. A branch started on a `0.6.0` build resumes on a `0.6.1` build, and a `0.6.1`-declared pin cannot resume on a `0.6.0` build (`unsupported_schema_version`).

### 2.5 Reporting

- `giwri validate`'s payload `schema`, and `StaticTopology.giwri_schema` (`giwri graph` and its overlay header), report the **declared** version, because each describes one document. With `P = 0` the two values are indistinguishable. The probe (§4.7) is what demonstrates the difference.
- `giwri ritual status` emits the already-documented `schema_change: { scion, working }`, plus the summary suffix `schema <scion> -> <working>`, whenever the Scion's recorded `normalization_schema` differs from the working file's declared version. Both values are read from facts, never from the build. This case is reachable today: a Scion recorded under `0.5.1` with a `0.6.0` working file. It becomes the ordinary case once patches exist.

## 3. Decisions taken here (and deviations)

- **The gate is threaded through the readers, not done by a pre-parse path registry.** A registry of TOML paths (`ritual.runtime.*.name_service`) walked over the raw table was the smaller change. It cannot express elements inside recursive grammars (`json shape` fields, nested predicates) without inventing a glob language, and it would be a second statement of where each key lives. Threading costs one signature change on the two reader types and about 20 construction sites, and it is caught by the compiler.
- **Fixtures follow the newest patch (`schema_line!` expands to the build's `SCHEMA_VERSION`), not the minor's floor.** A fixture then never needs to know which patch introduced what it uses. Tests whose expected values depend on the version are exactly the ones the probe flags, and they move to the keep list.
- **TOML, JSON, Markdown and generated fixtures stay literal.** `include_str!` cannot template, and every one of them is a golden source, a golden, a shipped example or generated output. Under the window each stays valid for the whole minor. The generated expectations file changes by editing one line in the spike generator and regenerating it.
- **The verify error code is left as the code has it (`unsupported_normalization_schema`), and the two docs are corrected to match.** The distinct code lets a reader tell "this recorded revision cannot be re-derived" apart from "this document is on another surface". Tests and CLI output already pin it. This is listed as an owner decision (§9), because the docs claimed the opposite on purpose.

## 4. Design details

### 4.1 Grammar: window and rows (`crates/giwri-grammar/src/document.rs`, `vocabulary/documents.rs`)

- `#[macro_export] macro_rules! schema_version { () => { "0.6.0" } }` and `schema_line!()`, which expands to `concat!("giwri_schema = \"", schema_version!(), "\"\n")`. Both are defined in `vocabulary/documents.rs`, next to `SCHEMA_KEY`. `pub const SCHEMA_VERSION: &str = schema_version!();`. A vocabulary test pins `schema_line!() == format!("{SCHEMA_KEY} = \"{SCHEMA_VERSION}\"\n")`, so the macro's spelling of the key cannot drift from the vocabulary.
- `SchemaWindow { build: SchemaVersion }` with a `BUILD` constant, pinned to `SCHEMA_VERSION` by test. It has `admits(v)` and `schemas_for(v) -> Option<DomainSchemas>` (admitted **and** has a row), plus `Display` (`0.6.0`, or `0.6.0 through 0.6.P`). The parser-internal `read_schema_version_in(entry, &window)` is what unit tests drive with synthetic windows and tables. `read_schema_version(entry)` uses `SchemaWindow::BUILD`.
- `DefinitionErrorKind::UnsupportedSchemaVersion` keeps its code and gains the window in its message. It also gains `RequiresSchemaVersion { required: SchemaVersion, declared: SchemaVersion }`, and `crates/giwri-cli/src/error_code.rs` maps it to `requires_schema_version`.
- Table invariants, as tests:
  - (a) the newest row is `SCHEMA_VERSION` (the existing test);
  - (b) every patch `0..=P` of the build's minor has a row;
  - (c) within one `giwri_schema` minor, each domain's version is non-decreasing and moves only in its **patch** component, because a domain-minor move inside an authored minor would be a breaking change disguised as a patch.

### 4.2 Grammar: surface threading and the gate (`reader.rs` and its callers)

As §2.3. The two document roots read `giwri_schema` first, then construct the root `TableReader` with the declared version and claim `SCHEMA_KEY` on it, so `finish()` still sees it as claimed. `ProjectConfig::parse`, `ConsumerRitualDocument::parse` and `FaultOverlay::parse` inherit through their readers.

### 4.3 Identity and verify (`giwri-ritual`, `giwri-lore`)

As §2.4. `DocumentIdentity` gains a `normalization_schema: SchemaVersion` field taken from `document.schema_version`. `NORMALIZATION_SCHEMA` is deleted. `LoreErrorKind::UnsupportedNormalizationSchema { recorded, supported }` takes the window's rendering for `supported`. `check_derived_identity` runs the §2.4(6) sequence, and its claim comparison compares `(normalized, normalization_schema)` against the recomputation in one test.

### 4.4 CLI reporting

As §2.5. `validate_payload` and `static_topology` take the declared version from the loaded document. `static_topology` gains the parameter, and its callers pass `document.schema_version`. Status: `RitualStatus::Tracked` already carries the Scion `RitualRevision`. The payload builder compares `scion.normalization_schema()` with the working identity's version and sets `schema_change`. The clap help in `cli.rs` says "a 0.6 Ritual".

### 4.5 Guard against new literals (`scripts/rules-check.sh`)

`rules-check.sh` runs `python3 -I scripts/schema-literals.py check`. The check fails when any tracked `*.rs` file outside the keep list contains a string literal with a `giwri_schema = "<major>.<minor>.<patch>"` document line, in any version. It prints each offending location and the command that fixes it. Bare version strings, such as `"valid: schema 0.6.0"`, are not document fixtures and are not flagged. The probe owns them.

### 4.6 The conversion script: `scripts/schema-literals.py`

This is one script, with `scripts/schema-literals.test.py` as its witness, run by `scripts/check.sh` beside `ci-smoke-graph.test.py`. It uses only the Python standard library and runs under `python3 -I`. It starts from the measurement lexer used for §1 (a Rust lexer that knows comments, char literals versus lifetimes, plain, raw, byte and raw-byte strings, brackets, and which macro and argument index encloses each literal). The modes are:

- **`scan [paths…]`** prints every hit with its classification: the context categories of §1, whether it is in the keep list, and the action `convert` would take. It never writes.
- **`convert [paths…]`** (default: the whole tree) rewrites every unkept literal containing a `giwri_schema = "X.Y.Z"` line, by context:

  | Context | Rewrite |
  | --- | --- |
  | Literal begins with exactly `giwri_schema = "V"\n` (plain or raw) | `concat!(<P>::schema_line!(), <rest as the same literal kind>)`. A raw literal keeps its hash count. A leading `\n` before the line becomes a leading `"\n"` argument. |
  | Literal already inside `concat!` | Splice the pieces into that `concat!`'s argument list rather than nesting another one. |
  | Version elsewhere in the literal | Split around it: `concat!(<before>, <P>::schema_version!(), <after>)`. |
  | Literal is the format string of a format-family macro (`format!` arg 0, `write!`/`writeln!` arg 1, `assert!` arg 1, `assert_eq!`/`assert_ne!` arg 2, `panic!` arg 0) | Replace the version with `{giwri_schema_version}` and append `giwri_schema_version = <P>::SCHEMA_VERSION` as the macro's last argument. A named argument shifts no positional `{}` and avoids adding imports. |
  | `concat!` that is a format string | Splice `schema_line!` or `schema_version!` into the `concat!`. The text has no braces, so the format string is unaffected. |

  `<P>` is `crate` inside `crates/giwri-grammar/src/` and `giwri_grammar` everywhere else. The script checks that every touched crate depends on `giwri-grammar`, including as a dev-dependency.

  The script **refuses, and lists for a hand edit,** these cases:
  - a byte string;
  - a format string that already uses explicit positional indices (`{0}`) or already has a `giwri_schema_version` name;
  - a literal in a position that needs a literal token (an `include_str!` argument, a `match` pattern, an attribute);
  - any other context it cannot classify.

  **Value preservation is checked, not assumed.** For every rewrite, the script unescapes the old literal and evaluates the new expression, with the macros substituted at the current version and format templates compared with the named argument substituted. It aborts without writing if the two differ. **Idempotent:** a converted file has no remaining hit, and a second run changes nothing. The script never formats code. Run `cargo fmt --all` afterwards.
- **`check`** runs the guard of §4.5 and exits 1 on any unconverted, unkept document literal.
- **`probe`** runs the perturbation of §4.7.

**Keep list.** The keep list is `scripts/schema-literals.keep`, one entry per line with a reason. An entry is either `path` (the whole file) or `path::fn_name` (one function, test, or `const` item, located by the lexer). The initial entries come from reading the code, and the probe finalizes them:
- `crates/giwri-grammar/src/vocabulary/documents.rs` (the definition);
- the schema-table and version tests in `crates/giwri-grammar/src/document.rs` (by function);
- `crates/giwri-grammar/src/worked_example.rs`, which is byte-for-byte the doc's worked example and the source of the layout goldens;
- `crates/giwri-ritual/src/consumer_normalization/tests.rs::KITCHEN`;
- the digest-pinning tests in `crates/giwri-ritual/src/document_identity.rs` (by function);
- `crates/giwri-lore/src/lore_error.rs` and the version-message tests in `crates/giwri-lore/src/lore_store.rs` (by function);
- `spikes/` — a separate crate with no `giwri-grammar` dependency, and the source of the generated expectations.

**Rerunning after a rebase (for `plans/sandbox-home-etc-installable` and any other branch):**
1. `git rebase origin/main`. Conflicts arise only where the branch edited a line that holds or touches a converted literal. Resolve each one by keeping the branch's semantic edit; either spelling of the schema line is fine.
2. `python3 -I scripts/schema-literals.py convert` converts whatever the branch added. That branch adds 6 such literals today.
3. `python3 -I scripts/schema-literals.py check` must pass. `scripts/rules-check.sh` runs it anyway.
4. `cargo fmt --all`, then build and test as usual.

Never resolve a conflicted file with `git checkout --theirs`. During a rebase that takes the branch's whole file and silently drops every other change `main` made to it.

### 4.7 The perturbation probe (one-time, during this plan)

`python3 -I scripts/schema-literals.py probe` does the following:
1. Temporarily sets `schema_version!` to `0.6.1`.
2. Appends a probe row `("0.6.1", ritual 0.4.1, fault_overlay 0.0.2, project 0.3.1)`, which moves **every** domain so that any dependence shows.
3. Runs `cargo test --workspace --all-features --no-fail-fast` (honouring `CARGO_TARGET_DIR`).
4. Restores both files in a `finally` block, so an interrupted run cannot leave the edits behind.
5. Prints the failing tests.

Under the probe, two things must hold:
- (a) Every literal-`0.6.0` document — examples, goldens, TOML fixtures, generated expectations, kept fixtures — must still be admitted and keep its identity. This is the end-to-end proof of §2.4(3) and §2.5, and the one place the "declared, not build" reporting is exercised with two different values.
- (b) Each failure is either an expected version-subject test (the table-pinning tests: they assert the table length and the newest row, and they fail by design), or a test whose expected value depends on a converted fixture's version.

For each failure in (b), the executor either moves that fixture to the keep list (it is a golden), or rewrites the assertion against `SCHEMA_VERSION` (for example a `.replace("0.6.0", "0.5.1")` on a converted fixture becomes `.replace(giwri_grammar::SCHEMA_VERSION, "0.5.1")`). The resulting classification is recorded in this plan under item 6.7. The probe is not a CI gate, because it is a full extra workspace build. A real patch bump is the same perturbation, and every future bump reruns it naturally.

## 5. Implementation checklist

Shared build directory for sequential work on this host: `export CARGO_TARGET_DIR=$HOME/.cache/giwri-target`. Run long gates `setsid`-detached and poll them with one `run_in_background` until-loop.

### Phase 1 — Tests first (red)

Grammar: window and rows (`crates/giwri-grammar/src/document.rs` tests unless noted)
- [ ] 1.1 T1 *(characterization, stays green)*: a document declaring `SCHEMA_VERSION` parses in both files. A document declaring `0.6.1` (newer patch), `0.5.1`, `0.7.0` or `1.6.0` is refused `UnsupportedSchemaVersion`, located at `giwri_schema`, in both `ConsumerRitualDocument::parse` and `ProjectConfig::parse`.
- [ ] 1.2 T2: `SchemaWindow` with synthetic build `0.6.2`: `admits` holds for `0.6.0`, `0.6.1` and `0.6.2`, and fails for `0.6.3`, `0.5.9`, `0.7.0`, `1.6.0` and `0.16.2`. With build `0.6.0` it admits only `0.6.0`.
- [ ] 1.3 T3: with a synthetic table holding distinct rows for `0.6.0` and `0.6.1` and a build at `0.6.1`, `read_schema_version_in` returns `row(0.6.0)` for a `0.6.0` document, **not** the build's row. This is the identity-preservation unit.
- [ ] 1.4 T4: a synthetic window that admits `0.6.1` but has no row for it refuses with `UnsupportedSchemaVersion`. It is the same refusal, not a panic.
- [ ] 1.5 T5: table invariants: every patch `0..=P` of the build's minor has a row; within one authored minor, each domain is non-decreasing and moves only in its patch component; the newest row is `SCHEMA_VERSION` (the existing test, kept).
- [ ] 1.6 T6: the unsupported message names the window: `0.6.0` when `P = 0`, and `0.6.0 through 0.6.2` for the synthetic build.
- [ ] 1.7 T7: `SchemaWindow::BUILD` renders `SCHEMA_VERSION`. `schema_line!()` equals `format!("{SCHEMA_KEY} = \"{SCHEMA_VERSION}\"\n")`. A **compile witness** in a downstream crate's test (`giwri-ritual`) proves that `concat!(giwri_grammar::schema_line!(), "…")` and `format!("{giwri_schema_version}", giwri_schema_version = giwri_grammar::SCHEMA_VERSION)` both compile there.

Grammar: gating (`reader.rs`, `vocabulary/tests.rs`)
- [ ] 1.8 T9: a reader built with a declared version hands the same version to every child it creates: `table()`, `array()` elements, `entries()`, `optional()` and `required()`.
- [ ] 1.9 T10: `require_surface(since)` returns `Ok` when declared ≥ `since`, and otherwise returns `RequiresSchemaVersion { required: since, declared }`, located at the reader's own location.
- [ ] 1.10 T11: the test keyword `Mood` gains a spelling whose `since` is newer than the floor. Declared at the floor, it is refused, located at the value. Declared at its `since`, it is accepted. A keyword with the default `since` is accepted at the floor.
- [ ] 1.11 T12: `optional_since` on an absent key returns `Ok(None)`. On a present key with declared ≥ `since` it returns `Ok(Some(_))`. On a present key with declared < `since` it returns the located `RequiresSchemaVersion` at that key.
- [ ] 1.12 T14: the floor snapshot: every `CLOSED_TABLES` key set and every `Keyword` spelling equals the checked-in floor of `0.6`, except entries in `ADDITIONS` or spellings with a newer `since`. The snapshot file does not exist yet, so the test fails red.
- [ ] 1.13 T15 (`crates/giwri-cli/src/error_code.rs`): `RequiresSchemaVersion` maps to `requires_schema_version`.
- [ ] 1.14 Extend `scripts/rules-check.test.sh` with the new rule: a production-region `X::from_authored(` call inside `crates/giwri-grammar/src/` is a violation, while a definition and a test-region call are not. Also add a rules-check case for an unconverted, unkept document literal.

Identity, verify and reporting
- [ ] 1.15 T16 (`crates/giwri-ritual/src/document_identity.rs`): `DocumentIdentity::normalization_schema()` returns the declared `SchemaVersion`. The existing test that pins `NORMALIZATION_SCHEMA` is replaced by this one.
- [ ] 1.16 T17 (`crates/giwri-ritual/src/document_normalization.rs`): the Ritual and overlay records take `ritual_schema` and `fault_overlay_schema` from `document.schemas`. Overriding `schemas` with another row changes those members and nothing else in the record. Extend the existing "the bump's whole point" test if it does not already state this.
- [ ] 1.17 T20 (`crates/giwri-lore/src/lore_store.rs`): a recorded schema of `0.6.1` (a newer patch than the build) fails with `unsupported_normalization_schema` at `:normalization_schema`. Keep the existing `0.5.1` and `9.9.9` cases. Their message now names the window.
- [ ] 1.18 T21: the mislabelled-claim test asserts that the derived claim compared is `(normalized, normalization_schema)`. A record whose digests match but whose schema differs from the text's declaration is refused at the same location as a digest forgery. At `P = 0` this case is constructible only with an inadmissible schema, so the test documents that and asserts the shared refusal path.
- [ ] 1.19 T23 (`crates/giwri-cli/src/validate_command.rs`, `graph_command/tests.rs`): `validate_payload(..).schema` and `static_topology(..).giwri_schema` equal the loaded document's `schema_version`. The test asserts this through the document, not through the constant.
- [ ] 1.20 T24 (`crates/giwri-cli/src/ritual_command.rs`): `ritual status --json` carries `schema_change: { scion: "0.5.1", working: "0.6.0" }`, and the summary carries the `schema 0.5.1 -> 0.6.0` suffix, when the Scion revision records `0.5.1`. Build the revision the way the lore test builds its foreign record. `schema_change` is absent when the two agree (the existing `revision_tests.rs:243`).

Conversion script
- [ ] 1.21 Write `scripts/schema-literals.test.py` before the script. It covers:
  - lexer cases: comments containing quotes, `'"'` char literals versus lifetimes, `r##"…"#…"##`, escaped quotes, `b"…"`;
  - each rewrite form of §4.6: leading plain, leading raw with and without a leading newline, already inside `concat!`, mid-literal split, `format!` named-argument append (with and without a trailing comma, with nested parentheses in the arguments), `write!` argument index, `concat!` as a format string;
  - each refusal of §4.6: byte string, explicit `{0}`, `include_str!` argument, unknown context;
  - value preservation, by feeding a deliberately wrong rewrite into the checker and seeing it rejected;
  - idempotence;
  - the keep list by file and by `path::fn_name`;
  - `check` exit codes.

  Run it and see it fail, because the script does not exist.

### Phase 2 — Window and rows (green for 1.1–1.7)
- [ ] 2.1 Add `schema_version!` / `schema_line!` and derive `SCHEMA_VERSION` from the macro.
- [ ] 2.2 Add `SchemaWindow` and `admitted_schemas`, rewrite `read_schema_version` to return `row(declared)`, and update the `UnsupportedSchemaVersion` message.
- [ ] 2.3 Remove `CURRENT_SCHEMAS` if nothing else needs it. Update the module docs on `SCHEMA_TABLE` ("history, not an acceptance list") to the window rule: rows of the build's minor are selected by the declared version, and earlier rows are history.

### Phase 3 — Surface threading and the gate (green for 1.8–1.14)
- [ ] 3.1 Give `ValueReader` and `TableReader` the declared version. Fix every construction site the compiler names. Root readers claim `SCHEMA_KEY` after constructing with the declared version.
- [ ] 3.2 Replace the internal `from_authored(entry.value(), entry.location())` re-wraps with `parse(&entry)`. Keep the public `from_authored` wrappers at `SchemaWindow::BUILD`. Add the rules-check rule.
- [ ] 3.3 Add `require_surface`, `Keyword::since` (default: the minor's floor), the gate call in `keyword()`, `optional_since`/`required_since` (with the `cfg_attr(not(test), expect(dead_code))` of §2.3), `vocabulary::Added`, and an empty `vocabulary::ADDITIONS`.
- [ ] 3.4 Add `DefinitionErrorKind::RequiresSchemaVersion`, its message, and its CLI code.
- [ ] 3.5 Generate the floor snapshot under `GIWRI_BLESS_GOLDENS=1`, read it by hand, and commit it.

### Phase 4 — Identity, verify, reporting (green for 1.15–1.19)
- [ ] 4.1 `DocumentIdentity` stores the declared version. Delete `NORMALIZATION_SCHEMA` and fix its readers.
- [ ] 4.2 Change `check_derived_identity` to the admitted check, then the single derived-claim comparison. `LoreErrorKind::UnsupportedNormalizationSchema` renders the window.
- [ ] 4.3 `validate_payload` and `static_topology` take the declared version. Update the `cli.rs` help text to "0.6".

### Phase 5 — Status `schema_change` (green for 1.20)
- [ ] 5.1 Add `schema_change` to the status payload and the summary suffix, derived from the Scion record and the working identity.

### Phase 6 — Fixture conversion (green for 1.21)
- [ ] 6.1 Write `scripts/schema-literals.py` (`scan`, `convert`, `check`, `probe`) until `schema-literals.test.py` passes. Add the test to `scripts/check.sh`, and add `check` to `scripts/rules-check.sh`.
- [ ] 6.2 Write `scripts/schema-literals.keep` with the initial entries of §4.6, each with its reason.
- [ ] 6.3 Run `scan` and record the counts in this item. Expect about 288 document literals to convert in about 80 files, and the byte-string case to be listed for a hand edit.
- [ ] 6.4 Run `convert`, hand-convert whatever it refused, and run `cargo fmt --all`. Commit the conversion as **one commit containing nothing else**, so a rebasing branch can see it whole.
- [ ] 6.5 Run `check` (it must pass), and run the workspace tests at the real version (everything green, since the values are byte-identical).
- [ ] 6.6 Run `probe`. Verify property (a) of §4.7 holds with no exception.
- [ ] 6.7 Classify every probe failure of type (b) here, each with its resolution (keep-list entry or assertion against `SCHEMA_VERSION`). Apply the resolutions and rerun `probe` until the only failures are the expected version-subject table tests, listed here by name.
- [ ] 6.8 Confirm the probe restored both files (`git status` clean apart from intended edits), and rerun `check`.

### Phase 7 — Documentation
- [ ] 7.1 `docs/authored-surface-schema.md`:
  - lines 3 and 5 ("the only value this build accepts") and line 23 ("This build normalizes only `0.6.0`");
  - §"Schema versions": replace "**This build accepts exactly `0.6.0`**, by equality" with the window rule of §2.1. Add the gating rule of §2.3, the identity rule of §2.4(1–5) including the additive-only obligations (d) and (e), the per-domain table of §2.2, the independence of `giwri.toml` from Ritual documents, and `giwri_local_schema`'s exclusion;
  - rewrite the "history, not parser dispatch" paragraph: rows of the build's minor select per-domain versions for the declared version, and earlier rows are history;
  - correct the `0.2.1` "byte-identical" sentence: unchanged for a document keeping its declared version, and the `ritual_schema` member moves on re-declaration;
  - line 962: an exposed field needs a version change **and its gate**;
  - §"Explicitly rejected" "There are no versioned parsers": there is still one parser, and earlier patches of the minor are subsets of its grammar, not separate parsers. Equality is replaced by the window, and everything across minors stays refused.
- [ ] 7.2 `docs/definition-revision-store.md`, "Across a schema change" and the verify bullet: the window replaces "exactly one schema". Replace "always at level 3 in the `ritual` domain" with the precise statement of §2.4(5). `schema_change` now exists. The verify code is `unsupported_normalization_schema` (subject to §9.1). Add the derived-claim comparison of the schema.
- [ ] 7.3 `docs/workflow-definition-lineage.md` lines 133–137: "this build carries exactly one normalizer" becomes "this build normalizes every admitted patch of its minor". Fix the code name, and state that a revision records its document's declared version.
- [ ] 7.4 `DEFERRED.md` "Cross-schema Ritual lineage and explicit schema migration": replace the `NORMALIZATION_SCHEMA` (`0.6.0`) sentence with the window. Migration across minors stays deferred, unchanged.
- [ ] 7.5 `docs/engineering-rules.md`, or the `scripts/` section the repository already uses for script documentation: name `scripts/schema-literals.py`, its modes, the keep list, the rebase recipe of §4.6, and "never hard-code a document's `giwri_schema` in a Rust fixture; use `schema_line!()`".
- [ ] 7.6 Record the `name_service` follow-up (§7) in `DEFERRED.md`, pointing at this plan. It is owed: the exception note says a later plan "may" move the field.

### Phase 8 — Validation
- [ ] 8.1 `scripts/rules-check.sh` (architecture rules, including the new `from_authored` rule and the literal guard) and `python3 scripts/crate-dependency-check.py` as `rules-check.sh` drives it.
- [ ] 8.2 `cargo fmt --all --check`.
- [ ] 8.3 `cargo clippy --workspace --all-targets --all-features -- -D warnings -W clippy::pedantic` (or as `scripts/check.sh` invokes it).
- [ ] 8.4 `cargo test --workspace --all-features`, and `cargo test --manifest-path spikes/admission-model/Cargo.toml`, which should be unchanged.
- [ ] 8.5 `python3 -I scripts/schema-literals.test.py`, `bash scripts/rules-check.test.sh`, and `scripts/duplication.sh`. Converted fixtures change token streams; update `scripts/duplication-baseline.json` only if the judge confirms the change is mechanical.
- [ ] 8.6 `scripts/coverage.sh`: 100% lines and functions, and the documented region floor. The `cfg_attr(not(test), expect(dead_code))` item is covered by T12.
- [ ] 8.7 `scripts/portable-check.sh` and `scripts/dylint.sh` (not run by `check.sh`).
- [ ] 8.8 Run `cargo clean` in a disposable worktree after the final gate. Set `**Status:** Complete` only when every non-deferred item is ticked.

## 6. Failure modes this plan must not introduce

- **A `0.6.0` revision stops verifying, or changes identity, on a later `0.6.x` build.** Guarded by T3, by T5's invariants, by the unchanged identity goldens (`document_identity.rs`, `consumer_normalization/tests.rs::KITCHEN`, graph goldens, `feature-loop-overlay.json`), and by probe property (a).
- **A document declares an older patch than the surface it uses.** Guarded by the gate (T10–T12) and by the floor snapshot (T14).
- **Gating that silently stops at a fragment boundary.** Guarded by T9, by the rules-check ban on internal `from_authored` re-wraps, and by reader constructors that require a version.
- **A build reports its own version as a document's version.** Guarded by T23 and by probe property (a).
- **A recorded `normalization_schema` that disagrees with its text passes verify.** Guarded by T21's single derived-claim comparison.
- **Conversion changes a fixture's bytes.** Guarded by the script's value-preservation check and by a green test run at the real version (6.5) before any probe.
- **A fixture whose expected values depend on the version is silently converted.** Guarded by the probe (6.6–6.7).
- **New hard-coded document literals creep back, for example from the sandbox branch.** Guarded by the rules-check `check` mode.
- **The probe leaves the tree perturbed.** Guarded by its `finally` restore and by item 6.8.

## 7. Follow-up: `name_service` at `0.6.1` (recommended; not implemented here)

`plans/sandbox-home-etc-installable` accepts the optional Runtime field `name_service` under `0.6.0` as an owner-approved exception, explicitly "pending a separate schema-compatibility plan". **Recommendation: move it to `0.6.1` with its gate, as soon as both branches are on `main` and before any build that accepts it is released or used to record dogfood history.** The steps are:
1. Add the row `("0.6.1", ritual 0.4.1, fault_overlay 0.0.1, project 0.3.0)`.
2. Set `schema_version!` to `0.6.1`.
3. Declare `NAME_SERVICE` as an `Added { since: 0.6.1 }` in `ADDITIONS`, read it with `optional_since`, and drop the `expect(dead_code)`.
4. Add the document-level refusal test: a `0.6.0` document with `name_service` is refused at `ritual.runtime.<name>.name_service`, and the same document at `0.6.1` is accepted.
5. Add a `0.6.1` row note to the schema doc, remove the exception paragraph, and rerun `probe` as the bump's own check.

Fixtures need no edits beyond those that use `name_service`, which must declare `0.6.1`. Converted fixtures do so automatically.

The reasons are as follows. The window makes truthfulness cheap, and it is exactly what the exception gave up. The move also exercises the gate end to end with a real element, which this plan cannot do. **Timing matters.** Once a revision is recorded whose text declares `0.6.0` and uses `name_service`, the gate will refuse that text, so `verify` will report it as `unidentifiable_document`. Moving the field later therefore breaks the rule that recorded revisions keep verifying. If such history must be kept, the alternative is to leave `name_service`'s `since` at `0.6.0` permanently and accept that "0.6.0" then means "0.6.0 as first released". That is defensible only because nothing has been publicly released. The owner chooses (§9.2).

## 8. Non-goals

- No migration command or recorded migration of documents across a breaking bump. It stays in `DEFERRED.md`, unchanged.
- No acceptance across minors (pre-1.0) or majors, and no versioned or historical parsers.
- No change to any recorded history, record layout, or `CANONICAL_RECORD_SCHEMA`. No existing record is re-identified.
- No post-1.0 compatibility rule. The predicate is safe but undecided for 1.0.
- No change to `giwri_local_schema` (machine-local; equality stays).
- No conversion of TOML or JSON fixtures, goldens, shipped examples, docs, or the generated admission expectations.
- No permanent probe job in CI.
- No warning or automatic upgrade for documents declaring an older patch, and no `giwri` command that rewrites a declared version.
- No implementation of the reserved multi-file definition layout or its same-version rule.
- No move of `name_service` (§7).

## 9. Owner decisions

1. **Verify error code.** The docs say an unsupported recorded schema is reported with `unsupported_schema_version`, "the same stable code the parser gives". The code uses `unsupported_normalization_schema`, and tests pin it. This plan corrects the docs to match the code (§3). The alternative is to change the code to the documented one.
2. **`name_service`.** Move it to `0.6.1` now, as recommended, or grandfather it at `0.6.0` (§7).
3. **Which branch lands first.** If the sandbox branch lands first, this plan's executor reruns `convert` after rebasing and the sandbox branch carries no conversion burden. If this plan lands first, the sandbox branch follows the recipe in §4.6. Both orders work. Landing the sandbox branch first means the 6 new literals never exist on `main` unconverted.
