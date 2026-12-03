# Plan: Pre-1.0 schema-version policy and a single source for the version in tests

**Date:** 2026-12-03
**Status:** In Progress
**Scope:** Docs say that before 1.0 `giwri_schema` changes only for breaking changes. Rust test fixtures spell the version through one macro; a script converts them now and rules-check keeps them converted. The parser stays exact-match. Identity, verify, lore and recorded history are unchanged.
**Does not implement:** A compatibility window, gating, a bump tool, or a real version bump.

## Design

**1. Policy (docs only).** Changes to `docs/authored-surface-schema.md` §"Schema versions":
- Before 1.0, an optional additive field does **not** change `giwri_schema`. A document that does not use the field keeps its identity, because absent elements are omitted from the record.
- Only a breaking change bumps the minor, and only then must documents be edited. Patch bumps for additions resume at 1.0.

Related edits: update the comments that still state the old rule (`vocabulary/documents.rs:19-22`, `document.rs:222` and `:363`).
- Correct the verify error code to `unsupported_normalization_schema` (`lore_error.rs:80`) in `authored-surface-schema.md`, `definition-revision-store.md` and `workflow-definition-lineage.md:137`.
- `name_service` stays under `0.6.0` permanently. When `plans/sandbox-home-etc-installable` rebases, replace its "exception pending a compatibility plan" paragraph with a reference to this policy.

**2. One source.** `vocabulary/documents.rs` gains `#[macro_export] macro_rules! schema_version { () => { "0.6.0" } }` and `schema_line!()`, which is `concat!("giwri_schema = \"", $crate::schema_version!(), "\"\n")`. `SCHEMA_VERSION` becomes `schema_version!()`. A test pins `schema_line!()` against `SCHEMA_KEY` and `SCHEMA_VERSION`.

**3. `scripts/schema-literals.py`** uses the standard library only and runs under `python3 -I`. Its Rust lexer understands comments, char literals versus lifetimes, plain, raw and byte strings, and which macro and argument encloses each literal.

**`convert [paths…]`** rewrites each unkept literal that contains a `giwri_schema = "<current>"` line. The first matching rule applies:
1. **Format string of `format!`/`write!`/`writeln!`/`assert*!`/`panic!`:** replace the version with `{giwri_schema_version}` and append the argument `giwri_schema_version = giwri_grammar::SCHEMA_VERSION`. This keeps implicit captures working (`ritual/tests.rs:18`).
2. **Inside `concat!`:** splice into that `concat!`.
3. **Starts with the schema line:** an exact line becomes `schema_line!()`, a leading `\n` becomes `concat!("\n", schema_line!(), rest)`, and anything else becomes `concat!(schema_line!(), rest)`.
4. **Otherwise:** split around the version and insert `schema_version!()`.

`convert` refuses, listing each for a hand edit, byte strings (`capture.rs:2805`), explicit `{0}` arguments, positions that require a literal, and grammar-crate production code, where `extern crate self` is test-only (`lib.rs:24`).

What counts as test code follows `rules-check.sh`'s existing rule: anything after the first top-level `#[cfg(test)]`, a `tests.rs` file, or a `tests/` directory. Argument positions are modelled for `matches!` as well.

Each rewrite's value is compared with the original, including `\`-newline continuations; if any differs, nothing is written. A second run changes nothing. Literals declaring other versions are refusal tests and are left alone.

Bare assertions are converted to `SCHEMA_VERSION` by hand: `"valid: schema 0.6.0"` in `execute.rs` and `validate_command.rs:69`, `graph_command/tests.rs:168`, and the `.replace("0.6.0", "0.5.1")` tests at `document_loading.rs:229` and `graph_command/tests.rs:675`/`:950`.

**Keep list.** `scripts/schema-literals.keep` names literals where the version is the point, each with a reason: `vocabulary/documents.rs`, the schema-table tests in `document.rs`, the doc copies `worked_example.rs` and `project.rs::EXAMPLE`, the digest goldens in `document_identity.rs` and `consumer_normalization/tests.rs::KITCHEN`, and `spikes/`.

