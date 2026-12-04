#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
check_script="${script_dir}/rules-check.sh"
tmp_dir="$(mktemp -d)"
trap 'rm -rf "${tmp_dir}"' EXIT

repo="${tmp_dir}/repo"
mkdir -p "${repo}/crates/demo/src/formatters"
git init -q "${repo}"
git -C "${repo}" config user.email test@example.invalid
git -C "${repo}" config user.name 'GIWRI rule challenge'

printf 'pub fn format_id() {}\n' > "${repo}/crates/demo/src/formatters/id.rs"
printf 'pub fn utilization() {}\n' > "${repo}/crates/demo/src/utilization.rs"
git -C "${repo}" add .

GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

printf 'pub fn nope() {}\n' > "${repo}/crates/demo/src/utils.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: utils.rs was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"crates/demo/src/utils.rs"* ]]; then
    echo 'rules-check test failed: utils.rs diagnostic did not name the path' >&2
    exit 1
fi

git -C "${repo}" rm -q --cached crates/demo/src/utils.rs
rm "${repo}/crates/demo/src/utils.rs"
mkdir -p "${repo}/crates/demo/src/helpers"
printf 'pub fn nope() {}\n' > "${repo}/crates/demo/src/helpers/mod.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: helpers/ was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"generic module component 'helpers' is forbidden"* ]]; then
    echo 'rules-check test failed: helpers diagnostic was not specific' >&2
    exit 1
fi

git -C "${repo}" rm -q --cached crates/demo/src/helpers/mod.rs
rm -rf "${repo}/crates/demo/src/helpers"

# The generic-name ban also reaches a crate directory itself, not only its
# modules: a crate named after one of the attractor words is exactly the
# vague dumping-ground name the module check already forbids one level down.
mkdir -p "${repo}/crates/giwri-manager/src"
printf '[package]\nname = "giwri-manager"\n' > "${repo}/crates/giwri-manager/Cargo.toml"
printf 'pub fn nope() {}\n' > "${repo}/crates/giwri-manager/src/lib.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: a giwri-manager crate was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"generic crate name 'manager' is forbidden"* ]]; then
    echo 'rules-check test failed: giwri-manager diagnostic was not specific' >&2
    exit 1
fi
git -C "${repo}" rm -q --cached crates/giwri-manager/Cargo.toml crates/giwri-manager/src/lib.rs
rm -rf "${repo}/crates/giwri-manager"

# An ordinary crate name must still pass: the ban targets the attractor
# words, not crates in general.
mkdir -p "${repo}/crates/giwri-widgets/src"
printf '[package]\nname = "giwri-widgets"\n' > "${repo}/crates/giwri-widgets/Cargo.toml"
printf 'pub fn ok() {}\n' > "${repo}/crates/giwri-widgets/src/lib.rs"
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null
git -C "${repo}" rm -q --cached crates/giwri-widgets/Cargo.toml crates/giwri-widgets/src/lib.rs
rm -rf "${repo}/crates/giwri-widgets"

# The attractor family added alongside the original util/helper words must
# be rejected as a module component too.
printf 'pub fn nope() {}\n' > "${repo}/crates/demo/src/common.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: common.rs was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"generic module component 'common' is forbidden"* ]]; then
    echo 'rules-check test failed: common.rs diagnostic was not specific' >&2
    exit 1
fi
git -C "${repo}" rm -q --cached crates/demo/src/common.rs
rm "${repo}/crates/demo/src/common.rs"

# The banned VCS-derived persistence verb must still be rejected in ordinary
# GIWRI prose, even after the third-party API exemption exists. The verb is
# built from parts here so this fixture file does not itself trip the check.
banned_vcs_verb="com""mit"
printf '// preserve the record and %s it once finalized\n' "${banned_vcs_verb}" \
    > "${repo}/crates/demo/src/prose.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: prose VCS verb was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"deprecated VCS-derived persistence terminology"* ]]; then
    echo 'rules-check test failed: prose VCS verb diagnosis was not the expected one' >&2
    exit 1
