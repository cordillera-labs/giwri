# Plan: Schema-version compatibility window and version-independent fixtures

**Date:** 2026-12-03
**Status:** Not Started
**Scope:** Replace exact-equality acceptance of the authored `giwri_schema` with a **patch compatibility window**: a build at `0.6.P` accepts every declared `0.6.x` with `x ≤ P` for which the schema table has a row. Each document is normalized under its **declared** version, meaning per-domain versions come from the declared version's row. `RitualRevision.normalization_schema` records the declared version, and `giwri ritual verify` accepts any admitted recorded schema and checks it, together with the digests, as one derived claim. `validate` and `graph` report the declared version. Separately, Rust test fixtures stop repeating the version literal: they spell it through one macro, converted by a script that can be rerun, with a rules-check guard and a one-time perturbation probe that proves which tests really depend on the version. Scope was trimmed on 2026-12-03 by the coordinator for low risk: declared-version **gating** of patch-added elements is a follow-up (§7).
**Consumes:** `docs/authored-surface-schema.md` §"Schema versions" and §"Explicitly rejected"; `docs/definition-revision-store.md` ("Across a schema change", verify); `docs/workflow-definition-lineage.md` ("Lineage spans schema evolution"); `docs/persistence-schema-freeze-requirements.md` (encoding contract); `docs/causal-history-and-convergence-semantics.md` (derived claims are functions of content); `DEFERRED.md` "Cross-schema Ritual lineage and explicit schema migration".
**Unblocks:** Additive surface changes landing as patch bumps without editing every fixture. The first is the `name_service` follow-up (§7), which brings the first gate with it.
**Does not implement:** Per-element gating, any closed-table or vocabulary registry, a surface snapshot, the `ritual status` `schema_change` field (all §7); a migration command; acceptance across minors or majors; any rewrite of recorded history; a post-1.0 compatibility rule. See §8.

## 1. Where things stand (measured on `origin/main` a0da95ef)

**Acceptance.** `giwri_grammar::document::read_schema_version` refuses every `giwri_schema` that is not textually equal to `SCHEMA_VERSION` (`"0.6.0"`, defined in `crates/giwri-grammar/src/vocabulary/documents.rs`). It always returns `CURRENT_SCHEMAS`, the newest row of `SCHEMA_TABLE`. Both authored files read the version through this one function: Ritual root documents (`ConsumerRitualDocument::parse`) and `giwri.toml` (`ProjectConfig::parse`). The fault overlay is a table inside the Ritual document and has no key of its own. `giwri_local_schema` (`crates/giwri-cli/src/local_config.rs`, `"0.1.0"`) is a separate, machine-local, never-recorded surface with its own equality check.

**What identities carry.** The normalized records carry the **mapped per-domain** versions (`ritual_schema` and `fault_overlay_schema` members, from `DomainSchemas`), never the authored constant. They also carry the record-layout marker `"schema": CANONICAL_RECORD_SCHEMA` (`1`) (`crates/giwri-ritual/src/document_normalization.rs`). No record carries the project domain version: `giwri.toml` is parsed but never normalized into a digested record. A `RitualRevision` records `normalization_schema`. Today that is `giwri_ritual::NORMALIZATION_SCHEMA`, which *is* `SCHEMA_VERSION`, the build constant (`crates/giwri-ritual/src/document_identity.rs:40`). `LoreStore::check_derived_identity` (`crates/giwri-lore/src/lore_store.rs:1070`) refuses any recorded schema `!= NORMALIZATION_SCHEMA` with `unsupported_normalization_schema` before it recomputes the digests.

**Places that report the build constant where they mean the document's version.** `validate_payload` (`crates/giwri-cli/src/validate_command.rs:28`) and `static_topology` (`crates/giwri-cli/src/graph_command.rs:359`) both report `SCHEMA_VERSION`. Under equality the two values coincide. Under a window they do not.

**Places where docs and code already disagree:**
- `definition-revision-store.md` promises a `status` `schema_change: { scion, working }` member. Nothing emits it (only `revision_tests.rs:243` asserts its absence).
- `workflow-definition-lineage.md` and `definition-revision-store.md` say verify reports an unsupported recorded schema with the code `unsupported_schema_version`. The code is `unsupported_normalization_schema` (`crates/giwri-lore/src/lore_error.rs:80`, pinned by tests).
- `authored-surface-schema.md` says a Ritual omitting `env` is "byte-identical" across the `0.2.1` row. That is not true of a document that re-declares `0.2.1`, because its `ritual_schema` member moves. The same doc says a working file on another schema than its Scion "is always at level 3 in the `ritual` domain". That is false whenever the two rows map the same Ritual-domain version: rows `0.4.0` and `0.5.0` moved only the project domain.

**Fixture literals.** `git grep -F 0.6.0` finds 716 occurrences in 139 tracked files. Classified by lexical context (measurement script described in §4.5):

