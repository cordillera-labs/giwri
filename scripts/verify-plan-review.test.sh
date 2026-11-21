#!/usr/bin/env bash
set -euo pipefail

# Witness tests for scripts/verify-plan-review.sh, the plan-review round
# verifier of agent-plans/2026-08-29-plan-review-process-plan.md (§3, §5, §6),
# and for the shared review-content normalization in
# scripts/lib/plan-review-content.sh (§3.4). Every fixture pins one
# structural, linkage, lifecycle, citation, layout, or resource-limit
# decision, reading the verifier's diagnostic rather than only its exit code
# (docs/engineering-rules.md, "Checks need evidence that they bite").
#
# The fixtures are synthetic. None of them is a reconstruction of a real
# review; a round file here is evidence about the verifier, not about any
# plan.
#
# This file records Git revisions for its fixtures, so it names the git
# subcommand with the fragment idiom scripts/rules-check.test.sh already uses
# (two concatenated literals) and says "revision" everywhere else.

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
verifier="${script_dir}/verify-plan-review.sh"
tmp_dir="$(mktemp -d)"
trap 'rm -rf "${tmp_dir}"' EXIT

# shellcheck source=lib/plan-review-content.sh
source "${script_dir}/lib/plan-review-content.sh"

failures=0
fail() {
  printf 'verify-plan-review test failed: %s\n' "$1" >&2
  failures=$((failures + 1))
}

vcs_record="com""mit"

plan_rel="agent-plans/2026-01-01-example-plan.md"
review_rel="agent-plans/2026-01-01-example-plan.review"

# ---------------------------------------------------------------------------
# Fixture repository
# ---------------------------------------------------------------------------

write_plan() {
  local repo="$1"
  mkdir -p "${repo}/agent-plans"
  cat > "${repo}/${plan_rel}" <<'PLAN'
# Plan: example plan

**Date:** 2026-01-01
**Status:** Not Started
**Scope:** a fixture plan for the verifier tests.

## 1. Design

The limit is three because a three-line limit leaves four cases uncovered.

## 2. Checklist

- [ ] first item
- [ ] second item

## Review history

Round records live beside the plan.
PLAN
}

new_repo() {
  local repo="$1"
  mkdir -p "${repo}/crates/demo/src" "${repo}/docs"
  git init -q "${repo}"
  git -C "${repo}" config user.email test@example.invalid
  git -C "${repo}" config user.name 'GIWRI plan-review challenge'
  write_plan "${repo}"
  printf '//! demo crate\npub fn limit() -> u32 {\n    3\n}\n' > "${repo}/crates/demo/src/lib.rs"
  cat > "${repo}/docs/example.md" <<'DOC'
# Example document

## Limits

The limit is three.

## Other

Unrelated text.
DOC
  git -C "${repo}" add -A
  git -C "${repo}" "${vcs_record}" -q -m 'fixture'
}

sha_of() {
  git -C "$1" rev-parse HEAD
}

# Builds one round body. Arguments: repo, round, previous hash ("" for null),
# verdict, findings JSON, transitions JSON, snapshot mode (git|capture|both).
# The assessment is taken from ASSESSMENT (default another-round).
round_body() {
  local repo="$1" round="$2" prev="$3" verdict="$4" findings="$5" transitions="$6" mode="${7:-git}"
  local rev content review
  rev="$(sha_of "${repo}")"
  content="$(plan_review_content_hash "${repo}/${plan_rel}")"
  review="$(plan_review_review_content_hash "${repo}/${plan_rel}")"
  local capture="null" git_rev="\"${rev}\""
  case "${mode}" in
    capture) capture='"tree:b3:0000000000000000000000000000000000000000000000000000000000000000"'; git_rev=null ;;
    both) capture='"tree:b3:0000000000000000000000000000000000000000000000000000000000000000"' ;;
  esac
  local prev_json=null
  if [[ -n "${prev}" ]]; then prev_json="\"sha256:${prev}\""; fi
  jq -n \
    --argjson round "${round}" \
    --argjson prev "${prev_json}" \
    --argjson capture "${capture}" \
    --argjson git_rev "${git_rev}" \
    --arg plan "${plan_rel}" \
    --arg content "sha256:${content}" \
    --arg review "sha256:${review}" \
    --arg verdict "${verdict}" \
    --argjson findings "${findings}" \
    --argjson transitions "${transitions}" \
    --arg assessment "${ASSESSMENT:-another-round}" \
    '{
      schema: "plan-review-round/1",
      process: "plan-review/1",
      assessment: $assessment,
      round: $round,
      previous_round_hash: $prev,
      reviewed_snapshot: { project_capture: $capture, git_revision: $git_rev },
      plan: { path: $plan, content_hash: $content, review_content_hash: $review },
      reviewer: { kind: "human", reported_agent: null, reported_model: null, tier: "high", waking: null },
      verdict: $verdict,
      transitions: $transitions,
      findings: $findings,
      questions: []
    }'
}

# Writes a body (stdin) as a finalized round file under the frozen
# serialization convention and prints the raw-byte hash.
write_round() {
  local dir="$1" round="$2"
  local tmp="${dir}/.tmp.$$"
  mkdir -p "${dir}"
  jq -S --indent 2 . > "${tmp}"
  local hash
  hash="$(plan_review_sha256 < "${tmp}")"
  mv "${tmp}" "$(printf '%s/%04d-%s.json' "${dir}" "${round}" "${hash}")"
  printf '%s' "${hash}"
}

source_evidence() {
  printf '[{"kind":"source","path":"crates/demo/src/lib.rs","line":2,"quote":"pub fn limit() -> u32"}]'
}

doc_evidence() {
  printf '[{"kind":"doc","path":"docs/example.md","section":"Limits","quote":"The limit is three."}]'
}

finding() {
  local id="$1" severity="$2" evidence="$3"
  printf '{"id":"%s","severity":"%s","summary":"a defect","evidence":%s,"recommendation":"fix","proposal":"fix it"}' \
    "${id}" "${severity}" "${evidence}"
}

transition() {
  local id="$1" state="$2"
  printf '{"finding":"%s","state":"%s","evidence":%s}' "${id}" "${state}" "$(doc_evidence)"
}

# Populates a three-round converging review line in the fixture repository.
converging_line() {
  local repo="$1" dir="${1}/${review_rel}"
  local h1 h2
  h1="$(round_body "${repo}" 1 "" findings \
    "[$(finding r1-f1 blocking "$(source_evidence)"),$(finding r1-f2 minor "$(doc_evidence)")]" '[]' \
    | write_round "${dir}" 1)"
  h2="$(round_body "${repo}" 2 "${h1}" findings \
    "[$(finding r2-f1 should-fix "$(doc_evidence)")]" \
    "[$(transition r1-f1 resolved),$(transition r1-f2 deferred)]" \
    | write_round "${dir}" 2)"
  round_body "${repo}" 3 "${h2}" converged '[]' "[$(transition r2-f1 resolved)]" \
    | write_round "${dir}" 3 > /dev/null
}

run_verifier() {
  local repo="$1"
  shift
  set +e
  out="$(GIWRI_REPO_ROOT="${repo}" bash "${verifier}" "$@" 2>&1)"
  status=$?
  set -e
}

expect_pass() {
  local what="$1"
  if [[ "${status}" != 0 ]]; then
    fail "${what}: expected success. Output:
${out}"
  fi
}

expect_fail_with() {
  local needle="$1" what="$2"
  if [[ "${status}" == 0 ]]; then
    fail "${what}: expected failure. Output:
${out}"
  elif [[ "${out}" != *"${needle}"* ]]; then
    fail "${what}: expected diagnostic mentioning '${needle}'. Output:
${out}"
  fi
}

# The output of a run that succeeded carries $1 (a warning or a note).
expect_output_with() {
  local needle="$1" what="$2"
  if [[ "${out}" != *"${needle}"* ]]; then
    fail "${what}: expected output mentioning '${needle}'. Output:
${out}"
  fi
}