fi

git -C "${repo}" rm -q --cached crates/demo/src/prose.rs
rm "${repo}/crates/demo/src/prose.rs"

# A third-party API's own finalize-call method (e.g. a redb/rusqlite
# transaction) is exempt: it is mechanically recognizable as `.<verb>(`.
printf 'pub fn finalize(tx: Transaction) -> Result<()> {\n    tx.commit()\n}\n' \
    > "${repo}/crates/demo/src/store_txn.rs"
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

git -C "${repo}" rm -q --cached crates/demo/src/store_txn.rs
rm "${repo}/crates/demo/src/store_txn.rs"

# The uppercase SQL keyword form of the verb inside a string literal is also
# exempt, as long as it is not otherwise adjacent to GIWRI prose.
printf 'pub const FINALIZE_SQL: &str = "COMMIT;";\n' > "${repo}/crates/demo/src/store_sql.rs"
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

git -C "${repo}" rm -q --cached crates/demo/src/store_sql.rs
rm "${repo}/crates/demo/src/store_sql.rs"

# An allowed spelling never waives the rest of its line. A third-party method
# call beside GIWRI prose using the verb is still a violation, and so is the
# SQL keyword beside such prose: the exemption masks the permitted occurrence
# and the residue of the line is scanned exactly like any other line.
printf 'tx.%s(); // %s the authoritative record\n' "${banned_vcs_verb}" "${banned_vcs_verb}" \
    > "${repo}/crates/demo/src/mixed_method.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: a method exemption waived prose on the same line' >&2
    exit 1
fi
if [[ "${output}" != *"crates/demo/src/mixed_method.rs"* ]]; then
    echo 'rules-check test failed: mixed method line diagnostic did not name the path' >&2
    exit 1
fi
git -C "${repo}" rm -q --cached crates/demo/src/mixed_method.rs
rm "${repo}/crates/demo/src/mixed_method.rs"

# The widened scan (CI docs-only fast-path plan, checklist §2) must reach
# CLAUDE.md and FUTURE_SCALING_CONCERNS.md, and docs/*.md must already reach a
# subdirectory (the default git pathspec's `*` crosses `/`) so nobody widens
# it to `docs/**/*.md` later and turns the scan off. agent-plans/ stays a
# deliberately unscanned third class.
printf '# notes\n\n%s the record\n' "${banned_vcs_verb}" > "${repo}/CLAUDE.md"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: the banned verb in CLAUDE.md was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"CLAUDE.md"* ]]; then
    echo 'rules-check test failed: CLAUDE.md diagnostic did not name the path' >&2
    exit 1
fi
git -C "${repo}" rm -q --cached CLAUDE.md
rm "${repo}/CLAUDE.md"

printf '# notes\n\n%s the record\n' "${banned_vcs_verb}" > "${repo}/FUTURE_SCALING_CONCERNS.md"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: the banned verb in FUTURE_SCALING_CONCERNS.md was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"FUTURE_SCALING_CONCERNS.md"* ]]; then
    echo 'rules-check test failed: FUTURE_SCALING_CONCERNS.md diagnostic did not name the path' >&2
    exit 1
fi
git -C "${repo}" rm -q --cached FUTURE_SCALING_CONCERNS.md
rm "${repo}/FUTURE_SCALING_CONCERNS.md"

# The root-level scan is a glob, not a list of names: a markdown file added at
# the repository root later is in scope the day it appears, with nobody having
# to remember to name it. This fixture is the file nobody thought of.
printf '# notes\n\n%s the record\n' "${banned_vcs_verb}" > "${repo}/SOMETHING.md"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: the banned verb in a new root-level SOMETHING.md was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"SOMETHING.md"* ]]; then
    echo 'rules-check test failed: SOMETHING.md diagnostic did not name the path' >&2
    exit 1
fi
git -C "${repo}" rm -q --cached SOMETHING.md
rm "${repo}/SOMETHING.md"