| Where | Occurrences | Files | Disposition |
| --- | --- | --- | --- |
| Rust string literals beginning with `giwri_schema = "0.6.0"` — plain `"…"` (75 in expressions, 91 inside `concat!`) | 166 | ~60 | converted (`schema_line!`) |
| — raw `r#"…"#` in expressions (first line, sometimes after a leading `\n`) | 72 | 21 | converted |
| — first argument of `format!` (34 plain + 4 raw) | 38 | 27 | converted (named format argument) |
| — inside `concat!` that is itself `format!`'s format string | 10 | 6 | converted (splice into the `concat!`) |
| — byte string `b"…"` (`crates/giwri-engine/src/capture.rs:2805`) | 1 | 1 | flagged, hand-converted |
| Bare `"0.6.0"` in Rust: `assert_eq!` subjects, `"valid: schema 0.6.0"`, `.replace("0.6.0", "0.5.1")`, error-message tests, the constant itself | 23 | 13 | not converted by the script; the probe (§4.6) decides each one |
| Rust comments and doc comments (including `cli.rs` clap help "a 0.6.0 Ritual") | 8 | 5 | wording edited by hand where it states a policy |
| `crates/giwri-ritual/src/admission_conformance/reference_model_expectations.toml` — **generated** by `scripts/record-admission-expectations.sh` from `spikes/admission-model/src/record.rs:291` | 305 | 1 (+1 source) | stays literal (§4.5) |
| `crates/giwri-cli/tests/fixtures/*.toml` (`include_str!` sources of goldens) | 11 | 11 | stays literal |
| `crates/giwri-cli/src/graph_command/goldens/*.json` (`"giwri_schema": "0.6.0"`) | 7 | 7 | stays literal (golden output) |
| `examples/*/{giwri.toml,ritual.toml}`, `examples/README.md` | 13 | 13 | stays literal (shipped) |
| `docs/`, `agent-plans/`, `DEFERRED.md` | 58 | 18 | policy text edited in §5 Phase 5; history left alone |
| `scripts/desktop-screenshot.sh` (writes a demo document) | 1 | 1 | stays literal |
| `Cargo.lock`, `apps/giwri-desktop/src-tauri/Cargo.lock`, `pnpm-lock.yaml` (unrelated packages) | 5 | 3 | not ours |

Rust accounts for 317 occurrences in 86 files, and every one falls in a row above. The remaining 399 are TOML, JSON, Markdown, lock files and one shell script. Of the 86 Rust files, 43 are in `giwri-cli`.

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
| `[ritual]` | the Ritual document's `giwri_schema` | admitted per §2.1; gating deferred (§2.3, §7) | record carries `row(declared).ritual` |
| `[fault_overlay]` | the same key (the overlay has no key of its own) | same | record carries `row(declared).fault_overlay` |
| `[metadata]` | the same key | unconstrained table, so no gates | no version member |
| `giwri.toml` | its own `giwri_schema` | admitted per §2.1, independently of any Ritual document; gating deferred (§2.3, §7) | none: no digested project record exists |
| `giwri.local.toml` (`giwri_local_schema`) | its own key | **unchanged**: exact equality on `0.1.0`; it is machine-local, never recorded, and not part of the authored surface | none |

`giwri.toml` and a Ritual document **may declare different admitted patches**. They are separate documents, and no record links their declared versions. This is not new freedom: they have never been required to agree, only both required to equal the one accepted value. The rule reserved for the multi-file definition layout (`authored-surface-schema.md`, "every file of one authored definition declares the same `giwri_schema`") is unchanged. It means the same **exact** version, not the same window, because one definition's domains must be normalized under one row.

### 2.3 Declared-version gating is deferred (§7)

The owner's direction says each patch-added element records the patch that introduced it, and a document that declares an older patch while using such an element is refused at the element with a located error. **This plan does not build that mechanism**, for two reasons:
- `0.6.0` has no patch-added elements, so there is nothing to gate yet.
- A general framework (version-carrying readers, registries of closed tables and vocabularies, a surface snapshot) changed shape in each of three review rounds. It touches every closed-table read, which does not fit a low-risk change.

What this plan does instead:
- **The invariant.** It records as policy in the schema doc that **no patch row may land without a located refusal for each element it adds**. The refusal is `requires_schema_version`, located where the element is read, and tested by refusing a document that declares the previous patch.
- **Pinning the window to `0.6.0`.** While that policy is unexercised, the window admits only `0.6.0`, because the table has no later row of the 0.6 minor. §7 adds the first row together with the first gate.

The one exception is `name_service`. If `plans/sandbox-home-etc-installable` lands first, the field is accepted ungated under `0.6.0` by recorded owner exception, so it is part of the `0.6.0` surface. Nothing in this plan changes that. Moving it to `0.6.1` behind its gate is §7, and the timing constraint is recorded in `DEFERRED.md`.

### 2.4 Identity: the document's own version, never the build's

Every derived identity claim is a function of the document's bytes, not of the build that computed it.

1. **The normalized records** (`normalized-definition`, `normalized-fault-overlay`) carry `row(declared)`'s per-domain versions. They do not carry the build's row (`CURRENT_SCHEMAS`) or the authored constant. `read_schema_version` returns `(declared, row(declared))`.
2. **`RitualRevision.normalization_schema` records the declared `giwri_schema`.** `DocumentIdentity` stores it, and `normalization_schema()` returns that `SchemaVersion` instead of a build-wide `&'static str`. `NORMALIZATION_SCHEMA` is removed. Its only readers were the lore check and tests, which switch to the window function (§2.1). Every revision recorded so far says `0.6.0` and its text declares `0.6.0`, so all existing history already satisfies the new law.
3. **Byte-stability across builds.** A `0.6.0`-declared document normalizes to the same bytes under every `0.6.P` build because:
   - (a) row `0.6.0` is frozen, as rows are append-only already;
   - (b) the document contains no element added after `0.6.0`. Today this holds vacuously: no such element exists, and the `name_service` exception, if landed, is part of the `0.6.0` surface. From the first patch row onward it holds by the §2.3 policy, which requires every row to land with its gates (§7);
   - (c) the record omits absent elements, as the encoder's existing "Absence" rule does;
   - (d) the encoding of every element admitted at `0.6.0` is unchanged within the minor;
   - (e) `CANONICAL_RECORD_SCHEMA` does not move.

   (b) for future rows, together with (d) and (e), becomes **stated policy**. A patch may only add elements. It may not change how an already-admitted element is spelled, defaulted, validated, or encoded. A change that needs a different encoding of existing content, or a record-layout change, is a minor bump, because a layout bump re-identifies every `DocumentIdentity`. The same must hold for every identity derived from a document without the addition: Runtime identity, exact-reuse key, `StaticTopology`. Each addition's own plan owns that proof. This plan states the rule and pins it with the existing goldens plus the probe (§4.6).