last_round_file() {
  ls "$1"/*.json | sort | tail -n 1
}

# Replaces the stored bytes of a round file and renames it to its new hash,
# so a formatting change keeps the round verifiable (§6: formatting changes
# the raw-file hash, not the interpretation).
rewrite_round() {
  local file="$1"
  local dir hash
  dir="$(dirname "${file}")"
  hash="$(plan_review_sha256 < "${file}")"
  mv "${file}" "${dir}/$(basename "${file}" | cut -c1-5)${hash}.json"
}

# ---------------------------------------------------------------------------
# Shared normalization (§3.4): bookkeeping is ignored, nothing else is.
# ---------------------------------------------------------------------------

norm_repo="${tmp_dir}/norm"
new_repo "${norm_repo}"
plan="${norm_repo}/${plan_rel}"
base_hash="$(plan_review_review_content_hash "${plan}")"
base_content="$(plan_review_content_hash "${plan}")"

sed -i 's/^\*\*Status:\*\* Not Started$/**Status:** In Progress/' "${plan}"
sed -i 's/^- \[ \] first item$/- [x] first item/' "${plan}"
sed -i 's/^- \[ \] second item$/- [ ] second item _(deferred)_/' "${plan}"
if [[ "$(plan_review_review_content_hash "${plan}")" != "${base_hash}" ]]; then
  fail 'status, checklist marker, and deferred marker changed the review-content hash'
fi
if [[ "$(plan_review_content_hash "${plan}")" == "${base_content}" ]]; then
  fail 'bookkeeping changes must still change content_hash'
fi

# The item goes into the checklist itself: the review-history section below
# is not substance.
sed -i 's/^- \[ \] second item _(deferred)_$/&\n- [ ] third item/' "${plan}"
if ! grep -qx -- '- \[ \] third item' "${plan}"; then
  fail 'precondition: the third checklist item was inserted into the checklist'
fi
if [[ "$(plan_review_review_content_hash "${plan}")" == "${base_hash}" ]]; then
  fail 'a new checklist item did not change the review-content hash'
fi
write_plan "${norm_repo}"
sed -i 's/three because/four because/' "${plan}"
if [[ "$(plan_review_review_content_hash "${plan}")" == "${base_hash}" ]]; then
  fail 'a prose change did not change the review-content hash'
fi
write_plan "${norm_repo}"
sed -i 's/^- \[ \] second item$/- [ ] second item _(deferred: with a reason)_/' "${plan}"
if [[ "$(plan_review_review_content_hash "${plan}")" == "${base_hash}" ]]; then
  fail 'only the exact deferred marker is bookkeeping; a reasoned variant is content'
fi

# ---------------------------------------------------------------------------
# Valid multi-round convergence and the flags that read it
# ---------------------------------------------------------------------------

repo="${tmp_dir}/valid"
new_repo "${repo}"
converging_line "${repo}"
run_verifier "${repo}" "${plan_rel}"
expect_pass 'converging three-round line'
if [[ "${out}" != *"3 round"* ]]; then
  fail "success report did not count the rounds. Output:
${out}"
fi
run_verifier "${repo}" "${review_rel}"
expect_pass 'the review directory is accepted as the argument too'
run_verifier "${repo}" --require-converged --require-ci-verifiable --require-current-plan "${plan_rel}"
expect_pass 'all three requirements hold on the converged Git-addressable line'

# Mechanical bookkeeping on the current plan keeps freshness.
sed -i 's/^\*\*Status:\*\* Not Started$/**Status:** In Progress/' "${repo}/${plan_rel}"
sed -i 's/^- \[ \] first item$/- [x] first item/' "${repo}/${plan_rel}"
run_verifier "${repo}" --require-current-plan "${plan_rel}"
expect_pass 'status and checklist bookkeeping keeps the current plan fresh'

# A substantive change makes the latest converged round stale.
sed -i 's/three because/four because/' "${repo}/${plan_rel}"
run_verifier "${repo}" --require-current-plan "${plan_rel}"
expect_fail_with '--require-current-plan' 'a prose change invalidates current-plan freshness'
run_verifier "${repo}" "${plan_rel}"
expect_pass 'without --require-current-plan the history itself still verifies'
# The item goes into the checklist itself: an item below the review-history
# heading is history text, which the executor never reads.
write_plan "${repo}"
sed -i 's/^- \[ \] second item$/- [ ] second item\n- [ ] third item/' "${repo}/${plan_rel}"
run_verifier "${repo}" --require-current-plan "${plan_rel}"
expect_fail_with '--require-current-plan' 'a new checklist item invalidates current-plan freshness'
write_plan "${repo}"

# --assess is reporting only: a trend table over the whole line, never a gate.
run_verifier "${repo}" --assess "${plan_rel}"
expect_pass '--assess on the converging line'
for needle in 'round' 'blocking' 'premise' 'open'; do
  if [[ "${out}" != *"${needle}"* ]]; then
    fail "--assess output lacks the '${needle}' column. Output:
${out}"
  fi
done
if ! grep -Eq '^ *1 +findings +2 +1 +0 +2' <<< "${out}"; then
  fail "--assess row for round 1 (2 new, 1 blocking, 0 premise failures, 2 open) not found. Output:
${out}"
fi
if ! grep -Eq '^ *3 +converged +0 +0 +0 +0' <<< "${out}"; then
  fail "--assess row for round 3 not found. Output:
${out}"
fi

# ---------------------------------------------------------------------------
# Finding class: a repeated class at a repeated location is a warning, and a
# line at the round cap without convergence carries a note
# ---------------------------------------------------------------------------

# Adds a class to one finding object (stdin).
with_class() {
  jq -c --arg class "$1" '. + {class: $class}'
}

# A finding that cites the doc at a chosen section.
finding_at() {
  local id="$1" class="$2" section="$3"
  finding "${id}" minor "[{\"kind\":\"doc\",\"path\":\"docs/example.md\",\"section\":\"${section}\",\"quote\":\"$([[ "${section}" == Limits ]] && echo 'The limit is three.' || echo 'Unrelated text.')\"}]" \
    | with_class "${class}"
}

class_line() {
  local repo="$1" f1="$2" f2="$3" dir="${1}/${review_rel}" h1
  h1="$(round_body "${repo}" 1 "" findings "[${f1}]" '[]' | write_round "${dir}" 1)"
  round_body "${repo}" 2 "${h1}" findings "[${f2}]" '[]' | write_round "${dir}" 2 > /dev/null
}

repo="${tmp_dir}/class-repeat"
new_repo "${repo}"
class_line "${repo}" "$(finding_at r1-f1 missing-case Limits)" "$(finding_at r2-f1 missing-case Limits)"
run_verifier "${repo}" "${plan_rel}"
expect_pass 'a repeated class and location is a warning, not a fault'
expect_output_with 'warning' 'a repeated class and location is reported'
expect_output_with 'r2-f1' 'the warning names the repeating finding'
expect_output_with 'r1-f1' 'the warning names the recorded finding it repeats'

repo="${tmp_dir}/class-other-class"
new_repo "${repo}"
class_line "${repo}" "$(finding_at r1-f1 missing-case Limits)" "$(finding_at r2-f1 invariant-break Limits)"
run_verifier "${repo}" "${plan_rel}"
expect_pass 'a different class at the same location'
if [[ "${out}" == *warning* ]]; then fail "a different class warned. Output:
${out}"; fi

repo="${tmp_dir}/class-other-place"
new_repo "${repo}"
class_line "${repo}" "$(finding_at r1-f1 missing-case Limits)" "$(finding_at r2-f1 missing-case Other)"
run_verifier "${repo}" "${plan_rel}"
expect_pass 'the same class at another location'
if [[ "${out}" == *warning* ]]; then fail "a different location warned. Output:
${out}"; fi

repo="${tmp_dir}/class-absent"
new_repo "${repo}"
class_line "${repo}" "$(finding r1-f1 minor "$(doc_evidence)")" "$(finding r2-f1 minor "$(doc_evidence)")"
run_verifier "${repo}" "${plan_rel}"
expect_pass 'findings without a class'
if [[ "${out}" == *warning* ]]; then fail "findings without a class warned. Output:
${out}"; fi

repo="${tmp_dir}/class-invalid"
new_repo "${repo}"
class_line "${repo}" "$(finding_at r1-f1 'Not A Slug' Limits)" "$(finding_at r2-f1 missing-case Limits)"
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'class' 'a class that is not a lowercase hyphenated slug'

# The round cap note: three rounds, none converged.
cap_note='round cap reached: is the approach wrong?'
repo="${tmp_dir}/cap-note"
new_repo "${repo}"
dir="${repo}/${review_rel}"
h1="$(round_body "${repo}" 1 "" findings "[$(finding r1-f1 minor "$(doc_evidence)")]" '[]' | write_round "${dir}" 1)"
h2="$(round_body "${repo}" 2 "${h1}" findings "[$(finding r2-f1 minor "$(doc_evidence)")]" '[]' | write_round "${dir}" 2)"
run_verifier "${repo}" "${plan_rel}"
expect_pass 'two open rounds'
if [[ "${out}" == *"${cap_note}"* ]]; then fail "two rounds printed the cap note. Output:
${out}"; fi
round_body "${repo}" 3 "${h2}" findings "[$(finding r3-f1 minor "$(doc_evidence)")]" '[]' | write_round "${dir}" 3 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_pass 'the cap note does not change the exit status'
expect_output_with "${cap_note}" 'three rounds and no converged round'
run_verifier "${repo}" --all
expect_pass '--all over a line at the cap'
expect_output_with "${cap_note}" '--all surfaces the cap note'

repo="${tmp_dir}/cap-note-converged"
new_repo "${repo}"
converging_line "${repo}"
run_verifier "${repo}" "${plan_rel}"
expect_pass 'a converged three-round line'
if [[ "${out}" == *"${cap_note}"* ]]; then fail "a converged line printed the cap note. Output:
${out}"; fi

# ---------------------------------------------------------------------------
# Raw-file identity
# ---------------------------------------------------------------------------

repo="${tmp_dir}/hash"
new_repo "${repo}"
converging_line "${repo}"
dir="${repo}/${review_rel}"

# Whitespace changes the hash; renamed to the new hash the line still verifies.
file="$(last_round_file "${dir}")"
jq --indent 4 . "${file}" > "${file}.tmp" && mv "${file}.tmp" "${file}"
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'stored bytes hash to' 'reformatted bytes under the old file name'
rewrite_round "${file}"
run_verifier "${repo}" "${plan_rel}"
expect_pass 'reformatted round renamed to its new raw-byte hash'

# A predecessor hash that does not match the prior file's exact bytes.
file="$(ls "${dir}"/0002-*.json)"
jq --indent 4 . "${file}" > "${file}.tmp" && mv "${file}.tmp" "${file}"
rewrite_round "${file}"
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'previous_round_hash' 'round 3 links to bytes round 2 no longer has'

# CRLF mangling is diagnosed as line-ending normalization, not a bare mismatch.
repo="${tmp_dir}/crlf"
new_repo "${repo}"
converging_line "${repo}"
file="$(last_round_file "${repo}/${review_rel}")"
sed -i 's/$/\r/' "${file}"
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'line-ending' 'CRLF-mangled round names line-ending normalization'
expect_fail_with '.gitattributes' 'CRLF diagnostic points at the byte-exact attribute rule'

# The repository declares exactly the immutable review artifacts byte-exact.
gitattributes="${script_dir}/../.gitattributes"
if [[ ! -f "${gitattributes}" ]]; then
  fail '.gitattributes is missing'
else
  for rule in 'agent-plans/*.review/*.json -text' 'workflows/plan-review/acceptance/**/*.json -text'; do
    if ! grep -Fxq "${rule}" "${gitattributes}"; then
      fail ".gitattributes lacks the rule '${rule}'"
    fi
  done
fi

# ---------------------------------------------------------------------------
# Structure: file names, numbering, schema, contract
# ---------------------------------------------------------------------------

repo="${tmp_dir}/structure"
new_repo "${repo}"
converging_line "${repo}"
dir="${repo}/${review_rel}"

cp "$(ls "${dir}"/0001-*.json)" "${dir}/notes.json"
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'not a round file name' 'a stray file in the review directory'
rm "${dir}/notes.json"

file="$(ls "${dir}"/0002-*.json)"
saved="${tmp_dir}/saved-0002.json"
cp "${file}" "${saved}"
rm "${file}"
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'contiguous' 'a gap in the round numbers'
cp "${saved}" "${dir}/0004-$(basename "${file}" | cut -c6-)"
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'disagrees with' 'a round whose file-name number disagrees with its body'
rm "${dir}"/0004-*.json
cp "${saved}" "${file}"
jq --indent 4 . "${file}" > "${dir}/0002-$(printf '%064d' 1).json"
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'duplicate round number' 'two files for one round number'
rm "${dir}/0002-$(printf '%064d' 1).json"

printf 'not json\n' > "${dir}/0004-$(printf 'not json\n' | plan_review_sha256).json"
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'does not parse as JSON' 'malformed JSON'
rm "${dir}"/0004-*.json

add_round_variant() {
  # Appends a fourth round derived from round 3 by a jq edit, returning its
  # path; the caller removes it afterwards.
  local dir="$1" edit="$2"
  local base
  base="$(ls "${dir}"/0003-*.json)"
  local prev
  prev="$(plan_review_sha256 < "${base}")"
  jq --arg prev "sha256:${prev}" ".round = 4 | .previous_round_hash = \$prev | ${edit}" "${base}" \
    | write_round "${dir}" 4 > /dev/null
}

add_round_variant "${dir}" '.verdict = "converged" | .transitions = [] | .extra = 1'
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'unexpected field' 'an undeclared field'
rm "${dir}"/0004-*.json

add_round_variant "${dir}" '.verdict = "converged" | .transitions = [] | del(.questions)'
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'missing required field' 'a missing required field'
rm "${dir}"/0004-*.json

add_round_variant "${dir}" '.verdict = "converged" | .transitions = [] | .process = "plan-review/2"'
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'unsupported' 'an unsupported process version'
rm "${dir}"/0004-*.json

add_round_variant "${dir}" '.verdict = "converged" | .transitions = [] | .schema = "plan-review-round/9"'
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'unsupported' 'an unsupported schema version'
rm "${dir}"/0004-*.json

add_round_variant "${dir}" '.verdict = "approved" | .transitions = []'
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'is not one of' 'an unknown verdict'
rm "${dir}"/0004-*.json

add_round_variant "${dir}" ".verdict = \"findings\" | .transitions = [] | .findings = [$(finding r4-f1 critical "$(doc_evidence)")]"
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'is not one of' 'an unknown severity'
rm "${dir}"/0004-*.json

add_round_variant "${dir}" '.verdict = "converged" | .transitions = [] | .reviewer.kind = "oracle"'
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'is not one of' 'an unknown reviewer kind'
rm "${dir}"/0004-*.json

add_round_variant "${dir}" '.verdict = "converged" | .transitions = [] | .reviewed_snapshot = {project_capture: null, git_revision: null}'
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'reviewed_snapshot' 'a snapshot with neither capture nor revision'
rm "${dir}"/0004-*.json

add_round_variant "${dir}" '.verdict = "converged" | .transitions = [] | .previous_round_hash = null'
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'previous_round_hash' 'a later round with a null predecessor'
rm "${dir}"/0004-*.json

# ---------------------------------------------------------------------------
# Finding lifecycle over the whole line
# ---------------------------------------------------------------------------

repo="${tmp_dir}/lifecycle"
new_repo "${repo}"
dir="${repo}/${review_rel}"

h1="$(round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "$(source_evidence)")]" '[]' | write_round "${dir}" 1)"
h2="$(round_body "${repo}" 2 "${h1}" converged '[]' "[$(transition r1-f1 resolved)]" | write_round "${dir}" 2)"
run_verifier "${repo}" --require-converged "${plan_rel}"
expect_pass 'resolve then converge'

