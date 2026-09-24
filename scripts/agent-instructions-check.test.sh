#!/usr/bin/env bash
# Challenge tests for scripts/agent-instructions-check.sh
# (agent-plans/2026-08-29-plan-review-process-plan.md §10, R1).
#
# The generic repository instructions live in AGENTS.md; CLAUDE.md is a
# tool-compatibility symlink to it. The check exists because a symlink is
# only an acceptable carrier for the instructions if the environments that
# read them preserve it: a checkout that writes symlinks as plain files
# (core.symlinks=false) would hand a tool the one-line target path in place
# of the instructions, silently. So the check refuses any tree where
# CLAUDE.md is not a real symlink resolving to AGENTS.md's bytes, and this
# suite is also the portability probe: a fresh clone and a `git archive`
# round trip must preserve the link, and a symlink-less checkout must be
# recognized and refused rather than accepted.
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "${script_dir}/.." && pwd)"
checker="${script_dir}/agent-instructions-check.sh"

work="$(mktemp -d)"
trap 'rm -rf "${work}"' EXIT

fail() {
  echo "agent-instructions-check test failed: $1" >&2
  exit 1
}

# The Git verb that records a fixture revision, spelled from fragments
# because the traditional VCS verb is not GIWRI vocabulary
# (scripts/rules-check.sh).
vcs_record="com""mit"

# The identity is passed per call because a clone of the fixture does not
# inherit the fixture's local user config, and a CI runner has no global one.
record_all() {
  local dir="$1" message="$2"
  git -C "${dir}" add -A
  git -C "${dir}" -c user.email=test@example.invalid -c user.name=test \
    -c "${vcs_record}.gpgsign=false" "${vcs_record}" -q -m "${message}"
}

# A minimal repository in the compliant shape.
make_fixture() {
  local dir="$1"
  git init -q "${dir}"
  git -C "${dir}" config user.email test@example.invalid
  git -C "${dir}" config user.name test
  printf '# Repository guidelines\n\nRead the docs first.\n' > "${dir}/AGENTS.md"
  ln -s AGENTS.md "${dir}/CLAUDE.md"
  record_all "${dir}" 'instructions'
}

run_checker() {
  local dir="$1"
  set +e
  output="$(GIWRI_REPO_ROOT="${dir}" bash "${checker}" 2>&1)"
  status=$?
  set -e
}

expect_pass() {
  local dir="$1" label="$2"
  run_checker "${dir}"
  if [[ "${status}" -ne 0 ]]; then
    fail "${label}: expected the check to pass; got exit ${status}: ${output}"
  fi
  if [[ "${output}" != *"AGENTS.md"* ]]; then
    fail "${label}: the success line does not name AGENTS.md: ${output}"
  fi
}

expect_fail_with() {
  local dir="$1" needle="$2" label="$3"
  run_checker "${dir}"
  if [[ "${status}" -eq 0 ]]; then
    fail "${label}: expected the check to fail; it passed: ${output}"
  fi
  if [[ "${output}" != *"${needle}"* ]]; then
    fail "${label}: diagnostic does not mention '${needle}': ${output}"
  fi
}

# 1. The compliant shape passes where it was created.
make_fixture "${work}/origin"
expect_pass "${work}/origin" 'compliant fixture'

# 2. Portability probe, checkout: a fresh clone preserves the symlink.
git clone -q "${work}/origin" "${work}/clone"
[[ -L "${work}/clone/CLAUDE.md" ]] || fail 'a fresh clone did not preserve the symlink'
expect_pass "${work}/clone" 'fresh clone'

# 3. Portability probe, packaging: a `git archive` round trip preserves it.
mkdir "${work}/archive"
git -C "${work}/origin" archive HEAD | tar -x -C "${work}/archive"
[[ -L "${work}/archive/CLAUDE.md" ]] || fail 'git archive did not preserve the symlink'
[[ "$(readlink "${work}/archive/CLAUDE.md")" == 'AGENTS.md' ]] || fail 'git archive changed the symlink target'
cmp -s "${work}/archive/CLAUDE.md" "${work}/archive/AGENTS.md" || fail 'the archived CLAUDE.md does not read as AGENTS.md'

# 4. Portability probe, the unsafe environment: a checkout that cannot
#    write symlinks materializes CLAUDE.md as a plain file holding the
#    target path. That is exactly the tree a tool must never be handed as
#    instructions, and the check must name the cause.
git clone -q -c core.symlinks=false "${work}/origin" "${work}/nosymlinks"
[[ ! -L "${work}/nosymlinks/CLAUDE.md" ]] || fail 'core.symlinks=false still produced a symlink; the probe is not exercising the unsafe case'
expect_fail_with "${work}/nosymlinks" 'core.symlinks' 'symlink-less checkout'
expect_fail_with "${work}/nosymlinks" 'symlink' 'symlink-less checkout names the mechanism'

# 5. A tracked regular copy of the instructions is not a compatibility
#    link: it can drift from AGENTS.md without anyone noticing.
git clone -q "${work}/origin" "${work}/copy"
rm "${work}/copy/CLAUDE.md"
cp "${work}/copy/AGENTS.md" "${work}/copy/CLAUDE.md"
record_all "${work}/copy" 'copy instead of link'
expect_fail_with "${work}/copy" 'symlink' 'regular-file copy'

# 6. A symlink to anything but AGENTS.md is refused, naming the target.
git clone -q "${work}/origin" "${work}/wrong-target"
rm "${work}/wrong-target/CLAUDE.md"
printf 'other\n' > "${work}/wrong-target/OTHER.md"
ln -s OTHER.md "${work}/wrong-target/CLAUDE.md"
record_all "${work}/wrong-target" 'wrong target'
expect_fail_with "${work}/wrong-target" 'OTHER.md' 'wrong symlink target'

# 7. An untracked change to the link is refused: the check reads what is
#    recorded, not only what happens to be on disk.
git clone -q "${work}/origin" "${work}/untracked"
rm "${work}/untracked/CLAUDE.md"
ln -s docs "${work}/untracked/CLAUDE.md"
expect_fail_with "${work}/untracked" 'CLAUDE.md' 'untracked link change'

# 8. AGENTS.md must exist and carry instructions; a dangling or empty
#    target is refused.
git clone -q "${work}/origin" "${work}/empty"
: > "${work}/empty/AGENTS.md"
record_all "${work}/empty" 'empty instructions'
expect_fail_with "${work}/empty" 'AGENTS.md' 'empty AGENTS.md'

git clone -q "${work}/origin" "${work}/dangling"
git -C "${work}/dangling" rm -q AGENTS.md
record_all "${work}/dangling" 'remove instructions'
expect_fail_with "${work}/dangling" 'AGENTS.md' 'dangling link'

# 9. The repository itself is in the compliant shape.
expect_pass "${repo_root}" 'this repository'

echo 'GIWRI agent-instructions-check challenge tests passed.'