mkdir -p "${repo}/docs/sub"
printf '# notes\n\n%s the record\n' "${banned_vcs_verb}" > "${repo}/docs/sub/x.md"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: the banned verb in docs/sub/x.md was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"docs/sub/x.md"* ]]; then
    echo 'rules-check test failed: docs/sub/x.md diagnostic did not name the path' >&2
    exit 1
fi
git -C "${repo}" rm -q --cached docs/sub/x.md
rm -rf "${repo}/docs/sub"

mkdir -p "${repo}/agent-plans"
printf '# plan\n\n%s the record\n' "${banned_vcs_verb}" > "${repo}/agent-plans/x.md"
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null
git -C "${repo}" rm -q --cached agent-plans/x.md
rm -rf "${repo}/agent-plans"
git -C "${repo}" add .

printf 'const SQL: &str = "%s;"; // %s project state\n' "${banned_vcs_verb^^}" "${banned_vcs_verb}" \
    > "${repo}/crates/demo/src/mixed_sql.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: an SQL exemption waived prose on the same line' >&2
    exit 1
fi
if [[ "${output}" != *"crates/demo/src/mixed_sql.rs"* ]]; then
    echo 'rules-check test failed: mixed SQL line diagnostic did not name the path' >&2
    exit 1
fi
git -C "${repo}" rm -q --cached crates/demo/src/mixed_sql.rs
rm "${repo}/crates/demo/src/mixed_sql.rs"

# Two allowed spellings on one line stay allowed: masking is repeated until
# no permitted occurrence remains, so a line is judged by its residue alone.
printf 'const SQL: &str = "%s; %s;";\n' "${banned_vcs_verb^^}" "${banned_vcs_verb^^}" \
    > "${repo}/crates/demo/src/double_sql.rs"
printf 'pub fn finalize(a: T, b: T) { a.%s(); b.%s(); }\n' "${banned_vcs_verb}" "${banned_vcs_verb}" \
    > "${repo}/crates/demo/src/double_method.rs"
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null
git -C "${repo}" rm -q --cached crates/demo/src/double_sql.rs crates/demo/src/double_method.rs
rm "${repo}/crates/demo/src/double_sql.rs" "${repo}/crates/demo/src/double_method.rs"
git -C "${repo}" add .

# --- The authored grammar has one home ---------------------------------------
#
# Both rules below read a file's production region — everything above its first
# top-level `#[cfg(test)]` — so these fixtures establish that boundary as much
# as the rules that stand on it.
mkdir -p "${repo}/crates/giwri-grammar/src/vocabulary"

# A read that spells its authored key is a violation, and the diagnostic names
# the line.
printf 'fn parse(r: &mut R) { let _ = r.required("command"); }\n' \
    > "${repo}/crates/giwri-grammar/src/probe.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: a literal authored key at a read site was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"crates/giwri-grammar/src/probe.rs:1"* ]]; then
    echo 'rules-check test failed: the literal-key diagnostic did not name the line' >&2
    exit 1
fi

# The same call below the file's first top-level `#[cfg(test)]` is test code
# and is not scanned.
printf 'fn parse(r: &mut R) { let _ = r.required(KEY); }\n#[cfg(test)]\nmod tests {\n    fn t(r: &mut R) { let _ = r.required("command"); }\n}\n' \
    > "${repo}/crates/giwri-grammar/src/probe.rs"
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

# An indented `#[cfg(test)]` is an inner attribute of something else and does
# not open the file's test region, so a violation beneath it is still a
# violation. This is what makes the boundary "the file's first *top-level*
# test module" rather than "the first occurrence of the string".
printf 'mod inner {\n    #[cfg(test)]\n    const X: u8 = 0;\n}\nfn parse(r: &mut R) { let _ = r.required("command"); }\n' \
    > "${repo}/crates/giwri-grammar/src/probe.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: an indented cfg(test) ended the production region' >&2
    exit 1
fi