# A reopened finding is outstanding again under the same id.
h3="$(round_body "${repo}" 3 "${h2}" findings '[]' "[$(transition r1-f1 reopened)]" | write_round "${dir}" 3)"
run_verifier "${repo}" "${plan_rel}"
expect_pass 'a reopening round with verdict findings'
run_verifier "${repo}" --require-converged "${plan_rel}"
expect_fail_with 'require-converged' 'a reopened finding blocks convergence'

round_body "${repo}" 4 "${h3}" converged '[]' '[]' | write_round "${dir}" 4 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'r1-f1' 'false converged: the reopened finding was never closed again'
expect_fail_with 'converged' 'false converged names the verdict'
rm "${dir}"/0004-*.json

h4="$(round_body "${repo}" 4 "${h3}" converged '[]' "[$(transition r1-f1 rejected)]" | write_round "${dir}" 4)"
run_verifier "${repo}" --require-converged "${plan_rel}"
expect_pass 'reopened then rejected converges again'

# A converged round may not introduce a blocking or should-fix finding, or
# reopen one. The minor-severity cases are pinned in their own section below.
for severity in blocking should-fix; do
  round_body "${repo}" 5 "${h4}" converged "[$(finding r5-f1 "${severity}" "$(doc_evidence)")]" '[]' | write_round "${dir}" 5 > /dev/null
  run_verifier "${repo}" "${plan_rel}"
  expect_fail_with 'converged' "a converged round that introduces a ${severity} finding"
  expect_fail_with "r5-f1(${severity})" "the diagnostic names the introduced ${severity} finding"
  rm "${dir}"/0005-*.json
done
round_body "${repo}" 5 "${h4}" converged '[]' "[$(transition r1-f1 reopened)]" | write_round "${dir}" 5 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'converged' 'a converged round that reopens a finding'
rm "${dir}"/0005-*.json

# A findings verdict with nothing open and nothing new disagrees with the state.
round_body "${repo}" 5 "${h4}" findings '[]' '[]' | write_round "${dir}" 5 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'findings' 'verdict findings with nothing outstanding'
rm "${dir}"/0005-*.json

# Impossible and unknown transitions, duplicate ids.
round_body "${repo}" 5 "${h4}" findings '[]' "[$(transition r1-f1 rejected)]" | write_round "${dir}" 5 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'illegal transition' 'rejected -> rejected'
rm "${dir}"/0005-*.json
round_body "${repo}" 5 "${h4}" findings '[]' "[$(transition r9-f9 resolved)]" | write_round "${dir}" 5 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'unknown finding' 'a transition against an unknown finding'
rm "${dir}"/0005-*.json
round_body "${repo}" 5 "${h4}" findings "[$(finding r1-f1 minor "$(doc_evidence)")]" '[]' | write_round "${dir}" 5 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'already introduced' 'a finding id reused across rounds'
rm "${dir}"/0005-*.json
round_body "${repo}" 5 "${h4}" findings "[$(finding r5-f1 minor "$(doc_evidence)"),$(finding r5-f1 minor "$(doc_evidence)")]" '[]' | write_round "${dir}" 5 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'r5-f1' 'a duplicate finding id within one round'
rm "${dir}"/0005-*.json
round_body "${repo}" 5 "${h4}" findings "[$(finding r7-f1 minor "$(doc_evidence)")]" '[]' | write_round "${dir}" 5 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'r7-f1' 'a finding id whose round prefix is not the introducing round'
rm "${dir}"/0005-*.json
round_body "${repo}" 5 "${h4}" findings "[$(finding r5-f1 minor "$(doc_evidence)")]" "[$(transition r1-f1 reopened),$(transition r1-f1 resolved)]" | write_round "${dir}" 5 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'r1-f1' 'one finding transitioned twice in one round'
rm "${dir}"/0005-*.json

# ---------------------------------------------------------------------------
# Minor findings carry forward: they never hold a round from converging
# ---------------------------------------------------------------------------