4. **`CANONICAL_RECORD_SCHEMA` is unchanged.** The window changes which row is looked up and what is admitted. It changes no record layout. Records already carry the per-domain version inside the digested bytes, which is what makes per-document rows possible without a layout bump.
5. **Consequences that readers will see.** Re-declaring a document from `0.6.0` to `0.6.1` with no other edit:
   - always changes `definition_text` and `normalization_schema`;
   - changes the normalized Ritual identity **iff** `row(0.6.1).ritual ≠ row(0.6.0).ritual` (and likewise for the overlay).

   Normalized identities stay schema-scoped exactly as `workflow-definition-lineage.md` states. The over-strong "always level 3" sentence is corrected (Phase 5). `awaken` keeps associating runs with revisions by normalized definition. A run of a `0.6.1`-declared copy can therefore link to a `0.6.0` revision only when the rows map the same Ritual-domain version, which is the case where the two definitions are semantically one Ritual. Exact reuse keys on the process-visible contract, not on schema, so it is unaffected.
6. **Verify.** `check_derived_identity`:
   - (i) refuses a recorded schema that is not admitted, located at `:normalization_schema` with `unsupported_normalization_schema`. This covers older minors, newer patches and nonsense alike, and the message names the window.
   - (ii) recomputes the identity from the preserved text.
   - (iii) compares the **whole derived claim** — the three normalized digests **and** `normalization_schema` — against the recomputation in one comparison. A record claiming `0.6.1` over text declaring `0.6.0` is therefore refused like any forged digest. The comparison is a pure function over a `DerivedClaims { normalized, normalization_schema }` value, and it is tested directly with two claims that differ **only** in schema (`0.6.0` versus `0.6.1`, both constructed values). That makes the schema half testable now. At `P = 0` it cannot be reached end to end, because step (i) refuses any other recorded schema first. The end-to-end test, a record claiming `0.6.1` over `0.6.0` text with copied digests refused at `:normalized`, belongs to the first real patch (§7, step 3).

   A revision recorded by a `0.6.P` build verifies on every `0.6.Q` build with `Q ≥ its declared patch`. On an older build it fails closed. Nothing is skipped (owner decision 2026-11-27 stands).
7. **Resume and history association** re-parse pinned definition text through the same `DocumentIdentity::compute`, so they inherit the window. A branch started on a `0.6.0` build resumes on a `0.6.1` build, and a `0.6.1`-declared pin cannot resume on a `0.6.0` build (`unsupported_schema_version`).

### 2.5 Reporting

- `giwri validate`'s payload `schema`, and `StaticTopology.giwri_schema` (`giwri graph` and its overlay header), report the **declared** version, because each describes one document. With `P = 0` the two values are indistinguishable. The probe (§4.6) is what demonstrates the difference.
- `giwri ritual status`'s documented `schema_change: { scion, working }` member stays unimplemented here. Nothing emits it today, and it needs a `giwri-lore` `RitualStatus` change; it moves to §7. Phase 5 marks it as planned in the doc rather than leaving the doc claiming it exists.

## 3. Decisions taken here (and deviations)