# rustfmt wraps a call whose line would exceed the width limit, putting the
# key literal on its own line. The read site is the same read site, so the
# scan must follow the call across the wrap rather than stopping at the
# physical line.
printf 'fn parse(r: &mut R) {\n    let _ = r.required(\n        "some-longer-key-name",\n    );\n}\n' \
    > "${repo}/crates/giwri-grammar/src/probe.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: a rustfmt-wrapped literal authored key was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"crates/giwri-grammar/src/probe.rs:2"* ]]; then
    echo 'rules-check test failed: the wrapped-key diagnostic did not name the call line' >&2
    exit 1
fi

# A wrapped call whose argument is a constant is the correct shape and must
# stay accepted: the wrap itself is not the violation.
printf 'fn parse(r: &mut R) {\n    let _ = r.required(\n        vocabulary::SOME_LONGER_KEY,\n    );\n}\n' \
    > "${repo}/crates/giwri-grammar/src/probe.rs"
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

# A file that is nothing but a test module — `tests.rs`, or anything under a
# `tests/` directory — is test code throughout, because it carries no
# `#[cfg(test)]` line of its own to cut at.
rm "${repo}/crates/giwri-grammar/src/probe.rs"
mkdir -p "${repo}/crates/giwri-grammar/src/parser"
printf 'fn t(r: &mut R) { let _ = r.required("command"); }\n' \
    > "${repo}/crates/giwri-grammar/src/parser/tests.rs"
git -C "${repo}" add -A .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

# The vocabulary module is where the authored keys are defined, so it is exempt
# from both rules.
rm "${repo}/crates/giwri-grammar/src/parser/tests.rs"
printf 'pub const COMMAND: &str = "command";\npub const PROJECT_MANIFEST: &str = "giwri.toml";\nfn probe(r: &mut R) { let _ = r.required("command"); }\n' \
    > "${repo}/crates/giwri-grammar/src/vocabulary/documents.rs"
git -C "${repo}" add -A .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

# The manifest's name is a document fact with one home. Code anywhere in the
# workspace that spells it is a violation...
printf 'const MARKER: &str = "giwri.toml";\n' > "${repo}/crates/demo/src/marker.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: a re-spelled project manifest name was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"crates/demo/src/marker.rs:1"* ]]; then
    echo 'rules-check test failed: the manifest diagnostic did not name the line' >&2
    exit 1
fi

# ...but prose may name it. The manifest is described in doc comments all over
# the tree, and a rule that forbade that would forbid explaining the surface.
printf '//! The giwri.toml this writes is the marker.\n/// Reads giwri.toml.\nconst MARKER: &str = PROJECT_MANIFEST;\n' \
    > "${repo}/crates/demo/src/marker.rs"
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

# The comment mask must not mistake the `//` of a URL scheme for a comment
# opener: a manifest name embedded in a string literal is code, and truncating
# the line at `https:` would hide exactly the re-spelling this rule exists to
# catch.
printf 'const DOCS: &str = "https://example.com/giwri.toml";\n' \
    > "${repo}/crates/demo/src/marker.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: a manifest name inside a URL literal was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"crates/demo/src/marker.rs:1"* ]]; then
    echo 'rules-check test failed: the URL-literal diagnostic did not name the line' >&2
    exit 1
fi

# Block comments are prose too. A `/* ... */` mention — on one line or spread
# across several — is not a re-spelling, and flagging it would fail the build
# over an explanation.
printf '/* see giwri.toml for the schema */\nconst MARKER: &str = PROJECT_MANIFEST;\n/*\n * The giwri.toml at the project root.\n */\nfn probe() {}\n' \
    > "${repo}/crates/demo/src/marker.rs"
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

git -C "${repo}" rm -q --cached crates/demo/src/marker.rs crates/giwri-grammar/src/vocabulary/documents.rs
rm -rf "${repo}/crates/demo/src/marker.rs" "${repo}/crates/giwri-grammar" 
git -C "${repo}" add -A .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

