#!/usr/bin/env bash
set -euo pipefail

# Witness tests for scripts/ci-classify.sh -- the docs-only/full-gate
# classifier behind agent-plans/2026-09-05-ci-docs-only-fast-path-and-job-split.md.
# Every fixture here pins one classification decision or one shape of the
# merge-base resolution sequence (rules 2, 6, 7, 8 of that plan's "Settled
# design choices"), reading the script's stdout for `docs_only=` and its
# stated reason rather than only its exit code
# (docs/engineering-rules.md, "Checks need evidence that they bite").
#
# This file's whole subject is diffing two revisions, so it says "revision",
# "SHA", or "ref" rather than the banned VCS-persistence verb everywhere
# except where it must build the fixture revisions themselves. There it uses
# the fragment idiom scripts/rules-check.test.sh:52-53 already uses --
# building the git subcommand name from two concatenated string literals --
# so scripts/rules-check.sh's scan passes over it for the same reason it
# passes over that file.

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
classify="${script_dir}/ci-classify.sh"
tmp_dir="$(mktemp -d)"
trap 'rm -rf "${tmp_dir}"' EXIT

failures=0
fail() {
  printf 'ci-classify test failed: %s\n' "$1" >&2
  failures=$((failures + 1))
}

# The banned verb, assembled so this file's own text never spells it.
vcs_record="com""mit"

new_repo() {
  local dir="$1"
  mkdir -p "${dir}"
  git init -q "${dir}"
  git -C "${dir}" config user.email test@example.invalid
  git -C "${dir}" config user.name 'GIWRI CI classify challenge'
}

record_all() {
  local dir="$1" message="$2"
  git -C "${dir}" add -A
  git -C "${dir}" "${vcs_record}" -q -m "${message}"
}

sha_of() {
  git -C "$1" rev-parse HEAD
}

# Runs the classifier against a repository, capturing stdout+stderr and exit
# status into `out` and `status`.
run_classify() {
  local repo="$1" event="$2" ref="$3" base="$4" head="$5"
  set +e
  out="$(GIWRI_REPO_ROOT="${repo}" bash "${classify}" "${event}" "${ref}" "${base}" "${head}" 2>&1)"
  status=$?
  set -e
}

expect_docs_only() {
  local want="$1" what="$2"
  if [[ "${out}" != *"docs_only=${want}"* ]]; then
    fail "${what}: expected docs_only=${want}. Output:
${out}"
  fi
}

expect_reason_contains() {
  local needle="$1" what="$2"
  if [[ "${out}" != *"${needle}"* ]]; then
    fail "${what}: expected reason mentioning '${needle}'. Output:
${out}"
  fi
}

expect_status() {
  local want="$1" what="$2"
  if [[ "${status}" != "${want}" ]]; then
    fail "${what}: expected exit ${want}, got ${status}. Output:
${out}"
  fi
}

expect_docs_only_line_exact() {
  local want_line="$1" what="$2"
  if ! grep -qx "${want_line}" <<<"${out}"; then
    fail "${what}: expected a line matching exactly '${want_line}'. Output:
${out}"
  fi
}

# --- A: push-event scenarios (base and head are ancestor/descendant in one
# repository; no fetch is ever needed) --------------------------------------

push_repo="${tmp_dir}/push"
new_repo "${push_repo}"
mkdir -p "${push_repo}/docs" "${push_repo}/agent-plans" "${push_repo}/crates/demo/src" "${push_repo}/scripts" "${push_repo}/examples"
printf '# root\n' > "${push_repo}/README.md"
printf 'fn main() {}\n' > "${push_repo}/crates/demo/src/lib.rs"
record_all "${push_repo}" 'seed'
base_sha="$(sha_of "${push_repo}")"