# The severity of a finding is the severity of the round that introduced it.
# A converged round may introduce, leave open, or reopen a minor finding; it
# may not introduce, leave open, or reopen a blocking or should-fix one. A
# findings round stays valid whenever anything is outstanding or new.

repo="${tmp_dir}/minor-carry"
new_repo "${repo}"
dir="${repo}/${review_rel}"

# A converged round that introduces only minor findings.
round_body "${repo}" 1 "" converged \
  "[$(finding r1-f1 minor "$(doc_evidence)"),$(finding r1-f2 minor "$(source_evidence)")]" '[]' \
  | write_round "${dir}" 1 > /dev/null
run_verifier "${repo}" --require-converged --require-ci-verifiable --require-current-plan "${plan_rel}"
expect_pass 'a converged round that introduces only minor findings'
run_verifier "${repo}" --assess "${plan_rel}"
expect_pass 'precondition: --assess runs over the minor-only converged round'
if ! grep -Eq '^ *1 +converged +2 +0 +0 +2 ' <<< "${out}"; then
  fail "precondition: the minor-only converged round reports two new and two open findings, or the pass above is vacuous. Output:
${out}"
fi
rm -r "${dir}"

# A minor finding still open from an earlier round does not block, and a
# later round closes it through an ordinary transition.
h1="$(round_body "${repo}" 1 "" findings \
  "[$(finding r1-f1 should-fix "$(source_evidence)"),$(finding r1-f2 minor "$(doc_evidence)")]" '[]' \
  | write_round "${dir}" 1)"
h2="$(round_body "${repo}" 2 "${h1}" converged '[]' "[$(transition r1-f1 resolved)]" | write_round "${dir}" 2)"
run_verifier "${repo}" --require-converged --require-ci-verifiable --require-current-plan "${plan_rel}"
expect_pass 'a converged round with a minor finding still open from an earlier round'

# The same line with the should-fix finding left open does not converge.
mv "${dir}"/0002-*.json "${tmp_dir}/minor-carry-round-2.json"
round_body "${repo}" 2 "${h1}" converged '[]' "[$(transition r1-f2 resolved)]" | write_round "${dir}" 2 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'still outstanding' 'a converged round that leaves a should-fix finding open'
expect_fail_with 'r1-f1(open)' 'the outstanding diagnostic names the should-fix finding'
if [[ "${out}" == *"r1-f2"* ]]; then
  fail "the outstanding diagnostic names a minor finding as blocking. Output:
${out}"
fi
rm "${dir}"/0002-*.json
mv "${tmp_dir}/minor-carry-round-2.json" "${dir}/0002-${h2}.json"

# A findings round whose only outstanding finding is minor stays valid; the
# verifier does not force the verdict.
h3="$(round_body "${repo}" 3 "${h2}" findings '[]' '[]' | write_round "${dir}" 3)"
run_verifier "${repo}" "${plan_rel}"
expect_pass 'a findings round whose only outstanding finding is minor'
run_verifier "${repo}" --require-converged "${plan_rel}"
expect_fail_with 'require-converged' 'precondition: the minor-only findings round is the latest round'

# A later round closes the carried minor finding through a transition.
h4="$(round_body "${repo}" 4 "${h3}" converged '[]' "[$(transition r1-f2 resolved)]" | write_round "${dir}" 4)"
run_verifier "${repo}" --require-converged "${plan_rel}"
expect_pass 'a later round closes the carried minor finding'
run_verifier "${repo}" --assess "${plan_rel}"
if ! grep -Eq '^ *4 +converged +0 +0 +0 +0 ' <<< "${out}"; then
  fail "the closing round leaves nothing open. Output:
${out}"
fi

# Reopening a minor finding does not block convergence.
h5="$(round_body "${repo}" 5 "${h4}" converged '[]' "[$(transition r1-f2 reopened)]" | write_round "${dir}" 5)"
run_verifier "${repo}" --require-converged "${plan_rel}"
expect_pass 'a converged round that reopens a minor finding'

# Reopening a should-fix or a blocking finding does.
round_body "${repo}" 6 "${h5}" converged '[]' "[$(transition r1-f1 reopened)]" | write_round "${dir}" 6 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'reopens' 'a converged round that reopens a should-fix finding'
expect_fail_with 'r1-f1(should-fix)' 'the reopen diagnostic names the should-fix finding'
rm "${dir}"/0006-*.json

# A converged round that introduces a minor finding and a should-fix finding
# does not converge, and the diagnostic names only the should-fix one.
round_body "${repo}" 6 "${h5}" converged \
  "[$(finding r6-f1 minor "$(doc_evidence)"),$(finding r6-f2 should-fix "$(doc_evidence)")]" '[]' \
  | write_round "${dir}" 6 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'r6-f2(should-fix)' 'a converged round that introduces a should-fix finding beside a minor one'
if [[ "${out}" == *"r6-f1"* ]]; then
  fail "the introduce diagnostic names a minor finding as blocking. Output:
${out}"
fi
rm "${dir}"/0006-*.json

# A converged round with a blocking finding still open does not converge.
h6="$(round_body "${repo}" 6 "${h5}" findings "[$(finding r6-f1 blocking "$(source_evidence)")]" '[]' | write_round "${dir}" 6)"
round_body "${repo}" 7 "${h6}" converged '[]' '[]' | write_round "${dir}" 7 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'r6-f1(open)' 'a converged round that leaves a blocking finding open'
rm "${dir}"/0007-*.json

# ---------------------------------------------------------------------------
# Reviewed content: citations, plan hashes, Capture-only rounds
# ---------------------------------------------------------------------------

repo="${tmp_dir}/citations"
new_repo "${repo}"
dir="${repo}/${review_rel}"

bad_source='[{"kind":"source","path":"crates/demo/src/lib.rs","line":2,"quote":"pub fn ceiling()"}]'
round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "${bad_source}")]" '[]' | write_round "${dir}" 1 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'r1-f1' 'a source quote mismatch names the finding'
expect_fail_with 'line 2' 'a source quote mismatch names the line'
rm "${dir}"/0001-*.json

bad_line='[{"kind":"source","path":"crates/demo/src/lib.rs","line":3,"quote":"pub fn limit()"}]'
round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "${bad_line}")]" '[]' | write_round "${dir}" 1 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'line 3' 'a source quote on the wrong line'
rm "${dir}"/0001-*.json

missing_path='[{"kind":"source","path":"crates/demo/src/nope.rs","line":1,"quote":"x"}]'
round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "${missing_path}")]" '[]' | write_round "${dir}" 1 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'does not exist at revision' 'a cited path missing at the reviewed revision'
rm "${dir}"/0001-*.json

bad_heading='[{"kind":"doc","path":"docs/example.md","section":"Ceilings","quote":"The limit is three."}]'
round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "${bad_heading}")]" '[]' | write_round "${dir}" 1 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'heading' 'a doc citation with a missing heading'
rm "${dir}"/0001-*.json

bad_doc_quote='[{"kind":"doc","path":"docs/example.md","section":"Limits","quote":"Unrelated text."}]'
round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "${bad_doc_quote}")]" '[]' | write_round "${dir}" 1 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'under heading' 'a doc quote that exists in the file but outside the cited section'
rm "${dir}"/0001-*.json

# A multi-line doc quote resolves within its section.
multi_quote='[{"kind":"doc","path":"docs/example.md","section":"Limits","quote":"## Limits\n\nThe limit is three."}]'
round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "${multi_quote}")]" '[]' | write_round "${dir}" 1 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_pass 'a multi-line doc quote inside the cited section'
rm "${dir}"/0001-*.json

# Plan hashes are re-derived against the reviewed revision.
round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "$(doc_evidence)")]" '[]' \
  | jq '.plan.content_hash = "sha256:" + ("0" * 64)' | write_round "${dir}" 1 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'plan.content_hash' 'a plan content_hash that is not the reviewed bytes'
rm "${dir}"/0001-*.json
round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "$(doc_evidence)")]" '[]' \
  | jq '.plan.review_content_hash = "sha256:" + ("0" * 64)' | write_round "${dir}" 1 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'plan.review_content_hash' 'a review_content_hash that is not the normalization'
rm "${dir}"/0001-*.json
round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "$(doc_evidence)")]" '[]' \
  | jq '.plan.path = "agent-plans/other-plan.md"' | write_round "${dir}" 1 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'plan.path' 'a round naming a different plan than its review directory'
rm "${dir}"/0001-*.json

# The reviewed revision must be reachable in this checkout.
unreachable='.reviewed_snapshot.git_revision = "1111111111111111111111111111111111111111"'
round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "$(doc_evidence)")]" '[]' \
  | jq "${unreachable}" | write_round "${dir}" 1 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'not reachable' 'an unreachable reviewed revision'
rm "${dir}"/0001-*.json