# `giwri-threshold` is the operating-system boundary crate, and its whole
# position depends on depending on no GIWRI crate at all. The rule reads every
# dependency table, including a target-gated one and a `dev-dependencies`, and
# it reads the package a renamed key actually resolves to — a ban a rename
# walks past is not a ban.
mkdir -p "${repo}/crates/giwri-threshold"
cat > "${repo}/crates/giwri-threshold/Cargo.toml" <<'THRESHOLD'
[package]
name = "giwri-threshold"

# Prose may name a GIWRI crate: this manifest explains why `giwri-sandbox`
# declares its edge unconditionally, and an explanation is not a dependency.
[dependencies]
nix = { version = "0.31" }

[dev-dependencies]
tempfile = { version = "3" }
THRESHOLD
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

printf 'giwri-domain = { path = "../giwri-domain" }
' \
    >> "${repo}/crates/giwri-threshold/Cargo.toml"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: a GIWRI dev-dependency on the boundary crate was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"[dev-dependencies] names giwri-domain"* ]]; then
    echo 'rules-check test failed: the boundary-crate diagnostic did not name the table and crate' >&2
    exit 1
fi

# A target-gated table is a dependency table, and a renamed key is still the
# package it names. Both forms are how the ban would be walked past by accident
# rather than on purpose.
cat > "${repo}/crates/giwri-threshold/Cargo.toml" <<'THRESHOLD'
[package]
name = "giwri-threshold"

[target.'cfg(target_os = "linux")'.dependencies]
posix = { package = "nix", version = "0.31" }
elaboration = { package = "giwri-ritual", path = "../giwri-ritual" }
THRESHOLD
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: a renamed GIWRI dependency in a gated table was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"names giwri-ritual"* ]]; then
    echo 'rules-check test failed: the renamed-dependency diagnostic did not name the package' >&2
    exit 1
fi

# A `{ workspace = true }` entry carries no package name of its own: Cargo
# resolves it, and any `package =` redirection, from the workspace root
# manifest's own `[workspace.dependencies]` table. A checker that only ever
# reads the member manifest's own table entry would see no `package` key on
# this dict and fall back to the key name `alias`, which does not start with
# `giwri-`/`giwri_` — walking straight past the ban this fixture's root
# manifest sets up.
cat > "${repo}/crates/giwri-threshold/Cargo.toml" <<'THRESHOLD'
[package]
name = "giwri-threshold"

[dependencies]
alias = { workspace = true }
THRESHOLD
cat > "${repo}/Cargo.toml" <<'MANIFEST'
[workspace]
members = ["crates/*"]

[workspace.dependencies]
alias = { package = "giwri-domain", path = "crates/giwri-domain" }
MANIFEST
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: a workspace-inherited alias of giwri-domain was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"names giwri-domain"* ]]; then
    echo 'rules-check test failed: the workspace-inherited alias diagnostic did not name the package' >&2
    exit 1
fi

git -C "${repo}" rm -q --cached Cargo.toml
rm "${repo}/Cargo.toml"

# A threshold manifest that is not valid TOML at all must fail the check
# loudly, naming the parse failure, rather than silently reading as "no
# violations found" because the parser's own stdout came back empty.
cat > "${repo}/crates/giwri-threshold/Cargo.toml" <<'THRESHOLD'
this is not valid TOML at all { [
THRESHOLD
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: a malformed giwri-threshold manifest was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"could not be parsed as TOML"* ]]; then
    echo 'rules-check test failed: the malformed-manifest diagnostic did not name the parse failure' >&2
    exit 1
fi

# An unexpected crash in crate-dependency-check.py itself — as opposed to
# a violation, or a manifest it recognizes as malformed and reports on — must
# fail rules-check.sh loudly rather than being folded into `|| true` on a
# process substitution, which would leave the invariant silently unevaluated.
# A root Cargo.toml that is a directory rather than a file raises
# IsADirectoryError, which the script does not treat as a parse failure to
# report and exits 0 for — the exception propagates, giving a nonzero exit.
cat > "${repo}/crates/giwri-threshold/Cargo.toml" <<'THRESHOLD'
[package]
name = "giwri-threshold"
THRESHOLD
mkdir -p "${repo}/Cargo.toml"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: a crashing crate-dependency-check.py was silently accepted' >&2
    exit 1