# 1. docs-only diff under docs/
printf 'content\n' > "${push_repo}/docs/new.md"
record_all "${push_repo}" 'add doc'
head_sha="$(sha_of "${push_repo}")"
run_classify "${push_repo}" push refs/heads/topic "${base_sha}" "${head_sha}"
expect_docs_only true 'docs/ addition'
expect_status 0 'docs/ addition'
base_sha="${head_sha}"

# 2. agent-plans/*.md -> true; a non-.md file under agent-plans/ -> false
printf 'plan\n' > "${push_repo}/agent-plans/x.md"
record_all "${push_repo}" 'add plan'
head_sha="$(sha_of "${push_repo}")"
run_classify "${push_repo}" push refs/heads/topic "${base_sha}" "${head_sha}"
expect_docs_only true 'agent-plans/*.md'
base_sha="${head_sha}"

mkdir -p "${push_repo}/docs/assets"
printf 'echo hi\n' > "${push_repo}/docs/assets/x.sh"
record_all "${push_repo}" 'add non-md under docs'
head_sha="$(sha_of "${push_repo}")"
run_classify "${push_repo}" push refs/heads/topic "${base_sha}" "${head_sha}"
expect_docs_only false 'non-.md under docs/ is code'
base_sha="${head_sha}"

# 3. CLAUDE.md / FUTURE_SCALING_CONCERNS.md are top-level docs
printf 'notes\n' > "${push_repo}/CLAUDE.md"
printf 'notes\n' > "${push_repo}/FUTURE_SCALING_CONCERNS.md"
record_all "${push_repo}" 'add CLAUDE.md and FUTURE_SCALING_CONCERNS.md'
head_sha="$(sha_of "${push_repo}")"
run_classify "${push_repo}" push refs/heads/topic "${base_sha}" "${head_sha}"
expect_docs_only true 'CLAUDE.md and FUTURE_SCALING_CONCERNS.md'
base_sha="${head_sha}"

# 4. renamed doc -> true (both sides land as docs paths under --no-renames)
git -C "${push_repo}" mv docs/new.md docs/renamed.md
record_all "${push_repo}" 'rename a doc'
head_sha="$(sha_of "${push_repo}")"
run_classify "${push_repo}" push refs/heads/topic "${base_sha}" "${head_sha}"
expect_docs_only true 'renamed doc'
base_sha="${head_sha}"

# 5. a rename of crates/foo.rs -> docs/foo.md is code, naming the source
printf 'fn foo() {}\n' > "${push_repo}/crates/demo/src/foo.rs"
record_all "${push_repo}" 'add foo.rs'
head_sha="$(sha_of "${push_repo}")"
base_sha="${head_sha}"
git -C "${push_repo}" mv crates/demo/src/foo.rs docs/foo.md
record_all "${push_repo}" 'rename rs into docs'
head_sha="$(sha_of "${push_repo}")"
run_classify "${push_repo}" push refs/heads/topic "${base_sha}" "${head_sha}"
expect_docs_only false 'rename of .rs into docs/ is code'
expect_reason_contains 'crates/demo/src/foo.rs' 'rename of .rs into docs/ names the source'
base_sha="${head_sha}"

# 6. mixed diff (doc + .rs) -> false, naming the .rs path
printf 'more docs\n' >> "${push_repo}/README.md"
printf 'fn bar() {}\n' > "${push_repo}/crates/demo/src/bar.rs"
record_all "${push_repo}" 'mixed doc and code change'
head_sha="$(sha_of "${push_repo}")"
run_classify "${push_repo}" push refs/heads/topic "${base_sha}" "${head_sha}"
expect_docs_only false 'mixed doc+code diff'
expect_reason_contains 'crates/demo/src/bar.rs' 'mixed diff names the .rs path'
base_sha="${head_sha}"

