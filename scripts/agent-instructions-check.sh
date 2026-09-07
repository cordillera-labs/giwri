#!/usr/bin/env bash
# Checks that the generic repository instructions have one home, AGENTS.md,
# and that CLAUDE.md is a tool-compatibility symlink to it which this
# checkout actually preserved (agent-plans/2026-08-29-plan-review-process-plan.md §10).
#
# A symlink is an acceptable carrier only where it survives: a checkout
# made with core.symlinks=false writes the link as a plain file whose whole
# content is the target path, and a tool reading CLAUDE.md there would be
# handed "AGENTS.md" as its instructions and say nothing. This check runs in
# every environment the repository's checks run in, so such an environment
# is refused legibly instead of being trusted silently. Both the recorded
# tree and the working tree are inspected: the recorded entry so a copy or a
# retargeted link cannot be merged, the working tree so the bytes a reader
# gets through the CLAUDE.md path are AGENTS.md's bytes.
set -euo pipefail

repo_root="${GIWRI_REPO_ROOT:-$(git rev-parse --show-toplevel)}"
instructions='AGENTS.md'
compat='CLAUDE.md'

die() {
  printf 'agent-instructions-check: %s\n' "$1" >&2
  exit 1
}

# Recorded tree: AGENTS.md is a regular tracked file, CLAUDE.md a tracked
# symlink whose blob is exactly the target name.
instructions_entry="$(git -C "${repo_root}" ls-files -s -- "${instructions}")"
[[ -n "${instructions_entry}" ]] || die "${instructions} is not tracked; the generic instructions must live there"
case "${instructions_entry}" in
  100644\ *|100755\ *) ;;
  *) die "${instructions} is tracked as something other than a regular file: ${instructions_entry}" ;;
esac

compat_entry="$(git -C "${repo_root}" ls-files -s -- "${compat}")"
[[ -n "${compat_entry}" ]] || die "${compat} is not tracked; it must be a symlink to ${instructions}"
case "${compat_entry}" in
  120000\ *) ;;
  *) die "${compat} is tracked as a regular file, not a symlink to ${instructions}: ${compat_entry}" ;;
esac
compat_blob="$(printf '%s' "${compat_entry}" | awk '{print $2}')"
recorded_target="$(git -C "${repo_root}" cat-file blob "${compat_blob}")"
[[ "${recorded_target}" == "${instructions}" ]] \
  || die "${compat} is recorded as a symlink to ${recorded_target}, not to ${instructions}"

# Working tree: the link was materialized as a link, points where the
# record says, and reading through it yields the instructions.
if [[ ! -L "${repo_root}/${compat}" ]]; then
  if [[ -e "${repo_root}/${compat}" ]]; then
    die "${compat} is not a symlink in this checkout although the repository records one; a checkout with core.symlinks=false writes the target path as file content, and a tool reading ${compat} here would not see the instructions"
  fi
  die "${compat} is missing from this checkout"
fi
working_target="$(readlink "${repo_root}/${compat}")"
[[ "${working_target}" == "${instructions}" ]] \
  || die "${compat} points at ${working_target} in this checkout, not at the recorded ${instructions}"
[[ -f "${repo_root}/${instructions}" ]] || die "${instructions} is missing from this checkout, so ${compat} dangles"
[[ -s "${repo_root}/${instructions}" ]] || die "${instructions} is empty; it must carry the repository instructions"
cmp -s "${repo_root}/${compat}" "${repo_root}/${instructions}" \
  || die "reading ${compat} does not yield ${instructions}'s bytes"

printf 'agent-instructions-check: %s is a symlink to %s (%s bytes) and this checkout preserved it\n' \
  "${compat}" "${instructions}" "$(wc -c < "${repo_root}/${instructions}")"