fi
if [[ "${output}" != *"crate-dependency-check.py exited"* ]]; then
    echo 'rules-check test failed: the crash was not reported as an unexpected exit' >&2
    exit 1
fi
rm -rf "${repo}/Cargo.toml"

git -C "${repo}" rm -q --cached crates/giwri-threshold/Cargo.toml
rm -rf "${repo}/crates/giwri-threshold"
git -C "${repo}" add -A .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

# The layering table is four rows, not one. `giwri-domain` may name no GIWRI
# crate, `giwri-grammar` may name `giwri-domain`, `giwri-ritual` may name
# `giwri-grammar` and `giwri-domain`, and `giwri-threshold` (above) may name
# none. Each row is checked in every dependency table, by the package a key
# actually resolves to, exactly as the boundary row is.
mkdir -p "${repo}/crates/giwri-domain" "${repo}/crates/giwri-grammar" \
    "${repo}/crates/giwri-ritual" "${repo}/crates/giwri-store"

# Each crate naming only its permitted set passes.
cat > "${repo}/crates/giwri-domain/Cargo.toml" <<'DOMAIN'
[package]
name = "giwri-domain"

[dependencies]
serde = { version = "1" }
DOMAIN
cat > "${repo}/crates/giwri-grammar/Cargo.toml" <<'GRAMMAR'
[package]
name = "giwri-grammar"

[dependencies]
giwri-domain = { path = "../giwri-domain" }
toml = { version = "0.9" }
GRAMMAR
cat > "${repo}/crates/giwri-ritual/Cargo.toml" <<'RITUAL'
[package]
name = "giwri-ritual"

[dependencies]
giwri-grammar = { path = "../giwri-grammar" }

[dev-dependencies]
giwri-domain = { path = "../giwri-domain" }
RITUAL
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

# A crate the table does not name is not checked at all: the rule is a stated
# charter per crate, not a workspace-wide layering guess.
cat > "${repo}/crates/giwri-store/Cargo.toml" <<'STORE'
[package]
name = "giwri-store"

[dependencies]
giwri-ritual = { path = "../giwri-ritual" }
STORE
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null
git -C "${repo}" rm -q --cached crates/giwri-store/Cargo.toml
rm -rf "${repo}/crates/giwri-store"
git -C "${repo}" add -A .

# Grammar naming the crate above it is the inversion the table exists to
# refuse: the authored files are parsed before any Ritual is elaborated.
printf 'giwri-ritual = { path = "../giwri-ritual" }\n' \
    >> "${repo}/crates/giwri-grammar/Cargo.toml"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: giwri-grammar naming giwri-ritual was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"crates/giwri-grammar/Cargo.toml"*"names giwri-ritual"* ]]; then
    echo 'rules-check test failed: the grammar-row diagnostic did not name the manifest and package' >&2
    exit 1
fi
cat > "${repo}/crates/giwri-grammar/Cargo.toml" <<'GRAMMAR'
[package]
name = "giwri-grammar"

[dependencies]
giwri-domain = { path = "../giwri-domain" }
GRAMMAR
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

# Ritual may name the two crates beneath it and nothing else; a consumer crate
# is not one of them.
printf 'giwri-engine = { path = "../giwri-engine" }\n' \
    >> "${repo}/crates/giwri-ritual/Cargo.toml"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: giwri-ritual naming giwri-engine was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"crates/giwri-ritual/Cargo.toml"*"names giwri-engine"* ]]; then
    echo 'rules-check test failed: the ritual-row diagnostic did not name the manifest and package' >&2
    exit 1