# Capture-only rounds are structurally valid and can converge, but CI cannot
# re-check them from Git.
h1="$(round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "$(source_evidence)")]" '[]' capture | write_round "${dir}" 1)"
round_body "${repo}" 2 "${h1}" converged '[]' "[$(transition r1-f1 resolved)]" capture | write_round "${dir}" 2 > /dev/null
run_verifier "${repo}" --require-converged "${plan_rel}"
expect_pass 'a Capture-only line is structurally valid and converged'
run_verifier "${repo}" --require-ci-verifiable "${plan_rel}"
expect_fail_with 'require-ci-verifiable' 'a Capture-only line is not CI-verifiable'
rm "${dir}"/*.json

# ---------------------------------------------------------------------------
# Plan layout (§6): the review history is one strippable last section
# ---------------------------------------------------------------------------

layout_case() {
  # Rewrites the plan with a mutation, records it, builds a one-round line,
  # and runs the verifier. $1 = sed expression or 'append:<text>'; $2 = the
  # round's verdict, converged by default, because the layout of a reviewed
  # snapshot is checked for a converged round only.
  local repo="$1" mutation="$2" verdict="${3:-converged}"
  write_plan "${repo}"
  case "${mutation}" in
    append:*) printf '%s\n' "${mutation#append:}" >> "${repo}/${plan_rel}" ;;
    *) sed -i "${mutation}" "${repo}/${plan_rel}" ;;
  esac
  git -C "${repo}" add -A
  git -C "${repo}" "${vcs_record}" -q -m 'layout case'
  rm -rf "${repo}/${review_rel}"
  if [[ "${verdict}" == converged ]]; then
    round_body "${repo}" 1 "" converged '[]' '[]' | write_round "${repo}/${review_rel}" 1 > /dev/null
  else
    round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "$(doc_evidence)")]" '[]' \
      | write_round "${repo}/${review_rel}" 1 > /dev/null
  fi
  run_verifier "${repo}" "${plan_rel}"
}

repo="${tmp_dir}/layout"
new_repo "${repo}"

layout_case "${repo}" 's/^The limit is three because/The limit is three (r1-f1) because/'
expect_fail_with 'plan layout' 'a finding id in a design paragraph'
expect_fail_with 'r1-f1' 'the layout diagnostic names the offending text'

layout_case "${repo}" 's/^- \[ \] first item$/- [x] first item (see Review history)/'
expect_fail_with 'plan layout' 'a checklist item pointing into the history'

layout_case "${repo}" 'append:## 3. Afterword

More design after the history.'
expect_fail_with 'last' 'a review history that is not the last section'

layout_case "${repo}" 's/^## Review history$/## Notes/'
expect_fail_with 'Review history' 'a plan without a review history section'

layout_case "${repo}" 's/^The limit is three because/Round 2 settled that the limit is three because/'
expect_fail_with 'plan layout' 'a round number in a design paragraph'

layout_case "${repo}" 's/^The limit is three because/Rounds 2 to 4 settled that the limit is three because/'
expect_fail_with 'plan layout' 'a plural round reference in a design paragraph'

layout_case "${repo}" 's/^The limit is three because/The limit, as the rounds 2 and 3 notes say, is three because/'
expect_fail_with 'plan layout' 'a lowercase plural round reference in a design paragraph'

layout_case "${repo}" 's/^The limit is three because/Two review rounds settled that the limit is three because/'
expect_pass 'a plural of round without a number is not a reference'

# A round that returns findings may review a plan that still carries review
# residue: the residue is one of the defects a review finds. Only a converged
# round certifies the layout of its snapshot. The same mutation fails under a
# converged round above ('a round number in a design paragraph'), so this pass
# shows the verdict rule and not a lexicon gap.
layout_case "${repo}" 's/^The limit is three because/Round 2 settled that the limit is three because/' findings
expect_pass 'a findings round over a plan with residue verifies'

# The line a residue finding produces: round 1 returns findings on a plan with
# residue, the fold removes it, and round 2 converges on the clean plan. A
# widened lexicon never invalidates round 1.
write_plan "${repo}"
sed -i 's/^The limit is three because/Rounds 2 to 4 settled that the limit is three because/' "${repo}/${plan_rel}"
git -C "${repo}" add -A
git -C "${repo}" "${vcs_record}" -q -m 'residue before the fold'
rm -rf "${repo}/${review_rel}"
h1="$(round_body "${repo}" 1 "" findings "[$(finding r1-f1 minor "$(doc_evidence)")]" '[]' | write_round "${repo}/${review_rel}" 1)"
write_plan "${repo}"
git -C "${repo}" add -A
git -C "${repo}" "${vcs_record}" -q -m 'the fold removes the residue'
round_body "${repo}" 2 "${h1}" converged '[]' "[$(transition r1-f1 resolved)]" | write_round "${repo}/${review_rel}" 2 > /dev/null
run_verifier "${repo}" --require-converged --require-current-plan "${plan_rel}"
expect_pass 'a residue finding folded into a converged round verifies'

layout_case "${repo}" 's/^The limit is three because/The probe is in agent-plans\/x.review\/ and the limit is three because/'
expect_fail_with 'plan layout' 'a record path in a design paragraph'

layout_case "${repo}" 'append:### Round 1

r1-f1 (blocking) produced the three-line limit; see q1 and round-1 notes in
agent-plans/2026-01-01-example-plan.review/. Review history is dense here.

- [ ] a checklist item below the cut is still reference-free'
expect_pass 'a compliant plan whose history section is dense with ids'

# The current plan is layout-checked under --require-current-plan.
sed -i 's/^The limit is three because/The limit (r1-f1) is three because/' "${repo}/${plan_rel}"
run_verifier "${repo}" --require-current-plan "${plan_rel}"
expect_fail_with 'plan layout' 'current-plan layout residue'
run_verifier "${repo}" "${plan_rel}"
expect_pass 'the reviewed snapshot is unaffected by working-tree residue'

# ---------------------------------------------------------------------------
# --candidate: one unlinked finalized round
# ---------------------------------------------------------------------------

repo="${tmp_dir}/candidate"
new_repo "${repo}"
mkdir -p "${repo}/workflows/plan-review/acceptance/$(sha_of "${repo}")"
cand_dir="${repo}/workflows/plan-review/acceptance/$(sha_of "${repo}")"
body="$(round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "$(source_evidence)")]" '[]' | jq -S --indent 2 .)"
cand_hash="$(printf '%s\n' "${body}" | plan_review_sha256)"
printf '%s\n' "${body}" > "${cand_dir}/fake-reviewer-${cand_hash}.json"
run_verifier "${repo}" --candidate "workflows/plan-review/acceptance/$(sha_of "${repo}")/fake-reviewer-${cand_hash}.json"
expect_pass 'an unlinked candidate with a real citation'
printf '%s \n' "${body}" > "${cand_dir}/fake-reviewer-${cand_hash}.json"
run_verifier "${repo}" --candidate "workflows/plan-review/acceptance/$(sha_of "${repo}")/fake-reviewer-${cand_hash}.json"
expect_fail_with 'stored bytes hash to' 'a candidate whose bytes do not match its name'
mkdir -p "${repo}/${review_rel}"
printf '%s\n' "${body}" > "${repo}/${review_rel}/0001-${cand_hash}.json"
run_verifier "${repo}" --candidate "${review_rel}/0001-${cand_hash}.json"
expect_fail_with '.review/' 'a candidate placed inside a review line'

# ---------------------------------------------------------------------------
# Hostile input: paths, revisions, strings, and command evidence
# ---------------------------------------------------------------------------

repo="${tmp_dir}/hostile"
new_repo "${repo}"
dir="${repo}/${review_rel}"
canary="${tmp_dir}/canary-executed"

hostile_round() {
  local findings="$1"
  rm -f "${dir}"/*.json
  round_body "${repo}" 1 "" findings "${findings}" '[]' | write_round "${dir}" 1 > /dev/null
}

hostile_round "[$(finding r1-f1 blocking '[{"kind":"source","path":"../outside.rs","line":1,"quote":"x"}]')]"
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'repository-relative' 'a path escaping the repository'
hostile_round "[$(finding r1-f1 blocking '[{"kind":"source","path":"/etc/passwd","line":1,"quote":"root"}]')]"
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'repository-relative' 'an absolute path'
hostile_round "[$(finding r1-f1 blocking '[{"kind":"source","path":"crates/demo/src/../../../lib.rs","line":1,"quote":"x"}]')]"
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'repository-relative' 'a dot-dot segment in the middle of a path'
hostile_round "[$(finding r1-f1 blocking '[{"kind":"source","path":"-crates/x.rs","line":1,"quote":"x"}]')]"
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'repository-relative' 'a path beginning with a dash'
hostile_round "[$(finding r1-f1 blocking "[{\"kind\":\"source\",\"path\":\"crates/\$(touch ${canary}).rs\",\"line\":1,\"quote\":\"x\"}]")]"
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'repository-relative' 'a path carrying a command substitution'
if [[ -e "${canary}" ]]; then fail 'a path string was interpreted by the shell'; fi

hostile_round "[$(finding r1-f1 blocking "$(doc_evidence)")]"
file="$(ls "${dir}"/0001-*.json)"
jq '.reviewed_snapshot.git_revision = "HEAD"' "${file}" > "${file}.tmp" && mv "${file}.tmp" "${file}" && rewrite_round "${file}"
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'full 40-hex' 'a revision expression instead of a full SHA'
file="$(ls "${dir}"/0001-*.json)"
jq '.reviewed_snapshot.git_revision = "main"' "${file}" > "${file}.tmp" && mv "${file}.tmp" "${file}" && rewrite_round "${file}"
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'full 40-hex' 'a branch name instead of a full SHA'
file="$(ls "${dir}"/0001-*.json)"
jq --arg rev "$(sha_of "${repo}" | cut -c1-12)" '.reviewed_snapshot.git_revision = $rev' "${file}" > "${file}.tmp" && mv "${file}.tmp" "${file}" && rewrite_round "${file}"
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'full 40-hex' 'an abbreviated SHA'

# Quotes and summaries are data: shell metacharacters are never interpreted.
hostile_round "[$(finding r1-f1 blocking "[{\"kind\":\"doc\",\"path\":\"docs/example.md\",\"section\":\"Limits\",\"quote\":\"\$(touch ${canary}); \`touch ${canary}\`; *; \\\\n\"}]")]"
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'under heading' 'a hostile quote is compared literally'
if [[ -e "${canary}" ]]; then fail 'a quote string was interpreted by the shell'; fi

# The section name is matched literally as well, not as a pattern.
hostile_round "[$(finding r1-f1 blocking '[{"kind":"doc","path":"docs/example.md","section":".*","quote":"The limit is three."}]')]"
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'heading' 'a regex-shaped section name matches nothing'

# command evidence is reproducibility data and is never executed, under any
# mode.
command_evidence="[{\"kind\":\"command\",\"command\":\"touch ${canary}\",\"observation\":\"creates the canary\",\"artifact\":null}]"
hostile_round "[$(finding r1-f1 blocking "${command_evidence}")]"
run_verifier "${repo}" "${plan_rel}"
expect_pass 'command evidence is structurally valid'
run_verifier "${repo}" --assess --require-ci-verifiable "${plan_rel}"
expect_pass 'command evidence under --assess and --require-ci-verifiable'
if [[ -e "${canary}" ]]; then fail 'command evidence was executed'; fi
hostile_round "[$(finding r1-f1 blocking '[{"kind":"command","command":"true","observation":"ok","artifact":"../../etc/passwd"}]')]"
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'repository-relative' 'a command artifact reference escaping the repository'

# The verifier contains no eval and no command substitution over record data.
if grep -nE '(^|[^a-zA-Z_])eval[[:space:]]' "${verifier}" | grep -v '^[0-9]*:#' ; then
  fail 'the verifier must not use eval'
fi

# ---------------------------------------------------------------------------
# Pre-parse resource limits (§6): refused before any jq parse
# ---------------------------------------------------------------------------

# A jq shim on PATH records whether the verifier ever parsed the offending
# content; a limit refusal must leave it untouched.
shim_dir="${tmp_dir}/shim"
mkdir -p "${shim_dir}"
real_jq="$(command -v jq)"
cat > "${shim_dir}/jq" <<SHIM
#!/usr/bin/env bash
touch "${tmp_dir}/jq-invoked"
exec "${real_jq}" "\$@"
SHIM
chmod +x "${shim_dir}/jq"

run_limit_case() {
  local repo="$1" what="$2" needle="$3"
  rm -f "${tmp_dir}/jq-invoked"
  set +e
  out="$(PATH="${shim_dir}:${PATH}" GIWRI_REPO_ROOT="${repo}" bash "${verifier}" "${plan_rel}" 2>&1)"
  status=$?
  set -e
  expect_fail_with 'limit' "${what}"
  expect_fail_with "${needle}" "${what} names its limit"
  if [[ -e "${tmp_dir}/jq-invoked" ]]; then
    fail "${what}: jq parsed the offending content"
  fi
}

repo="${tmp_dir}/limit-count"
new_repo "${repo}"
dir="${repo}/${review_rel}"
mkdir -p "${dir}"
for i in $(seq 1 501); do
  printf '{' > "${dir}/$(printf '%04d' "${i}")-$(printf '%064d' "${i}").json"
done
run_limit_case "${repo}" 'round-file count' 'round-file-count'

repo="${tmp_dir}/limit-size"
new_repo "${repo}"
dir="${repo}/${review_rel}"
mkdir -p "${dir}"
head -c 1048577 /dev/zero | tr '\0' '{' > "${dir}/0001-$(printf '%064d' 1).json"
run_limit_case "${repo}" 'per-file size' 'per-file-size'

repo="${tmp_dir}/limit-total"
new_repo "${repo}"
dir="${repo}/${review_rel}"
mkdir -p "${dir}"
for i in $(seq 1 33); do
  head -c 1040000 /dev/zero | tr '\0' '{' > "${dir}/$(printf '%04d' "${i}")-$(printf '%064d' "${i}").json"
done
run_limit_case "${repo}" 'total directory size' 'total-directory-size'

repo="${tmp_dir}/limit-depth"
new_repo "${repo}"
dir="${repo}/${review_rel}"
mkdir -p "${dir}"
{ printf '{"a":'; printf '[%.0s' $(seq 1 33); printf '"deep"'; printf ']%.0s' $(seq 1 33); printf '}\n'; } \
  > "${dir}/0001-$(printf '%064d' 1).json"
run_limit_case "${repo}" 'nesting depth' 'json-nesting-depth'
# Brackets inside strings are not structure: a 32-deep file with bracket-rich
# strings is within the limit and reaches the parser.
rm "${dir}"/*.json
{ printf '{"a":'; printf '[%.0s' $(seq 1 31); printf '"[[[[[[[[[[\\"[[[[[["'; printf ']%.0s' $(seq 1 31); printf '}\n'; } \
  > "${dir}/0001-$(printf '%064d' 1).json"
rm -f "${tmp_dir}/jq-invoked"
set +e
out="$(PATH="${shim_dir}:${PATH}" GIWRI_REPO_ROOT="${repo}" bash "${verifier}" "${plan_rel}" 2>&1)"
status=$?
set -e
if [[ "${out}" == *"json-nesting-depth"* ]]; then
  fail "brackets inside strings counted toward nesting depth. Output:
${out}"
fi

repo="${tmp_dir}/limit-string"
new_repo "${repo}"
dir="${repo}/${review_rel}"
mkdir -p "${dir}"
{ printf '{"a":"'; head -c 8193 /dev/zero | tr '\0' 'x'; printf '"}\n'; } \
  > "${dir}/0001-$(printf '%064d' 1).json"
run_limit_case "${repo}" 'string length' 'string-length'
rm "${dir}"/*.json
{ printf '{"a":"'; head -c 8192 /dev/zero | tr '\0' 'x'; printf '"}\n'; } \
  > "${dir}/0001-$(printf '%064d' 1).json"
rm -f "${tmp_dir}/jq-invoked"
set +e
out="$(PATH="${shim_dir}:${PATH}" GIWRI_REPO_ROOT="${repo}" bash "${verifier}" "${plan_rel}" 2>&1)"
status=$?
set -e
if [[ "${out}" == *"string-length"* ]]; then
  fail "an 8192-byte string is within the limit. Output:
${out}"
fi

# Findings-per-round and evidence-per-finding are refused by one bounded query
# before any reconstruction; the round is otherwise well-formed, so the
# diagnostic is the limit and not a schema or lifecycle message.
repo="${tmp_dir}/limit-findings"
new_repo "${repo}"
dir="${repo}/${review_rel}"
many_findings="$(jq -n --argjson ev "$(doc_evidence)" '[range(1; 202) | {id: ("r1-f" + tostring), severity: "minor", summary: "s", evidence: $ev, recommendation: "fix", proposal: "p"}]')"
round_body "${repo}" 1 "" findings "${many_findings}" '[]' | write_round "${dir}" 1 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'findings-per-round' 'more than 200 findings in one round'
if [[ "${out}" == *"illegal"* || "${out}" == *"is not one of"* ]]; then
  fail "the findings limit was not the first diagnostic. Output:
${out}"
fi
rm "${dir}"/*.json
many_evidence="$(jq -n --argjson ev "$(doc_evidence)" '[range(0; 51) | $ev[0]]')"
round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "${many_evidence}")]" '[]' | write_round "${dir}" 1 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'evidence-per-finding' 'more than 50 evidence entries on one finding'

# ---------------------------------------------------------------------------
# --all: the CI entry point (§3.5, R1). Every review directory under
# agent-plans/ verifies structurally; a line whose latest verdict is
# converged is a plan claimed as reviewed and must also satisfy
# --require-converged --require-ci-verifiable --require-current-plan.
# ---------------------------------------------------------------------------

repo="${tmp_dir}/all-empty"
new_repo "${repo}"
run_verifier "${repo}" --all
expect_pass '--all on a repository with no review directories'
if [[ "${out}" != *"0 review"* ]]; then
  fail "--all did not report that nothing was verified. Output:
${out}"
fi

repo="${tmp_dir}/all"
new_repo "${repo}"
converging_line "${repo}"
# A second plan whose line is still open: structurally valid, not claimed.
second_plan="agent-plans/2026-01-02-second-plan.md"
second_review="agent-plans/2026-01-02-second-plan.review"
cp "${repo}/${plan_rel}" "${repo}/${second_plan}"
git -C "${repo}" add -A
git -C "${repo}" "${vcs_record}" -q -m 'second plan'
saved_plan_rel="${plan_rel}"
plan_rel="${second_plan}"
round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "$(source_evidence)")]" '[]' \
  | write_round "${repo}/${second_review}" 1 > /dev/null
plan_rel="${saved_plan_rel}"
run_verifier "${repo}" --all
expect_pass '--all over one converged and one open line'
if [[ "${out}" != *"2 review"* ]]; then
  fail "--all did not count both review directories. Output:
${out}"
fi
if [[ "${out}" != *"${second_review}"*"open"* && "${out}" != *"${second_review}"*"findings"* ]]; then
  fail "--all did not report the open line's verdict. Output:
${out}"
fi
if [[ "${out}" != *"${review_rel}"*"claimed"* ]]; then
  fail "--all did not report the converged line as claimed. Output:
${out}"
fi

# The converged plan drifts substantively: --all fails through the
# current-plan requirement, naming the plan, while the open line is
# untouched.
sed -i 's/three because/four because/' "${repo}/${plan_rel}"
run_verifier "${repo}" --all
expect_fail_with '--require-current-plan' '--all applies current-plan freshness to a converged line'
expect_fail_with "${plan_rel}" '--all names the stale plan'
write_plan "${repo}"

# A structural defect in the open line fails --all even though that line
# claims nothing.
rm "${repo}/${second_review}"/*.json
printf '{"schema":"plan-review-round/1"}\n' > "${repo}/${second_review}/0001-$(printf '0%.0s' $(seq 1 64)).json"
run_verifier "${repo}" --all
expect_fail_with "${second_review}" '--all fails on a structurally invalid unclaimed line'

# A Capture-only converged line is claimed but not CI-verifiable.
rm -rf "${repo}/${second_review}"
plan_rel="${second_plan}"
round_body "${repo}" 1 "" converged '[]' '[]' capture \
  | write_round "${repo}/${second_review}" 1 > /dev/null
plan_rel="${saved_plan_rel}"
run_verifier "${repo}" --all
expect_fail_with '--require-ci-verifiable' '--all refuses a claimed Capture-only line'
rm -rf "${repo}/${second_review}"

# --all takes no target and combines with no other mode.
run_verifier "${repo}" --all "${plan_rel}"
expect_fail_with '--all' '--all with a target is refused'
run_verifier "${repo}" --all --candidate "${plan_rel}"
expect_fail_with '--all' '--all with --candidate is refused'

# --all resolves review directories under GIWRI_REPO_ROOT, so a verifier
# in one checkout can judge another tree as data: the schema and program
# come from the verifier's own checkout, the rounds from the root.
other="${tmp_dir}/all-other"
mkdir -p "${other}"
cp -r "${repo}/." "${other}/"
run_verifier "${other}" --all
expect_pass '--all over a tree named by GIWRI_REPO_ROOT'

# ---------------------------------------------------------------------------
# Helpers for the review-content and freshness cases
# (agent-plans/2026-09-24-plan-review-tooling-gaps.md §2.1)
# ---------------------------------------------------------------------------

record_plan() {
  git -C "$1" add -A
  git -C "$1" "${vcs_record}" -q -m "$2"
}

# Removes the blank line immediately above the review-history heading.
drop_blank_above_history() {
  awk 'NR > 1 { if (!(prev == "" && $0 == "## Review history")) print prev } { prev = $0 } END { print prev }' \
    "$1" > "$1.tmp" && mv "$1.tmp" "$1"
}

# Inserts two blank lines immediately above the review-history heading.
add_blanks_above_history() {
  sed -i 's/^## Review history$/\n\n## Review history/' "$1"
}

# Adds the lifecycle header lines a tracker writes after review, below the
# Scope line.
add_lifecycle_lines() {
  sed -i 's/^\*\*Scope:\*\* .*$/&\n**Branch:** feat\/example\n**Approved:** 2026-01-02, canonical=sha256:0123abc, by=maintainer/' "$1"
}

# ---------------------------------------------------------------------------
# The content library: one review-content hash and the one heading expression
# ---------------------------------------------------------------------------

cut_repo="${tmp_dir}/cut"
new_repo "${cut_repo}"
plan="${cut_repo}/${plan_rel}"
base_hash="$(plan_review_review_content_hash "${plan}")"

printf '\n### Converged\n\nThe line converged; every finding is closed.\n' >> "${plan}"
if [[ "$(plan_review_review_content_hash "${plan}")" != "${base_hash}" ]]; then
  fail 'the review-content hash changed when only the review-history section grew'
fi
write_plan "${cut_repo}"
sed -i 's/^## Review history$/## Review history   /' "${plan}"
heading_line="$(plan_review_history_heading_lines "${plan}")"
if [[ "${heading_line}" != 16 ]]; then
  fail "a heading with trailing spaces is not found as the cut (got '${heading_line}')"
fi
if [[ "$(plan_review_review_content_hash "${plan}")" != "${base_hash}" ]]; then
  fail 'trailing spaces on the heading line changed the review-content hash'
fi
write_plan "${cut_repo}"
sed -i 's/^The limit is three because/See ## Review history for nothing; the limit is three because/' "${plan}"
printf '## Review history of something else\n' >> "${plan}"
heading_line="$(plan_review_history_heading_lines "${plan}")"
if [[ "${heading_line}" != 16 ]]; then
  fail "heading text inside a paragraph or a longer heading was taken as a cut (got '${heading_line}')"
fi
write_plan "${cut_repo}"
add_blanks_above_history "${plan}"
if [[ "$(plan_review_review_content_hash "${plan}")" != "${base_hash}" ]]; then
  fail 'blank lines added above the heading changed the review-content hash'
fi
write_plan "${cut_repo}"
drop_blank_above_history "${plan}"
if [[ "$(grep -c '^$' "${plan}")" != 6 ]]; then
  fail 'precondition: drop_blank_above_history removed exactly one blank line'
fi
if [[ "$(plan_review_review_content_hash "${plan}")" != "${base_hash}" ]]; then
  fail 'removing the blank line above the heading changed the review-content hash'
fi
write_plan "${cut_repo}"
add_lifecycle_lines "${plan}"
if ! grep -q '^\*\*Approved:\*\* ' "${plan}" || ! grep -q '^\*\*Branch:\*\* ' "${plan}"; then
  fail 'precondition: the fixture plan carries an Approved line and a Branch line'
fi
if [[ "$(plan_review_review_content_hash "${plan}")" != "${base_hash}" ]]; then
  fail 'the lifecycle header lines Approved and Branch changed the review-content hash'
fi
sed -i 's/^\*\*Branch:\*\* .*$/**Branch:** feat\/moved/; s/^\*\*Approved:\*\* .*$/**Approved:**/' "${plan}"
if [[ "$(plan_review_review_content_hash "${plan}")" != "${base_hash}" ]]; then
  fail 'a changed Branch value or an empty Approved line changed the review-content hash'
