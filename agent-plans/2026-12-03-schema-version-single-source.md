# Plan: Pre-1.0 schema-version policy and a single source for the version in tests

**Date:** 2026-12-03
**Status:** Not Started
**Scope:** Docs: before 1.0, `giwri_schema` changes only for breaking changes. Rust test fixtures spell the version through one macro. A script converts them now and rules-check keeps them converted. The parser stays exact-match, and nothing changes in identity, verify, lore, or recorded history.
**Does not implement:** A compatibility window, gating, a bump tool, or a real version bump.

## Design

**1. Policy (docs only).** `docs/authored-surface-schema.md` §"Schema versions" gets the new rule:
- Before 1.0, an optional additive field does **not** change `giwri_schema`. A document that doesn't use the field keeps its identity, because absent elements are omitted from the record.
- Only a breaking change bumps the minor, and only then must documents be edited.
- Patch bumps for additions resume at 1.0.
- Update the comments that state the old rule: `vocabulary/documents.rs:19-22`, and `document.rs:222` and `:363`.
- Correct the verify error code to `unsupported_normalization_schema` (as in `lore_error.rs:80`) in `authored-surface-schema.md`, `definition-revision-store.md` and `workflow-definition-lineage.md:137`.
- `name_service` stays under `0.6.0` permanently. When `plans/sandbox-home-etc-installable` rebases, its "exception pending a compatibility plan" paragraph is replaced with a reference to this policy.

**2. One source.** `vocabulary/documents.rs` gains:
- `#[macro_export] macro_rules! schema_version { () => { "0.6.0" } }`;
- `schema_line!()`, defined as `concat!("giwri_schema = \"", $crate::schema_version!(), "\"\n")`;
- `SCHEMA_VERSION = schema_version!()`.

A test pins `schema_line!()` against `SCHEMA_KEY` and `SCHEMA_VERSION`.

**3. `scripts/schema-literals.py`** uses the standard library only and runs under `python3 -I`. It has a Rust lexer that understands comments, char literals versus lifetimes, plain, raw and byte strings, and which macro and argument encloses each literal.

- **`convert [paths…]`** rewrites each unkept literal that contains a `giwri_schema = "<current>"` line. The first matching rule applies:
  1. If the literal is the format string of a `format!`/`write!`/`writeln!`/`assert*!`/`panic!` call, the version becomes `{giwri_schema_version}`, and `giwri_schema_version = giwri_grammar::SCHEMA_VERSION` is appended as the call's last argument. This keeps implicit captures working, for example `ritual/tests.rs:18`.
  2. If the literal is inside `concat!`, the replacement is spliced into that `concat!`.
  3. If the literal starts with the schema line:
     - an exact line becomes `schema_line!()`;
     - a literal with one leading `\n` becomes `concat!("\n", schema_line!(), rest)`;
     - otherwise it becomes `concat!(schema_line!(), rest)`.
  4. Otherwise the literal is split around the version and `schema_version!()` is inserted.

  These cases are refused and listed for hand edits:
  - byte strings (`capture.rs:2805`);
  - explicit `{0}` arguments;
  - positions that require a literal;
  - grammar-crate production code, because `extern crate self` is test-only there (`lib.rs:24`).

  "Test code" is `rules-check.sh`'s existing rule: anything after the first top-level `#[cfg(test)]`, files named `tests.rs`, and `tests/` directories. Argument indices are modelled for `matches!`.

  Each rewrite's value is compared with the original, including `\`-newline continuations. On any mismatch nothing is written. A second run changes nothing.

  Literals that declare other versions are refusal tests and are left alone. These bare assertions are converted to `SCHEMA_VERSION` by hand:
  - `"valid: schema 0.6.0"` in `execute.rs` and `validate_command.rs:69`;
  - `graph_command/tests.rs:168`;
  - the `.replace("0.6.0", "0.5.1")` tests in `document_loading.rs:229` and `graph_command/tests.rs:675` and `:950`.

  `scripts/schema-literals.keep` lists the literals where the version is the point of the test, each with a reason:
  - `vocabulary/documents.rs`;
  - the schema-table tests in `document.rs`;
  - `worked_example.rs` and `project.rs::EXAMPLE`, which are copies of the docs;
  - the digest goldens in `document_identity.rs` and `consumer_normalization/tests.rs::KITCHEN`;
  - `spikes/`.