fi
cat > "${repo}/crates/giwri-ritual/Cargo.toml" <<'RITUAL'
[package]
name = "giwri-ritual"

[dependencies]
giwri-grammar = { path = "../giwri-grammar" }
RITUAL
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

# Domain is the bottom crate: it names no GIWRI crate in any table, and a
# dev-dependency is no weaker an edge here than it is on the boundary crate.
printf '\n[dev-dependencies]\ngiwri-grammar = { path = "../giwri-grammar" }\n' \
    >> "${repo}/crates/giwri-domain/Cargo.toml"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: giwri-domain naming giwri-grammar was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"crates/giwri-domain/Cargo.toml"*"[dev-dependencies] names giwri-grammar"* ]]; then
    echo 'rules-check test failed: the domain-row diagnostic did not name the table and package' >&2
    exit 1
fi

git -C "${repo}" rm -q --cached crates/giwri-domain/Cargo.toml \
    crates/giwri-grammar/Cargo.toml crates/giwri-ritual/Cargo.toml
rm -rf "${repo}/crates/giwri-domain" "${repo}/crates/giwri-grammar" \
    "${repo}/crates/giwri-ritual"
git -C "${repo}" add -A .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

# The platform crate's two workspace declarations must stay one package at one
# version: Cargo cannot inherit a dependency under a second key, so the alias
# is a second declaration nothing but this check holds together. This is
# scripts/alias-check.py's territory; scripts/alias-check.test.sh exercises it
# directly with many more shapes. These fixtures cover the end-to-end wiring
# through rules-check.sh, including the case where Cargo.toml is
# missing entirely.
cat > "${repo}/Cargo.toml" <<'MANIFEST'
[workspace.dependencies]
nix = { version = "0.31", features = [
    "sched",
] }
posix = { package = "nix", version = "0.31" }
MANIFEST
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

sed -i 's/posix = { package = "nix", version = "0.31" }/posix = { package = "nix", version = "0.32" }/' "${repo}/Cargo.toml"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: a drifted platform alias version was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"must name one version"* ]]; then
    echo 'rules-check test failed: the alias drift diagnostic was not the expected one' >&2
    exit 1
fi

rm "${repo}/Cargo.toml"
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

# Attribution is not authorization: the project an observation is attributed to
# may be recorded, rendered and passed along, and may never be consulted to
# decide anything.
mkdir -p "${repo}/crates/demo/src"
printf 'fn record(a: &Authority) -> String { a.project().to_string() }\n' \
    > "${repo}/crates/demo/src/attribution.rs"
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

printf 'fn allowed(a: &Authority, b: &Authority) -> bool { a.project() == b.project() }\n' \
    > "${repo}/crates/demo/src/attribution.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: an attribution comparison was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"attribution is not authorization"* ]]; then
    echo 'rules-check test failed: the attribution diagnostic was not specific' >&2
    exit 1
fi
if [[ "${output}" != *"crates/demo/src/attribution.rs:1"* ]]; then
    echo 'rules-check test failed: the attribution diagnostic did not name the line' >&2
    exit 1
fi

# A branch on it is the same failure wearing different syntax.
printf 'fn allowed(a: &Authority) -> bool {\n    if a.project() {\n        return true;\n    }\n    false\n}\n' \
    > "${repo}/crates/demo/src/attribution.rs"
git -C "${repo}" add .
if GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null 2>&1; then
    echo 'rules-check test failed: a branch on the attribution was accepted' >&2
    exit 1
fi

# The remaining disjuncts are each their own branch in the awk rule, so each
# gets its own small fixture rather than trusting the first two to stand in
# for the rest.
printf 'fn allowed(a: &Authority, b: &Authority) -> bool { a.project() != b.project() }\n' \
    > "${repo}/crates/demo/src/attribution.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: an attribution inequality was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"attribution is not authorization"* ]]; then
    echo 'rules-check test failed: the attribution diagnostic was not specific for !=' >&2
    exit 1
fi