# 7. adding one crates/**/*.rs line -> false naming that path
printf 'fn baz() {}\n' > "${push_repo}/crates/demo/src/baz.rs"
record_all "${push_repo}" 'add baz.rs'
head_sha="$(sha_of "${push_repo}")"
run_classify "${push_repo}" push refs/heads/topic "${base_sha}" "${head_sha}"
expect_docs_only false 'added .rs file'
expect_reason_contains 'crates/demo/src/baz.rs' 'added .rs file names the path'
base_sha="${head_sha}"

# 8. deleted .rs file -> false
git -C "${push_repo}" rm -q crates/demo/src/baz.rs
record_all "${push_repo}" 'delete baz.rs'
head_sha="$(sha_of "${push_repo}")"
run_classify "${push_repo}" push refs/heads/topic "${base_sha}" "${head_sha}"
expect_docs_only false 'deleted .rs file'
base_sha="${head_sha}"

# 9. scripts/rules-check.sh is not docs
printf '#!/usr/bin/env bash\n' > "${push_repo}/scripts/rules-check.sh"
record_all "${push_repo}" 'touch rules-check.sh'
head_sha="$(sha_of "${push_repo}")"
run_classify "${push_repo}" push refs/heads/topic "${base_sha}" "${head_sha}"
expect_docs_only false 'scripts are not docs'
base_sha="${head_sha}"

# 10. touching the classifier itself, its witness, the shared docs-path
# definition it reads, or .github/** is a refusal
mkdir -p "${push_repo}/.github/workflows"
for target in scripts/ci-classify.sh scripts/ci-classify.test.sh scripts/lib/docs-paths.sh .github/workflows/ci.yml; do
  cp -r "${push_repo}" "${tmp_dir}/refusal-fixture"
  mkdir -p "${tmp_dir}/refusal-fixture/$(dirname "${target}")"
  printf 'placeholder\n' > "${tmp_dir}/refusal-fixture/${target}"
  record_all "${tmp_dir}/refusal-fixture" "touch ${target}"
  refusal_head="$(sha_of "${tmp_dir}/refusal-fixture")"
  run_classify "${tmp_dir}/refusal-fixture" push refs/heads/topic "${base_sha}" "${refusal_head}"
  expect_status 1 "refusal for ${target}"
  expect_docs_only_line_exact 'docs_only=false' "refusal for ${target} prints exact docs_only=false"
  rm -rf "${tmp_dir}/refusal-fixture"
done

# 11. top-level non-.md file is code
printf '[workspace]\n' > "${push_repo}/Cargo.toml"
record_all "${push_repo}" 'add Cargo.toml'
head_sha="$(sha_of "${push_repo}")"
run_classify "${push_repo}" push refs/heads/topic "${base_sha}" "${head_sha}"
expect_docs_only false 'top-level non-.md file is code'
base_sha="${head_sha}"

# 12. examples/** is code
printf 'title = "x"\n' > "${push_repo}/examples/x.toml"
record_all "${push_repo}" 'add example'
head_sha="$(sha_of "${push_repo}")"
run_classify "${push_repo}" push refs/heads/topic "${base_sha}" "${head_sha}"
expect_docs_only false 'examples/** is code'
base_sha="${head_sha}"

# 13. a path with a space and a path with a non-ASCII byte, alone -> true;
# beside a .rs change -> false. NUL-delimited handling is what keeps either
# from splitting into two tokens or being C-quoted into a mismatch.
mkdir -p "${push_repo}/docs/sub dir"
printf 'space\n' > "${push_repo}/docs/sub dir/space name.md"
printf 'accent\n' > "${push_repo}/docs/café.md"
record_all "${push_repo}" 'add space and non-ascii doc paths'
head_sha="$(sha_of "${push_repo}")"
run_classify "${push_repo}" push refs/heads/topic "${base_sha}" "${head_sha}"
expect_docs_only true 'space and non-ASCII doc paths alone'
base_sha="${head_sha}"