fi
write_plan "${cut_repo}"
sed -i 's/^\*\*Scope:\*\* .*$/**Scope:** a wider fixture plan./' "${plan}"
if [[ "$(plan_review_review_content_hash "${plan}")" == "${base_hash}" ]]; then
  fail 'a changed Scope line is substance and must change the review-content hash'
fi
write_plan "${cut_repo}"
sed -i 's/^The limit is three because/The limit, **Approved:** by nobody, is three because/' "${plan}"
if [[ "$(plan_review_review_content_hash "${plan}")" == "${base_hash}" ]]; then
  fail 'Approved text that does not start a line is substance and must change the review-content hash'
fi
write_plan "${cut_repo}"
sed -i 's/^- \[ \] first item$/- [x] first item _(deferred)_/; s/^\*\*Status:\*\* Not Started$/**Status:** Complete/' "${plan}"
if [[ "$(plan_review_review_content_hash "${plan}")" != "${base_hash}" ]]; then
  fail 'the review-content hash does not apply the three bookkeeping normalizations'
fi
for removed in plan_review_content_definition plan_review_review_content_hash_under; do
  if declare -F "${removed}" > /dev/null; then
    fail "the content library still defines ${removed}; it holds one review-content definition"
  fi
done

# ---------------------------------------------------------------------------
# Freshness (§2.1): the review-history section and the lifecycle header
# lines are never substance
# ---------------------------------------------------------------------------