printf 'fn allowed(a: &Authority, flag: bool) -> bool { flag && a.project().is_root() }\n' \
    > "${repo}/crates/demo/src/attribution.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: an attribution && was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"attribution is not authorization"* ]]; then
    echo 'rules-check test failed: the attribution diagnostic was not specific for &&' >&2
    exit 1
fi

printf 'fn allowed(a: &Authority, flag: bool) -> bool { flag || a.project().is_root() }\n' \
    > "${repo}/crates/demo/src/attribution.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: an attribution || was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"attribution is not authorization"* ]]; then
    echo 'rules-check test failed: the attribution diagnostic was not specific for ||' >&2
    exit 1
fi

printf 'fn allowed(a: &Authority) -> bool { match a.project() { _ => true } }\n' \
    > "${repo}/crates/demo/src/attribution.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: a match on the attribution was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"attribution is not authorization"* ]]; then
    echo 'rules-check test failed: the attribution diagnostic was not specific for match' >&2
    exit 1
fi

printf 'fn allowed(a: &Authority) -> bool { matches!(a.project(), _) }\n' \
    > "${repo}/crates/demo/src/attribution.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: a matches! on the attribution was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"attribution is not authorization"* ]]; then
    echo 'rules-check test failed: the attribution diagnostic was not specific for matches!' >&2
    exit 1
fi

printf 'fn allowed(a: &Authority, roots: &[ProjectId]) -> bool { roots.contains(&a.project()) }\n' \
    > "${repo}/crates/demo/src/attribution.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: an attribution .contains was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"attribution is not authorization"* ]]; then
    echo 'rules-check test failed: the attribution diagnostic was not specific for .contains' >&2
    exit 1
fi

# A flagged phrase appearing only in a comment is prose, not a decision: the
# rule masks comments before scanning, just like the manifest-name rule does.
printf '// callers must never compare a.project() == b.project() to decide anything\n/// matches! a.project() && b.project() is likewise only ever discussed here\nfn record(a: &Authority) -> String { a.project().to_string() }\n' \
    > "${repo}/crates/demo/src/attribution.rs"
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

# And a test module is not production: the laws about attribution are asserted
# in tests, which necessarily compare it.
printf 'fn record(a: &Authority) -> String { a.project().to_string() }\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn law() { assert_eq!(a.project(), b.project()); }\n}\n' \
    > "${repo}/crates/demo/src/attribution.rs"
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

git -C "${repo}" rm -q --cached crates/demo/src/attribution.rs
rm -f "${repo}/crates/demo/src/attribution.rs"
git -C "${repo}" add -A .

# A Rust fixture that spells the current authored schema version, once the
# version macro exists, is refused by schema-literals.py through this script;
# the same fixture spelled through the macro passes.
schema_source="${repo}/crates/giwri-grammar/src/vocabulary/documents.rs"
mkdir -p "$(dirname "${schema_source}")"
printf 'macro_rules! schema_version {\n    () => {\n        "0.6.0"\n    };\n}\n' > "${schema_source}"
printf 'const DOC: &str = "giwri_schema = \\"0.6.0\\"\\n[ritual]\\n";\n' \
    > "${repo}/crates/demo/src/fixture.rs"
git -C "${repo}" add -A .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: a hard-coded giwri_schema fixture was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"crates/demo/src/fixture.rs:1: hard-coded giwri_schema 0.6.0"* ]]; then
    echo 'rules-check test failed: the schema-literal diagnostic did not name the line' >&2
    exit 1
fi
printf 'const DOC: &str = concat!(giwri_grammar::schema_line!(), "[ritual]\\n");\n' \
    > "${repo}/crates/demo/src/fixture.rs"
git -C "${repo}" add -A .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null
git -C "${repo}" rm -q --cached crates/demo/src/fixture.rs "${schema_source#"${repo}/"}"
rm -f "${repo}/crates/demo/src/fixture.rs" "${schema_source}"
git -C "${repo}" add -A .

printf 'GIWRI rules-check challenge tests passed.\n'