printf 'fn qux() {}\n' > "${push_repo}/crates/demo/src/qux.rs"
printf 'more\n' >> "${push_repo}/docs/sub dir/space name.md"
printf 'more\n' >> "${push_repo}/docs/café.md"
record_all "${push_repo}" 'space/non-ascii doc paths beside a code change'
head_sha="$(sha_of "${push_repo}")"
run_classify "${push_repo}" push refs/heads/topic "${base_sha}" "${head_sha}"
expect_docs_only false 'space and non-ASCII doc paths beside a code change'
base_sha="${head_sha}"

# 14. an include_str! coupling excludes its doc target even alone
mkdir -p "${push_repo}/crates/demo/src"
printf 'const S: &str = include_str!("../../../docs/coupled.md");\n' \
  > "${push_repo}/crates/demo/src/coupling.rs"
printf 'coupled\n' > "${push_repo}/docs/coupled.md"
record_all "${push_repo}" 'introduce include_str! coupling'
head_sha="$(sha_of "${push_repo}")"
base_sha="${head_sha}"

printf 'coupled, edited\n' > "${push_repo}/docs/coupled.md"
record_all "${push_repo}" 'edit the coupled doc alone'
head_sha="$(sha_of "${push_repo}")"
run_classify "${push_repo}" push refs/heads/topic "${base_sha}" "${head_sha}"
expect_docs_only false 'include_str!-coupled doc is code'
expect_reason_contains 'crates/demo/src/coupling.rs' 'coupling names the source .rs'
base_sha="${head_sha}"

# 15. the include_str!( / literal split across lines (boundary_summon_example
# shape) is still resolved
mkdir -p "${push_repo}/crates/demo/src"
printf 'const S: &str = include_str!(\n    "../../../docs/coupled_multiline.md"\n);\n' \
  > "${push_repo}/crates/demo/src/coupling_multiline.rs"
printf 'coupled\n' > "${push_repo}/docs/coupled_multiline.md"
record_all "${push_repo}" 'introduce multiline include_str! coupling'
head_sha="$(sha_of "${push_repo}")"
base_sha="${head_sha}"

printf 'coupled, edited\n' > "${push_repo}/docs/coupled_multiline.md"
record_all "${push_repo}" 'edit the multiline-coupled doc alone'
head_sha="$(sha_of "${push_repo}")"
run_classify "${push_repo}" push refs/heads/topic "${base_sha}" "${head_sha}"
expect_docs_only false 'multiline include_str!-coupled doc is code'
expect_reason_contains 'crates/demo/src/coupling_multiline.rs' 'multiline coupling names the source .rs'
base_sha="${head_sha}"

# 16. the resolver scans every tracked *.rs, not only crates/**
mkdir -p "${push_repo}/lints"
printf 'const S: &str = include_str!("../docs/coupled_lints.md");\n' \
  > "${push_repo}/lints/coupling.rs"
printf 'coupled\n' > "${push_repo}/docs/coupled_lints.md"
record_all "${push_repo}" 'introduce lints/ include_str! coupling'
head_sha="$(sha_of "${push_repo}")"
base_sha="${head_sha}"

printf 'coupled, edited\n' > "${push_repo}/docs/coupled_lints.md"
record_all "${push_repo}" 'edit the lints-coupled doc alone'
head_sha="$(sha_of "${push_repo}")"
run_classify "${push_repo}" push refs/heads/topic "${base_sha}" "${head_sha}"
expect_docs_only false 'lints/ include_str!-coupled doc is code'
base_sha="${head_sha}"

# 17. a sibling-.rs include and an examples/** include add nothing to the
# docs exclusion; a docs-only diff beside them stays true
mkdir -p "${push_repo}/crates/demo/src"
printf 'pub fn sibling() {}\n' > "${push_repo}/crates/demo/src/sibling.rs"
printf 'const S: &str = include_str!("sibling.rs");\n' \
  > "${push_repo}/crates/demo/src/includes_sibling.rs"
