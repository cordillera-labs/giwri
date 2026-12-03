# Plan: Pre-1.0 schema-version policy and one source for the version in tests

**Date:** 2026-12-03
**Status:** Not Started
**Scope:** Before 1.0, `giwri_schema` changes only for breaking surface changes. The parser stays exact-match, and no identity, verify or lore code changes. Rust test fixtures stop hard-coding the version. One script converts them now, keeps them converted, and makes a future breaking bump a one-command rewrite of the remaining literal files.
**Does not implement:** A compatibility window, per-element gating, any identity or verify change, a migration command, or a real version bump.

## Design

**1. Policy (docs only).** `docs/authored-surface-schema.md` §"Schema versions" says:
- Before 1.0, an optional additive field does **not** change `giwri_schema`. A document that does not use the field keeps its identity, because the encoder omits absent elements.
- Only a breaking change bumps the version (the minor), and only then must documents be edited.
- Patch bumps for additive changes resume at 1.0.
- The "accepts exactly" and "no versioned parsers" statements stand.

The same edit corrects the doc's claim that `verify` reports `unsupported_schema_version`: the code reports `unsupported_normalization_schema` (`crates/giwri-lore/src/lore_error.rs:80`). That correction also goes into `docs/definition-revision-store.md` (verify bullet) and `docs/workflow-definition-lineage.md:137`.

`name_service` (branch `plans/sandbox-home-etc-installable`) stays under `0.6.0` permanently. That branch's "owner-approved exception … pending a separate schema-compatibility plan" paragraph is replaced by a one-line reference to this policy when that branch rebases.

**2. One source for the version.**
- `crates/giwri-grammar/src/vocabulary/documents.rs` gains:
  - `#[macro_export] macro_rules! schema_version { () => { "0.6.0" } }`;
  - `schema_line!()`, defined as `concat!("giwri_schema = \"", $crate::schema_version!(), "\"\n")`;
  - `pub const SCHEMA_VERSION: &str = schema_version!();`.
- A vocabulary test pins `schema_line!()` against `SCHEMA_KEY` and `SCHEMA_VERSION`.

**3. `scripts/schema-literals.py`.** Standard library only, run with `python3 -I`. Its Rust lexer handles comments, char literals versus lifetimes, plain, raw and byte strings, and the macro and argument index that encloses each literal. It has three modes.

- **`convert [paths…]`** rewrites each string literal that contains a `giwri_schema = "<SCHEMA_VERSION>"` line, unless the literal is in the keep list. The rewrite depends on context, and the first matching rule wins:
  1. **Format-string argument of `format!`/`write!`/`writeln!`/`assert*!`/`panic!`** (by argument index): the version becomes `{giwri_schema_version}`, and `giwri_schema_version = giwri_grammar::SCHEMA_VERSION` is appended as the last argument. This preserves implicit captures such as `{body}` (`crates/giwri-grammar/src/ritual/tests.rs:18`).
  2. **Already inside `concat!`** (including a `concat!` used as a format string): splice the parts into that `concat!`.
  3. **Starts with the schema line** (plain or raw, with or without one leading newline): `concat!(giwri_grammar::schema_line!(), <rest>)`.
  4. **Otherwise:** split the literal around the version and insert `giwri_grammar::schema_version!()`.

  It **refuses**, listing each case for hand editing:
  - byte strings (`crates/giwri-engine/src/capture.rs:2805`);
  - explicit positional indices such as `{0}`;
  - literal-only positions (`include_str!`, patterns, attributes);
  - any literal in grammar-crate production code, where `extern crate self as giwri_grammar` is test-only (`lib.rs:24`).

  **Value-preserving:** each rewrite's value is evaluated, honouring `\`-newline continuations, and compared with the original. On any mismatch the script writes nothing. **Idempotent:** a converted tree has no hits.

  Literals that declare **other** versions are left alone; they are refusal tests.

  The keep list `scripts/schema-literals.keep` (entries are `path` or `path::item`, each with a reason) holds literals where the version is the point:
  - `crates/giwri-grammar/src/vocabulary/documents.rs`;
  - the schema-table tests in `crates/giwri-grammar/src/document.rs`;
  - `crates/giwri-grammar/src/worked_example.rs` and `crates/giwri-grammar/src/project.rs::EXAMPLE` (byte-for-byte copies of the docs);
  - the digest goldens in `crates/giwri-ritual/src/document_identity.rs` and `crates/giwri-ritual/src/consumer_normalization/tests.rs::KITCHEN`;
  - the version-message tests in `crates/giwri-lore/src/lore_error.rs` and `crates/giwri-lore/src/lore_store.rs`;
  - `spikes/`.
