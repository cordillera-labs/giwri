#!/usr/bin/env bash
set -euo pipefail

# Witness the positive dependency boundaries used by scripts/ci-classify.sh.
# Unrelated repository paths stay out of the expensive Rust gates; only paths
# that are actual inputs to a gate opt into that gate.
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
classify="${script_dir}/ci-classify.sh"
tmp_dir="$(mktemp -d)"
trap 'rm -rf "${tmp_dir}"' EXIT
failures=0
vcs_record="com""mit"

fail() { printf 'ci-classify test failed: %s\n' "$1" >&2; failures=$((failures + 1)); }
new_repo() {
  mkdir -p "$1"
  git init -q "$1"
  git -C "$1" config user.email test@example.invalid
  git -C "$1" config user.name 'GIWRI CI boundary challenge'
}
record_all() {
  git -C "$1" add -A
  git -C "$1" "$vcs_record" -q -m "$2"
}
sha_of() { git -C "$1" rev-parse HEAD; }
run_classify() {
  set +e
  out="$(GIWRI_REPO_ROOT="$1" bash "$classify" "$2" "$3" "$4" "$5" 2>&1)"
  status=$?
  set -e
}
expect_value() {
  local key="$1" want="$2" what="$3"
  grep -qx "${key}=${want}" <<<"$out" || fail "${what}: expected ${key}=${want}. Output: ${out}"
}
expect_all() {
  local core="$1" quality="$2" test="$3" coverage="$4" what="$5"
  expect_value core_changed "$core" "$what"
  expect_value quality_changed "$quality" "$what"
  expect_value test_changed "$test" "$what"
  expect_value coverage_changed "$coverage" "$what"
}
expect_status() {
  [[ "$status" == "$1" ]] || fail "$2: expected exit $1, got $status. Output: $out"
}
expect_reason() {
  [[ "$out" == *"$1"* ]] || fail "$2: expected reason containing '$1'. Output: $out"
}

repo="${tmp_dir}/repo"
new_repo "$repo"
mkdir -p "$repo/crates/demo/src" "$repo/docs" "$repo/agent-plans" \
  "$repo/design/prototypes/demo" "$repo/apps/giwri-desktop/src" "$repo/scripts" \
  "$repo/.github/workflows" "$repo/lints" "$repo/tools/complexity"
printf 'pub fn seed() {}\n' > "$repo/crates/demo/src/lib.rs"
printf '[workspace]\n' > "$repo/Cargo.toml"
record_all "$repo" seed
base="$(sha_of "$repo")"

# Unrelated paths do not acquire core significance simply because they are code.
printf 'notes\n' > "$repo/docs/note.md"
printf 'plan\n' > "$repo/agent-plans/plan.md"
printf '<canvas></canvas>\n' > "$repo/design/prototypes/demo/index.html"
printf 'export const ui = true;\n' > "$repo/apps/giwri-desktop/src/ui.ts"
printf 'name: benchmark\n' > "$repo/.github/workflows/armillary-benchmark.yml"
printf 'console.log("bench")\n' > "$repo/scripts/armillary-benchmark.cjs"
record_all "$repo" 'non-core paths'
head="$(sha_of "$repo")"
run_classify "$repo" push refs/heads/topic "$base" "$head"
expect_all false false false false 'docs/plans/prototypes/frontend/independent workflow'
expect_status 0 'non-core paths'
base="$head"

# Workspace source is the positive core boundary and fans out to every Rust gate.
printf 'pub fn changed() {}\n' >> "$repo/crates/demo/src/lib.rs"
record_all "$repo" 'core source'
head="$(sha_of "$repo")"
run_classify "$repo" push refs/heads/topic "$base" "$head"
expect_all true true true true 'crate source'
expect_reason 'core input:' 'crate source reason'
base="$head"

# Workspace manifests/toolchain are core inputs too.
printf '# dependency change\n' >> "$repo/Cargo.toml"
record_all "$repo" 'workspace manifest'
head="$(sha_of "$repo")"
run_classify "$repo" push refs/heads/topic "$base" "$head"
expect_all true true true true 'Cargo.toml'
base="$head"

# Quality infrastructure is narrower: it must not rerun core tests or coverage.
printf 'warn = []\n' > "$repo/clippy.toml"
record_all "$repo" 'clippy policy'
head="$(sha_of "$repo")"
run_classify "$repo" push refs/heads/topic "$base" "$head"
expect_all false true false false 'clippy policy'
base="$head"

printf 'pub fn lint() {}\n' > "$repo/lints/rule.rs"
record_all "$repo" 'lint implementation'
head="$(sha_of "$repo")"
run_classify "$repo" push refs/heads/topic "$base" "$head"
expect_all false true false false 'lint implementation'
base="$head"