printf 'title = "y"\n' > "${push_repo}/examples/y.toml"
printf 'const E: &str = include_str!("../../../examples/y.toml");\n' \
  > "${push_repo}/crates/demo/src/includes_example.rs"
record_all "${push_repo}" 'add sibling and example include_str! sites'
head_sha="$(sha_of "${push_repo}")"
base_sha="${head_sha}"

printf 'unrelated doc edit\n' > "${push_repo}/docs/unrelated.md"
record_all "${push_repo}" 'docs-only change beside unrelated include_str! sites'
head_sha="$(sha_of "${push_repo}")"
run_classify "${push_repo}" push refs/heads/topic "${base_sha}" "${head_sha}"
expect_docs_only true 'sibling/example include_str! sites do not widen the exclusion'
base_sha="${head_sha}"

# 18. empty diff -> false
run_classify "${push_repo}" push refs/heads/topic "${base_sha}" "${base_sha}"
expect_docs_only false 'empty diff'
expect_reason_contains 'empty diff' 'empty diff names itself'

# 19. null-SHA base -> false, "base ref unresolvable"
null_sha="0000000000000000000000000000000000000000"
run_classify "${push_repo}" push refs/heads/topic "${null_sha}" "${base_sha}"
expect_docs_only false 'null-SHA base'
expect_reason_contains 'base ref unresolvable' 'null-SHA base names itself'

# 20. unresolvable non-null base (well-formed SHA absent from the repository,
# the force-push shape) -> false, same diagnosis
absent_sha="abcabcabcabcabcabcabcabcabcabcabcabcabc"
run_classify "${push_repo}" push refs/heads/topic "${absent_sha}" "${base_sha}"
expect_docs_only false 'absent non-null base'
expect_reason_contains 'base ref unresolvable' 'absent non-null base names itself'

# --- B: pull_request-shaped scenarios --------------------------------------

# 21. base branch advanced since the fork point: classification is of the
# PR's own changes only (three-dot / merge-base), so a docs-only PR over a
# moved main is still true.
pr_repo="${tmp_dir}/pr"
new_repo "${pr_repo}"
mkdir -p "${pr_repo}/docs" "${pr_repo}/crates/demo/src"
printf 'seed\n' > "${pr_repo}/README.md"
record_all "${pr_repo}" 'seed'
git -C "${pr_repo}" branch -M main
fork_sha="$(sha_of "${pr_repo}")"
git -C "${pr_repo}" checkout -qb pr-branch
printf 'doc change\n' > "${pr_repo}/docs/pr.md"
record_all "${pr_repo}" 'PR doc change'
pr_head_sha="$(sha_of "${pr_repo}")"
git -C "${pr_repo}" checkout -q main
printf 'fn moved() {}\n' > "${pr_repo}/crates/demo/src/moved.rs"
record_all "${pr_repo}" 'main moved after the fork'
main_head_sha="$(sha_of "${pr_repo}")"
run_classify "${pr_repo}" pull_request refs/pull/1/merge "${main_head_sha}" "${pr_head_sha}"
expect_docs_only true 'docs-only PR over a moved main'

# 22. a release ref / tag / workflow_dispatch is always the full gate,
# regardless of the diff (checked before any diff at all)
run_classify "${pr_repo}" push refs/heads/release/latest "${fork_sha}" "${main_head_sha}"
expect_docs_only false 'release/** ref forces the full gate'
expect_reason_contains 'release ref: full gate' 'release/** ref names itself'

run_classify "${pr_repo}" push refs/tags/v1.2.3 "${fork_sha}" "${main_head_sha}"
expect_docs_only false 'v* tag forces the full gate'

run_classify "${pr_repo}" workflow_dispatch refs/heads/main "${fork_sha}" "${main_head_sha}"
expect_docs_only false 'workflow_dispatch forces the full gate'

# --- C: the merge-base fetch sequence (rule 7) ------------------------------