- **Gating starts as one located check, not a framework (coordinator, 2026-12-03).** The first gated element gets the smallest gate that works: a single `requires_schema_version` check where that element is read. It is covered because the test refuses a `0.6.0` document that uses the element. A general mechanism is designed only when a second gated element arrives, with two real cases to fit it to.
- **Fixtures follow the newest patch (`schema_line!` expands to the build's `SCHEMA_VERSION`), not the minor's floor.** A fixture then never needs to know which patch introduced what it uses. Tests whose expected values depend on the version are exactly the ones the probe flags, and they move to the keep list.
- **TOML, JSON, Markdown and generated fixtures stay literal.** `include_str!` cannot template, and every one of them is a golden source, a golden, a shipped example or generated output. Under the window each stays valid for the whole minor. The generated expectations file changes by editing one line in the spike generator and regenerating it.
- **The verify error code is left as the code has it (`unsupported_normalization_schema`), and the two docs are corrected to match.** The distinct code lets a reader tell "this recorded revision cannot be re-derived" apart from "this document is on another surface". Tests and CLI output already pin it. The coordinator settled this on 2026-12-03, taking the recommendation: the docs follow the code.

## 4. Design details

### 4.1 Grammar: window and rows (`crates/giwri-grammar/src/document.rs`, `vocabulary/documents.rs`)

- `#[macro_export] macro_rules! schema_version { () => { "0.6.0" } }` and `schema_line!()`, which expands to `concat!("giwri_schema = \"", $crate::schema_version!(), "\"\n")`. The `$crate::` path is required for the macro to resolve in downstream crates. Both are defined in `vocabulary/documents.rs`, next to `SCHEMA_KEY`. `pub const SCHEMA_VERSION: &str = schema_version!();`. A vocabulary test pins `schema_line!() == format!("{SCHEMA_KEY} = \"{SCHEMA_VERSION}\"\n")`, so the macro's spelling of the key cannot drift from the vocabulary.
- `SchemaWindow { build: SchemaVersion, table: … }`, with `SchemaWindow::build()` constructing the production window by **parsing `SCHEMA_VERSION` at runtime**, cached in a `std::sync::LazyLock`. `SchemaVersion::new` is not a `const fn`, and a separately written constant would be a second statement of the version, which the probe and every bump would have to keep in step. The `expect` on that parse is pinned by a test that parses `SCHEMA_VERSION`. It has `admits(v)` and `schemas_for(v) -> Option<DomainSchemas>` (admitted **and** has a row), plus `Display` (`0.6.0`, or `0.6.0 through 0.6.P`). `SchemaWindow` holds both the build version and the table it reads (`&'static [(&str, DomainSchemas)]`), so the parser-internal `read_schema_version_in(entry, &window)` is what unit tests drive with synthetic builds **and** synthetic tables. `read_schema_version(entry)` uses `SchemaWindow::build()`.
- `DefinitionErrorKind::UnsupportedSchemaVersion` keeps its code and gains the window in its message. (`RequiresSchemaVersion` arrives with the first gate, §7.)
- Table invariants, as tests:
  - (a) the newest row is `SCHEMA_VERSION` (the existing test);
  - (b) every patch `0..=P` of the build's minor has a row;
  - (c) within one `giwri_schema` minor, each domain's version is non-decreasing and moves only in its **patch** component, because a domain-minor move inside an authored minor would be a breaking change disguised as a patch.

### 4.2 Identity and verify (`giwri-ritual`, `giwri-lore`)

As §2.4. `DocumentIdentity` gains a `normalization_schema: SchemaVersion` field taken from `document.schema_version`. `NORMALIZATION_SCHEMA` is deleted. `LoreErrorKind::UnsupportedNormalizationSchema { recorded, supported }` takes the window's rendering for `supported`. `check_derived_identity` runs the §2.4(6) sequence, and its claim comparison compares `(normalized, normalization_schema)` against the recomputation in one test.

### 4.3 CLI reporting

As §2.5. `validate_payload` and `static_topology` take the declared version from the loaded document. `static_topology` takes the document's `DocumentIdentity`, which after item 3.1 carries `normalization_schema()`, instead of reading the constant. `graph_command.rs:297` passes `loaded.identity`, and `why_execution_command/overlay.rs:60` passes the `identity` it already holds from `pinned_definition`. Only `awaken_command/consumer/explain.rs:329` lacks one: `PinnedRun` (`awaken_command/consumer.rs:2460`) gains the pinned text's identity, or at least its version. The clap help in `cli.rs` says "a 0.6 Ritual".

### 4.4 Guard against new literals (`scripts/rules-check.sh`)

`rules-check.sh` runs `python3 -I "${script_dir}/schema-literals.py" check --root "${repo_root}"`, the way its other helpers are invoked (`rules-check.sh:97`). The check fails when any tracked `*.rs` file outside the keep list contains a string literal with a `giwri_schema = "<current SCHEMA_VERSION>"` document line. The script reads the current version from `vocabulary/documents.rs`. Document literals declaring **other** versions are refusal or gating tests, such as `execute.rs:3587` (`0.3.1`), `project.rs:1534` (`0.7.0`) and `document.rs:1494` (`0.0.2`). They are version subjects and are neither flagged nor converted. After a patch bump, the previous patch's literals stay valid under the window and are not flagged either. It prints each offending location and the command that fixes it. Bare version strings, such as `"valid: schema 0.6.0"`, are not document fixtures and are not flagged. The probe owns them.

### 4.5 The conversion script: `scripts/schema-literals.py`

This is one script, with `scripts/schema-literals.test.py` as its witness. The witness runs wherever the check it witnesses runs:
  - in CI, in the "Repository rules" step of `.github/workflows/ci.yml` immediately before `rules-check.sh`, per that file's own rule that a check's witness runs in CI (`ci.yml:217-219`);
  - in the pre-commit witness machinery:
    - in `all_witnesses` in `scripts/lib/pre-commit-witnesses.sh`, the single list behind `--witness`, so `scripts/check.sh` runs it through `pre-commit.sh --all` and needs no line of its own;
    - in `witnesses_for` in the same file, for changes to `scripts/schema-literals.*` and `scripts/rules-check.sh`. Its hard-coded self-obliging list (lib lines 37–38) gets its own edit, and the lib file maps to the new witness too;
    - in `scripts/pre-commit.sh`'s runner, which invokes witnesses with `bash` (`pre-commit.sh:70` and `:104`) and dispatches `*.py` witnesses through `python3 -I`.

    `scripts/pre-commit.test.sh:115-126` pins the exact mapping output and is updated to match.

The script uses only the Python standard library and runs under `python3 -I`. It starts from the measurement lexer used for §1 (a Rust lexer that knows comments, char literals versus lifetimes, plain, raw, byte and raw-byte strings, brackets, and which macro and argument index encloses each literal). The modes are:

- **`scan [paths…]`** prints every hit with its classification: the context categories of §1, whether it is in the keep list, and the action `convert` would take. It never writes.
- **`convert [paths…]`** (default: the whole tree) rewrites every unkept literal containing a `giwri_schema = "<current SCHEMA_VERSION>"` line, by context. The rules apply **in this order**, and the first that matches wins. In particular, a plain literal that is a format string takes the named-argument rule even when it starts with the schema line. A `concat!`-built format string cannot use implicit captures like `{body}` (`ritual/tests.rs:18`), so the `concat!` rule would not compile there:

  | Context (in precedence order) | Rewrite |
  | --- | --- |
  | 1. Literal is the format string of a format-family macro (`format!` arg 0, `write!`/`writeln!` arg 1, `assert!` arg 1, `assert_eq!`/`assert_ne!` arg 2, `panic!` arg 0) | Replace the version with `{giwri_schema_version}` and append `giwri_schema_version = <P>::SCHEMA_VERSION` as the macro's last argument. A named argument shifts no positional `{}` and avoids adding imports. |
  | 2. A `concat!` that is a format string | Splice `schema_line!` or `schema_version!` into the `concat!`. The text has no braces, so the format string is unaffected. |
  | 3. Literal already inside a plain `concat!` | Splice the pieces into that `concat!`'s argument list rather than nesting another one. |
  | 4. Literal begins with exactly `giwri_schema = "V"\n` (plain or raw) | `concat!(<P>::schema_line!(), <rest as the same literal kind>)`. A raw literal keeps its hash count. A leading `\n` before the line becomes a leading `"\n"` argument. |
  | 5. Version elsewhere in the literal | Split around it: `concat!(<before>, <P>::schema_version!(), <after>)`. |

  `<P>` is `giwri_grammar` everywhere. Inside the grammar crate this resolves only in test code, because `extern crate self as giwri_grammar;` is itself `#[cfg(test)]` (`lib.rs:24-25`). The script therefore refuses a grammar-crate literal outside test code; today every such hit is test code or kept. The script checks that every touched crate depends on `giwri-grammar`, including as a dev-dependency.

  The script **refuses, and lists for a hand edit,** these cases:
  - a byte string;
  - a format string that already uses explicit positional indices (`{0}`) or already has a `giwri_schema_version` name;
  - a literal in a position that needs a literal token (an `include_str!` argument, a `match` pattern, an attribute);
  - any other context it cannot classify.

  **Value preservation is checked, not assumed.** For every rewrite, the script unescapes the old literal according to Rust's rules, including `\`-newline line continuations, which skip the following whitespace. Plain fixtures use them at `graph_command/tests.rs:922,990`, `bootstrap_runtime.rs:243`, `runtime_fixture.rs:40` and `crates/giwri-engine/tests/fail_fast_sandboxed_stop.rs:89`. It then evaluates the new expression, with the macros substituted at the current version and format templates compared with the named argument substituted. It aborts without writing if the two differ. **Idempotent:** a converted file has no remaining hit, and a second run changes nothing. The script never formats code. Run `cargo fmt --all` afterwards.
- **`check [--root DIR]`** runs the guard of §4.4 and exits 1 on any violation. The root defaults to `GIWRI_REPO_ROOT`, as `rules-check.sh` already uses (`rules-check.sh:5`), and otherwise to the repository root. `rules-check.test.sh` runs `rules-check.sh` against scratch repositories (`rules-check.test.sh:9-19`) that contain no grammar crate. When `crates/giwri-grammar/` is **absent** under the root, the check reports "no grammar crate; nothing to check" and passes. When it is **present** and `vocabulary/documents.rs` cannot be read, or yields no `schema_version!` value, the check **fails closed**.
- **`probe`** runs the perturbation of §4.6.

**Keep list.** The keep list is `scripts/schema-literals.keep`, one entry per line with a reason. An entry is either `path` (the whole file) or `path::fn_name` (one function, test, or `const` item, located by the lexer). The initial entries come from reading the code, and the probe finalizes them:
- `crates/giwri-grammar/src/vocabulary/documents.rs` (the definition);
- the schema-table and version tests in `crates/giwri-grammar/src/document.rs` (by function);
- `crates/giwri-grammar/src/worked_example.rs`, which is byte-for-byte the doc's worked example and the source of the layout goldens;
- `crates/giwri-grammar/src/project.rs::EXAMPLE` (`project.rs:564`), the doc's `giwri.toml` example, kept for the same reason;
- `crates/giwri-ritual/src/consumer_normalization/tests.rs::KITCHEN`;
- the digest-pinning tests in `crates/giwri-ritual/src/document_identity.rs` (by function);
- `crates/giwri-lore/src/lore_error.rs` and the version-message tests in `crates/giwri-lore/src/lore_store.rs` (by function);
- `spikes/` — a separate crate with no `giwri-grammar` dependency, and the source of the generated expectations.

**Rerunning after a rebase (for `plans/sandbox-home-etc-installable` and any other branch):**
1. `git rebase origin/main`. Conflicts arise only where the branch edited a line that holds or touches a converted literal. Resolve each one by keeping the branch's semantic edit; either spelling of the schema line is fine.
2. `python3 -I scripts/schema-literals.py convert` converts whatever the branch added. That branch adds one Rust document literal today (`crates/giwri-cli/src/graph_command/tests.rs`).
3. `python3 -I scripts/schema-literals.py check` must pass. `scripts/rules-check.sh` runs it anyway.
4. `cargo fmt --all`, then build and test as usual.

Never resolve a conflicted file with `git checkout --theirs`. During a rebase that takes the branch's whole file and silently drops every other change `main` made to it.

### 4.6 The perturbation probe (one-time, during this plan)

`python3 -I scripts/schema-literals.py probe` does the following:
1. Temporarily sets `schema_version!` to `0.6.1`.
2. Appends a probe row `("0.6.1", ritual 0.4.1, fault_overlay 0.0.2, project 0.3.1)`, which moves **every** domain so that any dependence shows.
3. Runs `cargo test --workspace --all-features --no-fail-fast` (honouring `CARGO_TARGET_DIR`).
4. Restores both files in a `finally` block, so an interrupted run cannot leave the edits behind. These are the **only** two edits needed, because `SCHEMA_VERSION`, `schema_line!` and `SchemaWindow::build()` all derive from `schema_version!`.
5. Prints the failing tests.

Under the probe, two things must hold:
- (a) Every literal-`0.6.0` document — examples, goldens, TOML fixtures, generated expectations, kept fixtures — must still be admitted and keep its identity. This is the end-to-end proof of §2.4(3) and §2.5, and the one place the "declared, not build" reporting is exercised with two different values.
- (b) Each failure is either an expected version-subject test (the table-pinning tests: they assert the table length and the newest row, and they fail by design), or a test whose expected value depends on a converted fixture's version.

For each failure in (b), the executor either moves that fixture to the keep list (it is a golden), or rewrites the assertion against `SCHEMA_VERSION` (for example a `.replace("0.6.0", "0.5.1")` on a converted fixture becomes `.replace(giwri_grammar::SCHEMA_VERSION, "0.5.1")`). The resulting classification is recorded in this plan under item 4.7. The probe is not a CI gate, because it is a full extra workspace build. A real patch bump is the same perturbation, and every future bump reruns it naturally.

## 5. Implementation checklist

Shared build directory for sequential work on this host: `export CARGO_TARGET_DIR=$HOME/.cache/giwri-target`. Run long gates `setsid`-detached and poll them with one `run_in_background` until-loop.

### Phase 1 — Tests first (red)

Grammar: window and rows (`crates/giwri-grammar/src/document.rs` tests unless noted)
- [ ] 1.1 T1 *(characterization, stays green)*: a document declaring `SCHEMA_VERSION` parses in both files. A document declaring the build's version with its patch plus one (derived from `SCHEMA_VERSION`, so the test survives the probe and real bumps), `0.5.1`, `0.7.0` or `1.6.0` is refused `UnsupportedSchemaVersion`, located at `giwri_schema`, in both `ConsumerRitualDocument::parse` and `ProjectConfig::parse`.
- [ ] 1.2 T2: `SchemaWindow` with synthetic build `0.6.2`: `admits` holds for `0.6.0`, `0.6.1` and `0.6.2`, and fails for `0.6.3`, `0.5.9`, `0.7.0`, `1.6.0` and `0.16.2`. With build `0.6.0` it admits only `0.6.0`.
- [ ] 1.3 T3: with a synthetic table holding distinct rows for `0.6.0` and `0.6.1` and a build at `0.6.1`, `read_schema_version_in` returns `row(0.6.0)` for a `0.6.0` document, **not** the build's row. This is the identity-preservation unit.
- [ ] 1.4 T4: a synthetic window that admits `0.6.1` but has no row for it refuses with `UnsupportedSchemaVersion`. It is the same refusal, not a panic.
- [ ] 1.5 T5: table invariants: every patch `0..=P` of the build's minor has a row; within one authored minor, each domain is non-decreasing and moves only in its patch component; the newest row is `SCHEMA_VERSION` (the existing test, kept).
- [ ] 1.6 T6: the unsupported message names the window: `0.6.0` when `P = 0`, and `0.6.0 through 0.6.2` for the synthetic build.
- [ ] 1.7 T7: `SchemaWindow::build()` renders `SCHEMA_VERSION`, and `SCHEMA_VERSION` parses. `schema_line!()` equals `format!("{SCHEMA_KEY} = \"{SCHEMA_VERSION}\"\n")`. A **compile witness** in a downstream crate's test (`giwri-ritual`) proves that `concat!(giwri_grammar::schema_line!(), "…")` and `format!("{giwri_schema_version}", giwri_schema_version = giwri_grammar::SCHEMA_VERSION)` both compile there.

Identity, verify and reporting
- [ ] 1.8 T16 (`crates/giwri-ritual/src/document_identity.rs`): `DocumentIdentity::normalization_schema()` returns the declared `SchemaVersion`. The existing test that pins `NORMALIZATION_SCHEMA` is replaced by this one.
- [ ] 1.9 T17 (`crates/giwri-ritual/src/document_normalization.rs`): the Ritual and overlay records take `ritual_schema` and `fault_overlay_schema` from `document.schemas`. Overriding `schemas` with another row changes those members and nothing else in the record. Extend the existing "the bump's whole point" test if it does not already state this.
- [ ] 1.10 T20 (`crates/giwri-lore/src/lore_store.rs`): a recorded schema of `0.6.1` (a newer patch than the build) fails with `unsupported_normalization_schema` at `:normalization_schema`. Keep the existing `0.5.1` and `9.9.9` cases. Their message now names the window.
- [ ] 1.11 T21:
  - Both sides of the verify comparison are built by one type, `DerivedClaims`. `DerivedClaims::recomputed(&identity)` carries `identity.normalization_schema()` (asserted directly), and `DerivedClaims::recorded(&revision)` carries `revision.normalization_schema()`.
  - Two claims with equal digests and schemas `0.6.0` and `0.6.1` do **not** match; identical claims do.
  - `check_derived_identity` compares exactly `recorded(..) == recomputed(..)`, so leaving the schema out of the comparison would mean leaving it out of the type, which the first assertion catches.
  - The existing mislabelled-digest test still fails at `:normalized`.
  - The end-to-end schema-only forgery test belongs to §7, with the first `0.6.1` row.
- [ ] 1.12 T23 (`crates/giwri-cli/src/validate_command.rs`, `graph_command/tests.rs`): `validate_payload(..).schema` and `static_topology(..).giwri_schema` equal the loaded document's `schema_version`. The test asserts this through the document, not through the constant.

Conversion script
- [ ] 1.13 Write `scripts/schema-literals.test.py` before the script. It covers:
  - lexer cases: comments containing quotes, `'"'` char literals versus lifetimes, `r##"…"#…"##`, escaped quotes, `b"…"`;
  - each rewrite form of §4.5 **and its precedence**: leading plain, leading raw with and without a leading newline, already inside `concat!`, mid-literal split, `format!` named-argument append (with and without a trailing comma, with nested parentheses in the arguments), `write!` argument index, `concat!` as a format string, and a `format!` string that both starts with the schema line and uses an implicit capture (`{body}`), which must take rule 1;
  - a plain literal with a `\`-newline continuation, value-checked correctly;
  - literals declaring a version other than the current one, which are left alone by both `convert` and `check`;
  - each refusal of §4.5: byte string, explicit `{0}`, `include_str!` argument, unknown context;
  - value preservation, by feeding a deliberately wrong rewrite into the checker and seeing it rejected;
  - idempotence;
  - the keep list by file and by `path::fn_name`;
  - `check` exit codes, and root handling: with no grammar crate under `--root` (the `rules-check.test.sh` scratch-repo shape, `rules-check.test.sh:9-19`) it passes; with a grammar crate whose `documents.rs` is unreadable it fails.

  Run it and see it fail, because the script does not exist.

### Phase 2 — Window and rows (green for 1.1–1.7)
- [ ] 2.1 Add `schema_version!` / `schema_line!` and derive `SCHEMA_VERSION` from the macro.
- [ ] 2.2 Add `SchemaWindow` and `admitted_schemas`, rewrite `read_schema_version` to return `row(declared)`, and update the `UnsupportedSchemaVersion` message.
- [ ] 2.3 Remove `CURRENT_SCHEMAS` if nothing else needs it. Update the module docs on `SCHEMA_TABLE` ("history, not an acceptance list") to the window rule: rows of the build's minor are selected by the declared version, and earlier rows are history.

### Phase 3 — Identity, verify, reporting (green for 1.8–1.12)
- [ ] 3.1 `DocumentIdentity` stores the declared version. Delete `NORMALIZATION_SCHEMA` and fix its readers.
- [ ] 3.2 Change `check_derived_identity` to the admitted check, then the single derived-claim comparison. `LoreErrorKind::UnsupportedNormalizationSchema` renders the window.
- [ ] 3.3 `validate_payload` and `static_topology` take the declared version. Update the `cli.rs` help text to "0.6".

### Phase 4 — Fixture conversion (green for 1.13)
- [ ] 4.1 Write `scripts/schema-literals.py` (`scan`, `convert`, `check`, `probe`) until `schema-literals.test.py` passes. Wire the **witness** into `ci.yml` and `pre-commit.sh` now (`all_witnesses`, the mapping, `.py` dispatch, `pre-commit.test.sh`). Do **not** wire `check` into `rules-check.sh` yet: `pre-commit.sh:107` runs `rules-check.sh` on every commit, so wiring it before the conversion would block the intervening commits.
- [ ] 4.2 Write `scripts/schema-literals.keep` with the initial entries of §4.5, each with its reason.
- [ ] 4.3 Run `scan` and record the counts in this item. Expect about 288 document literals to convert in about 80 files, and the byte-string case to be listed for a hand edit.
- [ ] 4.4 Run `convert`, hand-convert whatever it refused, and run `cargo fmt --all`. Commit the conversion as **one commit containing nothing else**, so a rebasing branch can see it whole.
- [ ] 4.5 Run `check` (it must pass), then wire it into `scripts/rules-check.sh` in its own commit, together with a `rules-check.test.sh` case showing that `rules-check.sh` fails when `schema-literals.py check` fails. Run the workspace tests at the real version: everything is green, since the values are byte-identical.
- [ ] 4.6 Run `probe`. Verify property (a) of §4.6 holds with no exception.
- [ ] 4.7 Classify every probe failure of type (b) here, each with its resolution (keep-list entry or assertion against `SCHEMA_VERSION`). Apply the resolutions and rerun `probe` until the only failures are the expected version-subject table tests, listed here by name.
- [ ] 4.8 Confirm the probe restored both files (`git status` clean apart from intended edits), and rerun `check`.

### Phase 5 — Documentation
- [ ] 5.1 `docs/authored-surface-schema.md`:
  - lines 3 and 5 ("the only value this build accepts") and line 23 ("This build normalizes only `0.6.0`");
  - §"Schema versions": replace "**This build accepts exactly `0.6.0`**, by equality" with the window rule of §2.1. Add the §2.3 policy (no patch row without a located refusal for each element it adds; the first gate is §7), the identity rule of §2.4(1–5) including the additive-only obligations (d) and (e), the per-domain table of §2.2, the independence of `giwri.toml` from Ritual documents, and `giwri_local_schema`'s exclusion;
  - rewrite the "history, not parser dispatch" paragraph: rows of the build's minor select per-domain versions for the declared version, and earlier rows are history;
  - correct the `0.2.1` "byte-identical" sentence: unchanged for a document keeping its declared version, and the `ritual_schema` member moves on re-declaration;
  - line 962: an exposed field needs a version change **and its gate**;
  - §"Explicitly rejected" "There are no versioned parsers": there is still one parser, and earlier patches of the minor are subsets of its grammar, not separate parsers. Equality is replaced by the window, and everything across minors stays refused.
- [ ] 5.2 `docs/definition-revision-store.md`, "Across a schema change" and the verify bullet: the window replaces "exactly one schema". Replace "always at level 3 in the `ritual` domain" with the precise statement of §2.4(5). Mark `schema_change` as planned rather than present: it is not implemented, and §7 owns it. The verify code is `unsupported_normalization_schema`, as the coordinator decided. Add the derived-claim comparison of the schema.
- [ ] 5.3 `docs/workflow-definition-lineage.md` lines 133–137:
  - "this build carries exactly one normalizer" becomes "this build normalizes every admitted patch of its minor";
  - fix the code name, and state that a revision records its document's declared version;
  - correct line 134, "identities from two schemas never collide and never match". Two `giwri_schema` versions whose rows map the same Ritual-domain version produce matching normalized Ritual identities, as rows `0.4.0`/`0.5.0` already did. Say this precisely: identities are scoped by the **per-domain** version, which is what §2.4(5) relies on.
- [ ] 5.4 `DEFERRED.md` "Cross-schema Ritual lineage and explicit schema migration": replace the `NORMALIZATION_SCHEMA` (`0.6.0`) sentence with the window. Migration across minors stays deferred, unchanged.
- [ ] 5.5 `docs/engineering-rules.md`, or the `scripts/` section the repository already uses for script documentation: name `scripts/schema-literals.py`, its modes, the keep list, the rebase recipe of §4.5, and "never hard-code a document's `giwri_schema` in a Rust fixture; use `schema_line!()`".
- [ ] 5.6 Record the §7 follow-up in `DEFERRED.md`, pointing at this plan. It lists `name_service` → `0.6.1` with its gate, the end-to-end verify forgery test, and `schema_change`. It also states the **ordering constraint**: `name_service` must move before any release, or any build used to record history, records a revision that uses it under `0.6.0`.

### Phase 6 — Validation
- [ ] 6.1 `scripts/rules-check.sh` (architecture rules, including the literal guard) and `python3 scripts/crate-dependency-check.py` as `rules-check.sh` drives it.
- [ ] 6.2 `cargo fmt --all --check`.
- [ ] 6.3 `cargo clippy --workspace --all-targets --all-features -- -D warnings -W clippy::pedantic` (or as `scripts/check.sh` invokes it).
- [ ] 6.4 `cargo test --workspace --all-features`, and `cargo test --manifest-path spikes/admission-model/Cargo.toml`, which should be unchanged.
- [ ] 6.5 `python3 -I scripts/schema-literals.test.py`, `bash scripts/rules-check.test.sh`, and `scripts/duplication.sh`. Converted fixtures change token streams; update `scripts/duplication-baseline.json` only if the judge confirms the change is mechanical.
- [ ] 6.6 `scripts/coverage.sh`: 100% lines and functions, and the documented region floor. The window has one refusal arm (T4/T1). `SchemaWindow::build()`'s `expect` is exercised by every parse.
- [ ] 6.7 `scripts/portable-check.sh` and `scripts/dylint.sh` (not run by `check.sh`).
- [ ] 6.8 Run `cargo clean` in a disposable worktree after the final gate. Set `**Status:** Complete` only when every non-deferred item is ticked.

## 6. Failure modes this plan must not introduce

- **A `0.6.0` revision stops verifying, or changes identity, on a later `0.6.x` build.** Guarded by T3, by T5's invariants, by the unchanged identity goldens (`document_identity.rs`, `consumer_normalization/tests.rs::KITCHEN`, graph goldens, `feature-loop-overlay.json`), and by probe property (a).
- **A build reports its own version as a document's version.** Guarded by T23 and by probe property (a).
- **A recorded `normalization_schema` that disagrees with its text passes verify.** Guarded by T21's pure-comparison test now, and end to end by the §7 test.
- **A patch row lands without a gate for its additions,** which would make declared versions untruthful. Guarded by the stated policy in the schema doc and by §7 bringing the first row and the first gate together. It is not mechanically guarded; that would be the framework deferred until a second gated element exists.
- **A witness that does not run where its check runs.** Guarded by wiring `schema-literals.test.py` into CI and pre-commit (4.1).
- **Conversion changes a fixture's bytes.** Guarded by the script's value-preservation check and by a green test run at the real version (4.5) before any probe.
- **A fixture whose expected values depend on the version is silently converted.** Guarded by the probe (4.6–4.7).
- **New hard-coded document literals creep back, for example from the sandbox branch.** Guarded by the rules-check `check` mode.
- **The probe leaves the tree perturbed.** Guarded by its `finally` restore and by item 4.8.

## 7. Follow-up (not executed by this plan): the first gate, `name_service` at `0.6.1`

`plans/sandbox-home-etc-installable` accepts the optional Runtime field `name_service` under `0.6.0` as an owner-approved exception, explicitly "pending a separate schema-compatibility plan". The follow-up moves it to `0.6.1` with the **smallest gate that works**. Its steps:
1. Add the row `("0.6.1", ritual 0.4.1, fault_overlay 0.0.1, project 0.3.0)` and set `schema_version!` to `0.6.1`.
2. Add `DefinitionErrorKind::RequiresSchemaVersion { required, declared }`, with CLI code `requires_schema_version`, and one located check where `name_service` is read: if the document's declared version is older than `0.6.1`, refuse at `ritual.runtime.<name>.name_service`, naming `0.6.1`. The declared version reaches that read site by the simplest route available there (for example, passing the parsed `SchemaVersion` into the Runtime parser). No reader-wide threading, registries or snapshot.
3. Tests:
   - a `0.6.0` document using `name_service` is refused at that key. This covers the check;
   - the same document declaring `0.6.1` is accepted;
   - the error message and code are pinned;
   - the end-to-end verify forgery case: a record claiming `0.6.1` over text declaring `0.6.0`, with copied digests, is refused at `:normalized`.
4. Implement `ritual status`'s documented `schema_change: { scion, working }`. That needs `RitualStatus::Tracked` (`crates/giwri-lore/src/divergence.rs:151`) to carry the working version, because `status_payload` (`ritual_command.rs:259`) receives only the status.
5. Add the `0.6.1` row note to the schema doc, remove the exception paragraph, and run `probe` as the bump's own check.

**Generalise only on the second gated element.** When a second patch-added element arrives, design a shared mechanism with two real cases in hand. The rejected first attempt is in this plan's history (commits `63fc6f54`–`1e336bb8`), together with the review findings that sank it: helper-embedded keys, ungated `of_keyword` paths, pinned error kinds, and untestable per-call-site arms.

**Ordering constraint (recorded in `DEFERRED.md`, item 5.6).** Once a revision is recorded whose text declares `0.6.0` and uses `name_service`, the gate will refuse that text, and `verify` will report it as `unidentifiable_document`. So `name_service` must move before any release, or any build used to record dogfood history, records such a revision. The alternative is to leave it at `0.6.0` permanently, accepting that "0.6.0" then means "0.6.0 as first released". That is defensible only because nothing has been publicly released, and the owner chooses (§9).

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
- No per-element gating, `RequiresSchemaVersion`, closed-table/vocabulary registry or surface snapshot; no `ritual status` `schema_change`; no move of `name_service`. All of these are §7.

## 9. Owner decisions

1. **`name_service`.** Move it to `0.6.1` behind its gate (§7, recommended), or keep it at `0.6.0` permanently. Either way, the ordering constraint in §7 applies.
2. **Which branch lands first.** If the sandbox branch lands first, this plan's executor reruns `convert` after rebasing, and that branch carries no conversion burden. If this plan lands first, the sandbox branch follows the recipe in §4.5. Both orders work.

(Settled by the coordinator on 2026-12-03: the verify code stays `unsupported_normalization_schema` and the docs follow the code; gating is trimmed to §7.)