- **`check [--root DIR]`** exits 1 on any unconverted, unkept current-version document literal in tracked `*.rs` files.
  - The keep list is read from the script's own directory.
  - The version is read from `macro_rules! schema_version` under `--root` (default `GIWRI_REPO_ROOT`). If that macro is absent, as in the `rules-check.test.sh` scratch repos, the check passes.
  - The script's test runs `check` on the real repository and asserts that the macro was found.
  - `rules-check.sh` runs `python3 -I "${script_dir}/schema-literals.py" check --root "${repo_root}"` and collects the output into its `violations` list.

**Witnesses.** `scripts/schema-literals.test.py` loads the script by path. It runs:
- in the CI "Repository rules" step before `rules-check.sh`;
- through `all_witnesses` and `witnesses_for` in `scripts/lib/pre-commit-witnesses.sh`. Changes to the script or its keep list also oblige `rules-check.test.sh`.

`pre-commit.sh` dispatches `.py` witnesses with `python3 -I`, both in its main loop and in `--witness`. `pre-commit.test.sh:119` and `:122` are updated to match.

**Future breaking bump (recipe for `docs/engineering-rules.md`; not performed here):**
1. Change `schema_version!`, and add the `SCHEMA_TABLE` row and the doc table row.
2. Run `git grep -l '0\.6\.0' -- examples docs crates | xargs sed -i 's/0\.6\.0/0.7.0/g'`, with the real versions substituted. Review the diff, and revert the history it touches: schema-table rows, row notes, and the version-subject tests.
3. Hand-fix or re-bless the goldens. Regenerate the admission expectations with `scripts/record-admission-expectations.sh`, after editing `spikes/admission-model/src/record.rs:291`. Then run the full gate.

**Rebase recipe for `plans/sandbox-home-etc-installable`:**
1. `git rebase origin/main`. Keep the branch's semantic edits, and never resolve with `checkout --theirs`.
2. Run `convert`, then `check`, then `cargo fmt --all`.
3. Replace the exception paragraph.

## Checklist

### 1. Tests first (red)
- [ ] 1.1 Write `scripts/schema-literals.test.py` and see it fail.
  - **Lexer:** comments containing quotes, `'"'` versus lifetimes, `r##"…"#…"##`, escapes.
  - **`convert`:** every rule and its precedence, including a format string that both starts with the schema line and captures `{body}`. Also cover:
    - an exact-line literal and one with a leading newline;
    - a hit in `tests.rs` and one after `#[cfg(test)]`;
    - the `matches!` expression slot and each refusal;
    - a continuation, and other versions left alone;
    - a deliberately wrong rewrite, which the value check must reject;
    - a second run that changes nothing.
  - **`check`:** a new literal is flagged; a converted tree passes; the keep list applies by path and by item; a root without the macro passes; the real repo's macro is found.
- [ ] 1.2 Add the vocabulary test pinning `schema_line!()`, which is red because the macro does not exist yet.

### 2. Implement and convert
- [ ] 2.1 Add the macros and derive `SCHEMA_VERSION` from them, making 1.2 green.
- [ ] 2.2 Write the script and the keep list until 1.1 is green, and wire the witness into CI and pre-commit.
- [ ] 2.3 Run `convert`, hand-convert the refusals and the bare assertions, then run `cargo fmt --all`. Commit this alone. Expect about 288 literals in about 80 files, and record the real counts here.
- [ ] 2.4 Run `check`, then wire it into `rules-check.sh` with a `rules-check.test.sh` case, in its own commit. It is wired after the conversion because it judges the working tree.
- [ ] 2.5 Make the doc edits of §1, and add both recipes to `docs/engineering-rules.md`.

### 3. Validation
- [ ] 3.1 Run `scripts/rules-check.sh`, `bash scripts/rules-check.test.sh`, `python3 -I scripts/schema-literals.test.py`, `bash scripts/pre-commit.test.sh` and `scripts/duplication.sh`.
- [ ] 3.2 Run `cargo fmt --all --check`, then `cargo clippy --workspace --all-targets --all-features -- -D warnings -W clippy::pedantic`.
- [ ] 3.3 Run `cargo test --workspace --all-features`. Every value is byte-identical, so the suite must stay green.
- [ ] 3.4 Run `scripts/coverage.sh`: 100% lines and functions, and the documented region floor.
- [ ] 3.5 Run `cargo clean` if in a disposable worktree, and set Status to Complete.

## Non-goals
- No change to acceptance, the parser, identity, verify, lore, or recorded history.
- No conversion of TOML or JSON fixtures.
- No bump tool and no real bump.