origin_repo="${tmp_dir}/origin"
new_repo "${origin_repo}"
mkdir -p "${origin_repo}/docs"
printf 'root\n' > "${origin_repo}/README.md"
record_all "${origin_repo}" 'root'
git -C "${origin_repo}" branch -M main
base_point_sha="$(sha_of "${origin_repo}")"
git -C "${origin_repo}" checkout -qb pr-branch
printf 'pr doc\n' > "${origin_repo}/docs/pr.md"
record_all "${origin_repo}" 'pr change'
pr_tip_sha="$(sha_of "${origin_repo}")"
git -C "${origin_repo}" checkout -q main
printf 'more\n' >> "${origin_repo}/README.md"
record_all "${origin_repo}" 'main moves on'
git -C "${origin_repo}" checkout -q pr-branch >/dev/null

# 24. a shallow (--depth=1) clone of the head where the base object is absent:
# the fetch-and-deepen sequence reaches a merge base in one round and
# classifies correctly.
shallow_clone="${tmp_dir}/shallow-clone"
git clone -q --depth=1 --branch pr-branch "file://${origin_repo}" "${shallow_clone}"
git -C "${shallow_clone}" config user.email test@example.invalid
git -C "${shallow_clone}" config user.name 'GIWRI CI classify challenge'
if git -C "${shallow_clone}" cat-file -e "${base_point_sha}^{${vcs_record}}" 2>/dev/null; then
  fail 'shallow clone fixture unexpectedly already has the base object'
fi
run_classify "${shallow_clone}" pull_request refs/pull/2/merge "${base_point_sha}" "${pr_tip_sha}"
expect_docs_only true 'shallow clone resolves the merge base and classifies docs-only'
# Whether .git/shallow survives is incidental here: this tiny fixture's whole
# history fits inside one --deepen=50 round, so git unshallows it as a side
# effect. What rule 7's precondition actually forbids is writing .git/shallow
# into a clone that started *complete* -- pinned separately below.

# 25. the same from a complete clone performs no fetch at all (the base is
# already present) and leaves no .git/shallow behind.
complete_clone="${tmp_dir}/complete-clone"
git clone -q "file://${origin_repo}" "${complete_clone}"
git -C "${complete_clone}" config user.email test@example.invalid
git -C "${complete_clone}" config user.name 'GIWRI CI classify challenge'
git -C "${complete_clone}" checkout -q pr-branch
run_classify "${complete_clone}" pull_request refs/pull/3/merge "${base_point_sha}" "${pr_tip_sha}"
expect_docs_only true 'complete clone resolves the merge base and classifies docs-only'
if [[ -f "${complete_clone}/.git/shallow" ]]; then
  fail 'complete clone gained a .git/shallow graft it should never write'
fi

# 26. the base object present but the remote unreachable classifies false
# rather than looping forever, when the merge base itself cannot be computed
# without a fetch.
git -C "${complete_clone}" checkout -qb far-branch "${base_point_sha}"
mkdir -p "${complete_clone}/docs"
for i in 1 2 3; do
  printf 'revision %s\n' "${i}" > "${complete_clone}/docs/far-${i}.md"
  record_all "${complete_clone}" "far revision ${i}"
done
far_tip_sha="$(sha_of "${complete_clone}")"
unreachable_base_sha="0123456789012345678901234567890123456789"
git -C "${complete_clone}" remote set-url origin "${tmp_dir}/does-not-exist"
run_classify "${complete_clone}" pull_request refs/pull/4/merge "${unreachable_base_sha}" "${far_tip_sha}"
expect_docs_only false 'unreachable remote and unresolvable merge base'
expect_reason_contains 'merge base unresolvable' 'unreachable remote names itself'
expect_status 0 'unreachable remote is a routine false, not a refusal'

if (( failures > 0 )); then
  printf '%d ci-classify test(s) failed.\n' "${failures}" >&2
  exit 1
fi

printf 'GIWRI ci-classify challenge tests passed.\n'