# Test/coverage host precondition belongs only to consumers that invoke it.
printf '#!/usr/bin/env bash\n' > "$repo/scripts/require-git-floor.sh"
record_all "$repo" 'git floor'
head="$(sha_of "$repo")"
run_classify "$repo" push refs/heads/topic "$base" "$head"
expect_all false false true true 'test/coverage prerequisite'
base="$head"

printf '#!/usr/bin/env bash\n' > "$repo/scripts/coverage.sh"
record_all "$repo" 'coverage script'
head="$(sha_of "$repo")"
run_classify "$repo" push refs/heads/topic "$base" "$head"
expect_all false false false true 'coverage script'
base="$head"

# A nominally non-core file becomes core only when Rust actually embeds it.
printf 'const UI: &str = include_str!("../../../design/prototypes/demo/data.txt");\n' \
  > "$repo/crates/demo/src/embedded.rs"
printf 'one\n' > "$repo/design/prototypes/demo/data.txt"
record_all "$repo" 'introduce embedding'
head="$(sha_of "$repo")"
base="$head"
printf 'two\n' > "$repo/design/prototypes/demo/data.txt"
record_all "$repo" 'change embedded prototype input'
head="$(sha_of "$repo")"
run_classify "$repo" push refs/heads/topic "$base" "$head"
expect_all true true true true 'embedded non-core path'
expect_reason 'embedded Rust input:' 'embedded path reason'
base="$head"

# Mixed changes OR their boundaries together.
printf 'export const next = true;\n' >> "$repo/apps/giwri-desktop/src/ui.ts"
printf 'pub fn again() {}\n' >> "$repo/crates/demo/src/lib.rs"
record_all "$repo" 'mixed frontend and core'
head="$(sha_of "$repo")"
run_classify "$repo" push refs/heads/topic "$base" "$head"
expect_all true true true true 'mixed frontend and core'
base="$head"

# The classifier and the workflow consuming it fail safe to the complete gate.
for target in scripts/ci-classify.sh scripts/ci-classify.test.sh .github/workflows/ci.yml; do
  fixture="${tmp_dir}/refusal"
  rm -rf "$fixture"
  cp -a "$repo" "$fixture"
  mkdir -p "$fixture/$(dirname "$target")"
  printf 'changed\n' >> "$fixture/$target"
  record_all "$fixture" "change classifier boundary"
  refusal_head="$(sha_of "$fixture")"
  run_classify "$fixture" push refs/heads/topic "$base" "$refusal_head"
  expect_all true true true true "refusal for $target"
  expect_status 1 "refusal for $target"
done

# Release channels and manual package validation are exhaustive by policy.
run_classify "$repo" push refs/heads/release/latest "$base" "$head"
expect_all true true true true 'release branch'
run_classify "$repo" push refs/tags/v1.0.0 "$base" "$head"
expect_all true true true true 'release tag'
run_classify "$repo" workflow_dispatch refs/heads/main "$base" "$head"
expect_all true true true true 'manual dispatch'

# Ambiguous history fails safe rather than silently skipping a gate.
null_sha="0000000000000000000000000000000000000000"
run_classify "$repo" push refs/heads/topic "$null_sha" "$head"
expect_all true true true true 'unresolvable base'
expect_reason 'base ref unresolvable' 'unresolvable base reason'

# PR classification uses the merge base, not unrelated movement on main.
pr_repo="${tmp_dir}/pr"
new_repo "$pr_repo"
mkdir -p "$pr_repo/crates/demo/src" "$pr_repo/apps/giwri-desktop/src"
printf 'pub fn seed() {}\n' > "$pr_repo/crates/demo/src/lib.rs"
record_all "$pr_repo" seed
git -C "$pr_repo" branch -M main
fork="$(sha_of "$pr_repo")"
git -C "$pr_repo" checkout -qb feature
printf 'export const ui = 1;\n' > "$pr_repo/apps/giwri-desktop/src/ui.ts"
record_all "$pr_repo" 'frontend feature'
feature_head="$(sha_of "$pr_repo")"
git -C "$pr_repo" checkout -q main
printf 'pub fn main_moved() {}\n' >> "$pr_repo/crates/demo/src/lib.rs"
record_all "$pr_repo" 'main core movement'
main_head="$(sha_of "$pr_repo")"
run_classify "$pr_repo" pull_request refs/pull/1/merge "$main_head" "$feature_head"
expect_all false false false false 'frontend PR over moved core main'
expect_status 0 'frontend PR merge-base classification'

if (( failures > 0 )); then
  printf '%d ci-classify test(s) failed.\n' "$failures" >&2
  exit 1
fi
printf 'GIWRI positive dependency boundary tests passed.\n'