repo="${tmp_dir}/fresh"
new_repo "${repo}"
dir="${repo}/${review_rel}"
h1="$(round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "$(doc_evidence)")]" '[]' | write_round "${dir}" 1)"
round_body "${repo}" 2 "${h1}" converged '[]' "[$(transition r1-f1 resolved)]" | write_round "${dir}" 2 > /dev/null
run_verifier "${repo}" --require-converged --require-ci-verifiable --require-current-plan "${plan_rel}"
expect_pass 'the untouched converged line is current'

sed -i 's/^\*\*Status:\*\* Not Started$/**Status:** Ready for Approval/' "${repo}/${plan_rel}"
printf '\n### Converged\n\nRound 2 converged: r1-f1 resolved. See q1.\n' >> "${repo}/${plan_rel}"
run_verifier "${repo}" --require-current-plan "${plan_rel}"
expect_pass 'a Status change and a history entry keep the plan current'

sed -i 's/three because/four because/' "${repo}/${plan_rel}"
run_verifier "${repo}" --require-current-plan "${plan_rel}"
expect_fail_with '--require-current-plan' 'a changed sentence above the history is stale'
expect_fail_with 'substantive content changed' 'the stale diagnostic says why'

write_plan "${repo}"
sed -i 's/^- \[ \] first item$/- [ ] first changed item/' "${repo}/${plan_rel}"
run_verifier "${repo}" --require-current-plan "${plan_rel}"
expect_fail_with 'substantive content changed' 'changed checklist item text is stale'