- **`check [--root DIR]`** exits 1 on any unconverted, unkept `<SCHEMA_VERSION>` document literal in tracked `*.rs` files. The root defaults to `GIWRI_REPO_ROOT`. When the root has no `crates/giwri-grammar/`, as in the `rules-check.test.sh` scratch repositories, the check passes. When that crate is present but `schema_version!` cannot be read, the check fails.
  - `scripts/rules-check.sh` runs `python3 -I "${script_dir}/schema-literals.py" check --root "${repo_root}"`.
- **`bump OLD NEW`** rewrites whole lines of exactly `giwri_schema = "OLD"` to `NEW`, and touches only the files named in `scripts/schema-literals.bump`:
  - `examples/**/*.toml`;
  - `crates/giwri-cli/tests/fixtures/*.toml`;
  - the TOML blocks of `docs/authored-surface-schema.md`;
  - `crates/giwri-ritual/src/admission_conformance/reference_model_expectations.toml` and its generator line `spikes/admission-model/src/record.rs:291`;
  - the kept doc-copy Rust literals;
  - `scripts/desktop-screenshot.sh`.

  Prose, inline mentions, table rows and `agent-plans/` are never touched, so recorded history stays as written.

  It refuses when `OLD == NEW` or when no target contains `OLD`, and running it a second time changes nothing.

**Breaking-bump recipe** (written into `docs/engineering-rules.md`; not performed here):
1. Edit `schema_version!`, and add the row to `SCHEMA_TABLE` and the doc table.
2. Run `python3 -I scripts/schema-literals.py bump OLD NEW`.
3. Re-bless the goldens (graph and overlay JSON, digest goldens).
4. Fix the version-subject tests that the test run names.

**Rebase recipe for `plans/sandbox-home-etc-installable`:**
1. `git rebase origin/main`. Resolve conflicts by keeping the branch's semantic edits. Never resolve them with `checkout --theirs`.
2. Run `convert`, then `check`.
3. `cargo fmt --all`.
4. Replace the exception paragraph per §1.

**Witnesses.** `scripts/schema-literals.test.py` is added to the CI "Repository rules" step before `rules-check.sh` (`.github/workflows/ci.yml:193-208`). It is also added to `all_witnesses` and `witnesses_for` in `scripts/lib/pre-commit-witnesses.sh`, with `.py` dispatch in the `pre-commit.sh` runner and `scripts/pre-commit.test.sh` updated to match.

## Checklist

### 1. Tests first (red)
- [ ] 1.1 Write `scripts/schema-literals.test.py`, then run it and watch it fail:
  - **Lexer edge cases:** quotes inside comments, `'"'` versus lifetimes, `r##"…"#…"##`, escapes.
  - **`convert`:** every rule above and its precedence, including a `format!` string that both starts with the schema line and uses an implicit capture. Also each refusal, a `\`-newline continuation, and other-version literals left alone. A deliberately wrong rewrite must be rejected by the value check. Converting a second time must change nothing.
  - **`check`:** a new literal is flagged; a converted tree passes; the keep list applies by path and by item; and the root rules above hold.
  - **`bump`:** on a scratch copy holding every target kind, plus decoys (a doc table row, an inline prose mention, another version, a file under `agent-plans/`), only the declared lines change. A second run changes nothing, and `OLD == NEW` or a missing `OLD` is refused.
- [ ] 1.2 Add the vocabulary test pinning `schema_line!()` (red: the macro does not exist).

### 2. Implement and convert
- [ ] 2.1 Add the macros and derive `SCHEMA_VERSION` from them (1.2 green).
- [ ] 2.2 Write the script and keep and bump lists until 1.1 is green. Wire the witness into CI and pre-commit.
- [ ] 2.3 Run `convert`, hand-convert the refused cases, and run `cargo fmt --all`. Commit this alone. Expect about 288 literals in about 80 files; record the actual counts here.
- [ ] 2.4 Run `check`, then wire it into `rules-check.sh` with a `rules-check.test.sh` case, in a separate commit. If it were wired before the conversion, the pre-commit hook would block the conversion commit.
- [ ] 2.5 Make the doc edits of §1, and write the two recipes into `docs/engineering-rules.md`.

### 3. Validation
- [ ] 3.1 `scripts/rules-check.sh`, `bash scripts/rules-check.test.sh`, `python3 -I scripts/schema-literals.test.py`, `bash scripts/pre-commit.test.sh` and `scripts/duplication.sh`.
- [ ] 3.2 `cargo fmt --all --check`.
- [ ] 3.3 `cargo clippy --workspace --all-targets --all-features -- -D warnings -W clippy::pedantic`.
- [ ] 3.4 `cargo test --workspace --all-features`. Every value is byte-identical, so every test stays green.
- [ ] 3.5 `scripts/coverage.sh`: 100% lines and functions, plus the documented region floor. The macros add no runtime code.
- [ ] 3.6 Run `cargo clean` if in a disposable worktree. Set Status to Complete once every item is ticked.

## Non-goals
- No change to acceptance, the parser, identity, `verify`, lore or recorded history.
- No conversion of TOML or JSON files, which `bump` maintains instead.
- No real bump.