**`check [--root DIR]`** exits 1 on any unconverted, unkept current-version document literal in a tracked `*.rs` file. The keep list is read from the script's own directory. The version is read from `macro_rules! schema_version` under `--root` (default `GIWRI_REPO_ROOT`); if that macro is absent, as in the `rules-check.test.sh` scratch repos, the check passes, and the script's own test asserts the macro is found in the real repo. `rules-check.sh` runs `python3 -I "${script_dir}/schema-literals.py" check --root "${repo_root}"` and adds the output to its `violations` list.

**Witnesses.** `scripts/schema-literals.test.py` loads the script by path. It runs in the CI "Repository rules" step before `rules-check.sh`, and through `all_witnesses` and `witnesses_for` in `scripts/lib/pre-commit-witnesses.sh`; changes to the script or its keep list also oblige `rules-check.test.sh`. `pre-commit.sh` dispatches `.py` witnesses with `python3 -I`, both in its main loop and in `--witness`, and `pre-commit.test.sh:119` and `:122` are updated to match.

**Future breaking bump.** This recipe goes in `docs/engineering-rules.md`; it is not performed here.
1. Change `schema_version!`, then add the `SCHEMA_TABLE` row and the doc's table row.
2. Run `git grep -l '0\.6\.0' -- examples docs crates | xargs sed -i 's/0\.6\.0/0.7.0/g'` with the real versions. Review the diff, and revert anything that is history: table rows, row notes, and version-subject tests.
3. Hand-fix or re-bless the goldens. Edit `spikes/admission-model/src/record.rs:291` and rerun `scripts/record-admission-expectations.sh`. Run the full gate.

**Rebase of `plans/sandbox-home-etc-installable`:** `git rebase origin/main` (keep the branch's semantic edits; never resolve with `checkout --theirs`), then `convert`, `check`, `cargo fmt --all`, and replace the exception paragraph.

## Checklist

### 1. Tests first (red)
- [x] 1.1 Write `scripts/schema-literals.test.py` and see it fail.
  - **Lexer:** comments containing quotes, `'"'` versus lifetimes, `r##"…"#…"##`, escapes.
  - **`convert`:** each rule and its precedence, including a format string that starts with the schema line and captures `{body}`. Also: the exact-line and leading-newline cases; hits in a `tests.rs` file and after a `#[cfg(test)]`; the `matches!` expression slot; each refusal; a continuation; other versions left alone; a wrong rewrite rejected by the value check; a second run that changes nothing.
  - **`check`:** a new literal is flagged; a converted tree passes; the keep list applies by path and by item; a root without the macro passes; the real repo's macro is found.
- [x] 1.2 Add the vocabulary test pinning `schema_line!()`. It is red until the macro exists.

### 2. Implement and convert
- [x] 2.1 Add the macros and derive `SCHEMA_VERSION` from them (makes 1.2 green).
- [x] 2.2 Write the script and the keep list until 1.1 is green. Wire the witness into CI and pre-commit.
- [x] 2.3 Run `convert`, hand-convert the refused cases and the bare assertions, and run `cargo fmt --all`. Commit this alone. Done: `convert` rewrote 282 literals in 77 files and refused one byte string (`capture.rs:2805`, hand-converted); 11 bare assertions were converted by hand, including `normalization_schema` checks in `revision_tests.rs`, `why_workflow_history.rs` and `lore_store.rs`; workspace tests green.
- [x] 2.4 Run `check`, then wire it into `rules-check.sh` with a `rules-check.test.sh` case, in its own commit. This must come after the conversion because `check` judges the working tree.
- [ ] 2.5 Make the doc edits of §1, and add both recipes to `docs/engineering-rules.md`.

### 3. Validation
- [ ] 3.1 Run `scripts/rules-check.sh`, `bash scripts/rules-check.test.sh`, `python3 -I scripts/schema-literals.test.py`, `bash scripts/pre-commit.test.sh` and `scripts/duplication.sh`.
- [ ] 3.2 Run `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --all-features -- -D warnings -W clippy::pedantic`.
- [ ] 3.3 Run `cargo test --workspace --all-features`. Values are byte-identical, so the suite must stay green.
- [ ] 3.4 Run `scripts/coverage.sh`: 100% lines and functions, and the documented region floor.
- [ ] 3.5 Run `cargo clean` if this is a disposable worktree, then set Status to Complete.

## Non-goals
- No change to acceptance, the parser, identity, verify, lore or recorded history.
- No conversion of TOML or JSON fixtures.
- No bump tool, and no real bump.