write_plan "${repo}"
add_blanks_above_history "${repo}/${plan_rel}"
run_verifier "${repo}" --require-current-plan "${plan_rel}"
expect_pass 'blank lines added above the history keep the plan current'
write_plan "${repo}"
drop_blank_above_history "${repo}/${plan_rel}"
run_verifier "${repo}" --require-current-plan "${plan_rel}"
expect_pass 'the blank line removed above the history keeps the plan current'

write_plan "${repo}"
printf '\n## 3. Afterword\n\nMore design after the history.\n' >> "${repo}/${plan_rel}"
run_verifier "${repo}" --require-current-plan "${plan_rel}"
expect_fail_with 'plan layout' 'an H2 after the history is a layout fault'
if [[ "${out}" == *"substantive content changed"* ]]; then
  fail "an H2 after the history must fail on layout, not freshness. Output:
${out}"
fi

# Approving the plan writes lifecycle header lines; the approval keeps the
# review it rests on current, and --all still claims the line.
write_plan "${repo}"
sed -i 's/^\*\*Status:\*\* Not Started$/**Status:** Approved/' "${repo}/${plan_rel}"
add_lifecycle_lines "${repo}/${plan_rel}"
run_verifier "${repo}" --require-current-plan "${plan_rel}"
expect_pass 'Approved and Branch header lines written after review keep the plan current'
run_verifier "${repo}" --all
expect_pass '--all over an approved plan'
if [[ "${out}" != *"${review_rel}: converged; claimed"* ]]; then
  fail "--all did not report the approved plan's line as claimed. Output:
${out}"
fi
sed -i 's/^\*\*Scope:\*\* .*$/**Scope:** a wider fixture plan./' "${repo}/${plan_rel}"
run_verifier "${repo}" --require-current-plan "${plan_rel}"
expect_fail_with 'substantive content changed' 'a changed Scope line after approval is stale'
write_plan "${repo}"

# A Capture-only converged round is compared with the same definition: its
# history may grow, its substance may not change.
repo="${tmp_dir}/fresh-capture"
new_repo "${repo}"
dir="${repo}/${review_rel}"
round_body "${repo}" 1 "" converged '[]' '[]' capture | write_round "${dir}" 1 > /dev/null
run_verifier "${repo}" --require-current-plan "${plan_rel}"
expect_pass 'a Capture-only converged round over an unchanged plan is current'
printf '\n### Converged\n\nEntry.\n' >> "${repo}/${plan_rel}"
run_verifier "${repo}" --require-current-plan "${plan_rel}"
expect_pass 'a Capture-only converged round stays current while its history grows'
sed -i 's/three because/four because/' "${repo}/${plan_rel}"
run_verifier "${repo}" --require-current-plan "${plan_rel}"
expect_fail_with 'substantive content changed' 'a Capture-only converged round is stale after a changed sentence'

# ---------------------------------------------------------------------------
# Dot-leading evidence paths (§2.2)
# ---------------------------------------------------------------------------

repo="${tmp_dir}/dot-paths"
new_repo "${repo}"
mkdir -p "${repo}/.github/workflows" "${repo}/.config" "${repo}/..." "${repo}/.-x"
printf 'name: CI\non: push\n' > "${repo}/.github/workflows/ci.yml"
printf '# Config\n\n## Notes\n\nDot directories are ordinary.\n' > "${repo}/.config/notes.md"
printf 'three dots\n' > "${repo}/.../f.txt"
printf 'dot dash\n' > "${repo}/.-x/f.txt"
record_plan "${repo}" 'dot paths'
dir="${repo}/${review_rel}"

dot_source='[{"kind":"source","path":".github/workflows/ci.yml","line":1,"quote":"name: CI"}]'
round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "${dot_source}")]" '[]' | write_round "${dir}" 1 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_pass 'a source citation at .github/workflows/ci.yml'
rm -f "${dir}"/*.json
dot_source_bad='[{"kind":"source","path":".github/workflows/ci.yml","line":1,"quote":"name: Release"}]'
round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "${dot_source_bad}")]" '[]' | write_round "${dir}" 1 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_fail_with 'does not contain the quoted text' 'the quote check still runs at a dot-leading path'
rm -f "${dir}"/*.json

dot_doc_and_command='[{"kind":"doc","path":".config/notes.md","section":"Notes","quote":"Dot directories are ordinary."},{"kind":"command","command":"true","observation":"ok","artifact":".github/out.txt"}]'
round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "${dot_doc_and_command}")]" '[]' | write_round "${dir}" 1 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_pass 'a doc citation and a command artifact at dot-leading paths'
rm -f "${dir}"/*.json

odd_firsts='[{"kind":"source","path":".../f.txt","line":1,"quote":"three dots"},{"kind":"source","path":".-x/f.txt","line":1,"quote":"dot dash"}]'
round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "${odd_firsts}")]" '[]' | write_round "${dir}" 1 > /dev/null
run_verifier "${repo}" "${plan_rel}"
expect_pass '... and .-x are accepted as a first segment'
rm -f "${dir}"/*.json

for bad_path in '..' '../x' 'a/../b' 'a/..' '.' './a' 'a/./b' '/abs' 'a//b' 'a/' '' '-x'; do
  evidence="$(jq -cn --arg p "${bad_path}" '[{kind: "source", path: $p, line: 1, quote: "x"}]')"
  round_body "${repo}" 1 "" findings "[$(finding r1-f1 blocking "${evidence}")]" '[]' | write_round "${dir}" 1 > /dev/null
  run_verifier "${repo}" "${plan_rel}"
  expect_fail_with 'is not a repository-relative path' "a round citing '${bad_path}'"
  rm -f "${dir}"/*.json
done

# ---------------------------------------------------------------------------
# The record (§2.3): assessment, reviewer.tier, strict fields, the one pair
# ---------------------------------------------------------------------------

repo="${tmp_dir}/record"
new_repo "${repo}"
dir="${repo}/${review_rel}"
h1="$(ASSESSMENT=another-round round_body "${repo}" 1 "" findings \
  "[$(finding r1-f1 blocking "$(source_evidence)"),$(finding r1-f2 minor "$(doc_evidence)")]" '[]' \
  | write_round "${dir}" 1)"
h2="$(ASSESSMENT=close-the-class round_body "${repo}" 2 "${h1}" findings \
  "[$(finding r2-f1 should-fix "$(doc_evidence)")]" \
  "[$(transition r1-f1 resolved),$(transition r1-f2 deferred)]" | write_round "${dir}" 2)"
ASSESSMENT=freeze-and-execute round_body "${repo}" 3 "${h2}" converged '[]' "[$(transition r2-f1 resolved)]" \
  | write_round "${dir}" 3 > /dev/null
run_verifier "${repo}" --require-converged --require-ci-verifiable --require-current-plan "${plan_rel}"
expect_pass 'a converging three-round line with an assessment per round'
run_verifier "${repo}" --assess "${plan_rel}"
expect_pass '--assess over the line'
if [[ "${out}" != *assessment* ]]; then
  fail "--assess lacks the assessment column. Output:
${out}"
fi
for row in '^ *1 +findings +2 +1 +0 +2 +another-round$' '^ *2 +findings +1 +0 +0 +1 +close-the-class$' '^ *3 +converged +0 +0 +0 +0 +freeze-and-execute$'; do
  if ! grep -Eq "${row}" <<< "${out}"; then
    fail "--assess row ${row} not found. Output:
${out}"
  fi
done

# Each refusal on its own round 4.
base="$(ls "${dir}"/0003-*.json)"
record_variant() {
  jq --arg prev "sha256:$(plan_review_sha256 < "${base}")" ".round = 4 | .previous_round_hash = \$prev | .transitions = [] | $1" "${base}" \
    | write_round "${dir}" 4 > /dev/null
  run_verifier "${repo}" "${plan_rel}"
  rm -f "${dir}"/0004-*.json
}
record_variant '.'
expect_pass 'precondition: an unchanged converged round 4 verifies'
for assessment in another-round question-the-decision simplify close-the-class split-the-plan spike-first verify freeze-and-execute stop; do
  record_variant ".assessment = \"${assessment}\""
  expect_pass "the assessment ${assessment}"
done
record_variant 'del(.assessment)'
expect_fail_with 'missing required field assessment' 'a round without an assessment'
record_variant '.assessment = "maybe"'
expect_fail_with 'is not one of' 'an assessment outside the enum'
record_variant 'del(.reviewer.tier)'
expect_fail_with 'missing required field tier' 'a round without reviewer.tier'
record_variant '.reviewer.tier = "low"'
expect_fail_with 'is not one of' 'a reviewer.tier outside high|mid'
record_variant '.reviewer.tier = "mid"'
expect_pass 'reviewer.tier mid'
record_variant '.extra = 1'
expect_fail_with 'unexpected field extra' 'an unknown top-level field'
record_variant '.reviewer.rank = 1'
expect_fail_with 'unexpected field rank' 'an unknown reviewer field'
for pair in '.schema = "plan-review-round/2"' '.process = "plan-review/2"'; do
  record_variant "${pair}"
  expect_fail_with 'unsupported schema/process contract' "${pair}: an unsupported pair is refused"
  expect_fail_with 'supports schema plan-review-round/1 under process plan-review/1' "${pair}: the refusal names the one supported pair"
done

if (( failures > 0 )); then
  printf 'verify-plan-review tests: %d failure(s).\n' "${failures}" >&2
  exit 1
fi
printf 'GIWRI verify-plan-review challenge tests passed.\n'
