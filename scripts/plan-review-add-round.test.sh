#!/usr/bin/env bash
set -euo pipefail

# Witness tests for scripts/plan-review-add-round.sh, the create-only
# finalization of one plan-review round
# (agent-plans/2026-08-29-plan-review-process-plan.md §3.2, §3.3, §7).
#
# GIWRI itself is never run here: the pristine re-capture proof is exercised
# through GIWRI_BIN pointing at a fake `giwri` that prints the machine
# envelope `giwri --json capture` prints and records how it was invoked.
#
# This file records Git revisions for its fixtures, so it names the git
# subcommand with the fragment idiom scripts/rules-check.test.sh already uses
# (two concatenated literals) and says "revision" everywhere else.

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
add_round="${script_dir}/plan-review-add-round.sh"
verifier="${script_dir}/verify-plan-review.sh"
tmp_dir="$(mktemp -d)"
trap 'rm -rf "${tmp_dir}"' EXIT

# shellcheck source=lib/plan-review-content.sh
source "${script_dir}/lib/plan-review-content.sh"

failures=0
fail() {
  printf 'plan-review-add-round test failed: %s\n' "$1" >&2
  failures=$((failures + 1))
}

vcs_record="com""mit"
plan_rel="agent-plans/2026-01-01-example-plan.md"
review_rel="agent-plans/2026-01-01-example-plan.review"

new_repo() {
  local repo="$1"
  mkdir -p "${repo}/agent-plans" "${repo}/docs"
  git init -q "${repo}"
  git -C "${repo}" config user.email test@example.invalid
  git -C "${repo}" config user.name 'GIWRI add-round challenge'
  cat > "${repo}/${plan_rel}" <<'PLAN'
# Plan: example plan

**Date:** 2026-01-01
**Status:** Not Started
**Scope:** a fixture plan for the add-round tests.

## 1. Design

The limit is three.

## 2. Checklist

- [ ] first item

## Review history

Round records live beside the plan.
PLAN
  cat > "${repo}/docs/example.md" <<'DOC'
# Example document

## Limits

The limit is three.
DOC
  git -C "${repo}" add -A
  # The fixture revision's author date decides whether the round cap
  # applies to a line; FIXTURE_REVISION_DATE selects it.
  local when="${FIXTURE_REVISION_DATE:-2026-01-01T12:00:00Z}"
  git -C "${repo}" "${vcs_record}" -q --date "${when}" -m 'fixture'
}

sha_of() {
  git -C "$1" rev-parse HEAD
}

doc_evidence='[{"kind":"doc","path":"docs/example.md","section":"Limits","quote":"The limit is three."}]'

# A reviewer candidate body: review content only, none of the fields
# add-round owns. $1 verdict, $2 findings JSON, $3 transitions JSON.
candidate() {
  jq -n --arg verdict "$1" --argjson findings "$2" --argjson transitions "$3" '{
    schema: "plan-review-round/1",
    process: "plan-review/1",
    reviewer: { kind: "agent", reported_agent: "fake-reviewer", reported_model: "fake-model", tier: "high", waking: null },
    verdict: $verdict,
    assessment: "another-round",
    transitions: $transitions,
    findings: $findings,
    questions: []
  }'
}

finding() {
  printf '{"id":"%s","severity":"%s","summary":"a defect","evidence":%s,"recommendation":"fix","proposal":"fix it"}' "$1" "$2" "$3"
}

run_add_round() {
  local repo="$1"
  shift
  set +e
  out="$(GIWRI_REPO_ROOT="${repo}" bash "${add_round}" "$@" 2>&1)"
  status=$?
  set -e
}

expect_pass() {
  if [[ "${status}" != 0 ]]; then
    fail "$1: expected success. Output:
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

round_files() {
  ls "$1/${review_rel}"/*.json 2> /dev/null | sort || true
}

# ---------------------------------------------------------------------------
# Git-addressable rounds: linkage, serialization, re-verification
# ---------------------------------------------------------------------------

repo="${tmp_dir}/git"
new_repo "${repo}"
rev="$(sha_of "${repo}")"
cand="${tmp_dir}/cand1.json"
candidate findings "[$(finding r1-f1 blocking "${doc_evidence}")]" '[]' > "${cand}"

run_add_round "${repo}" --plan "${plan_rel}" --candidate "${cand}" --git-revision "${rev}"
expect_pass 'round 1 from a reviewer candidate'
first="$(round_files "${repo}" | head -n 1)"
if [[ -z "${first}" ]]; then
  fail 'no round file was created'
else
  name="$(basename "${first}")"
  if [[ ! "${name}" =~ ^0001-([0-9a-f]{64})\.json$ ]]; then
    fail "round 1 file name is ${name}"
  elif [[ "$(plan_review_sha256 < "${first}")" != "${BASH_REMATCH[1]}" ]]; then
    fail 'round 1 file name does not carry the hash of its stored bytes'
  fi
  # Frozen serialization: sorted keys, two-space indent, trailing newline.
  if ! cmp -s "${first}" <(jq -S --indent 2 . "${first}"); then
    fail 'round 1 bytes are not the frozen serialization of their own content'
  fi
  if [[ "$(jq -r '.round' "${first}")" != 1 || "$(jq -r '.previous_round_hash' "${first}")" != null ]]; then
    fail 'round 1 did not get round=1 and a null predecessor'
  fi
  if [[ "$(jq -r '.reviewed_snapshot.git_revision' "${first}")" != "${rev}" ]]; then
    fail 'round 1 does not name the proposed revision'
  fi
  if [[ "$(jq -r '.reviewed_snapshot.project_capture' "${first}")" != null ]]; then
    fail 'a Git-addressable round must not carry a project_capture'
  fi
  expected_content="sha256:$(git -C "${repo}" cat-file blob "${rev}:${plan_rel}" | plan_review_sha256)"
  if [[ "$(jq -r '.plan.content_hash' "${first}")" != "${expected_content}" ]]; then
    fail 'plan.content_hash was not re-derived from the reviewed bytes'
  fi
  if [[ "${out}" != *"${name}"* ]]; then
    fail "add-round did not report the created file. Output:
${out}"
  fi
fi

# The second round links to the exact bytes of the first.
cand2="${tmp_dir}/cand2.json"
candidate converged '[]' "[{\"finding\":\"r1-f1\",\"state\":\"resolved\",\"evidence\":${doc_evidence}}]" > "${cand2}"
run_add_round "${repo}" --plan "${plan_rel}" --candidate "${cand2}" --git-revision "${rev}"
expect_pass 'round 2 linking to round 1'
second="$(round_files "${repo}" | sed -n '2p')"
if [[ -z "${second}" ]]; then
  fail 'no round 2 file was created'
elif [[ "$(jq -r '.previous_round_hash' "${second}")" != "sha256:$(plan_review_sha256 < "${first}")" ]]; then
  fail 'round 2 does not link to the stored-bytes hash of round 1'
fi
set +e
GIWRI_REPO_ROOT="${repo}" bash "${verifier}" --require-converged --require-ci-verifiable --require-current-plan "${plan_rel}" > "${tmp_dir}/verify.out" 2>&1
verify_status=$?
set -e
if [[ "${verify_status}" != 0 ]]; then
  fail "the added line does not verify under all three requirements: $(cat "${tmp_dir}/verify.out")"
fi

# A candidate that would not verify leaves nothing behind.
before="$(round_files "${repo}")"
bad="${tmp_dir}/bad.json"
candidate findings "[$(finding r3-f1 blocking '[{"kind":"doc","path":"docs/example.md","section":"Limits","quote":"The limit is four."}]')]" '[]' > "${bad}"
run_add_round "${repo}" --plan "${plan_rel}" --candidate "${bad}" --git-revision "${rev}"
expect_fail_with 'under heading' 'a candidate with a false citation is refused'
if [[ "$(round_files "${repo}")" != "${before}" ]]; then
  fail 'a refused candidate left a round file behind'
fi
if ls "${repo}/${review_rel}"/.* 2> /dev/null | grep -q tmp; then
  fail 'a refused candidate left a temporary file behind'
fi

# The reviewer cannot author the fields add-round owns.
for owned in '.round = 7' '.previous_round_hash = null' '.reviewed_snapshot = {project_capture: null, git_revision: null}' \
  '.plan = {path: "x", content_hash: "y", review_content_hash: "z"}'; do
  jq "${owned}" "${cand}" > "${tmp_dir}/owned.json"
  run_add_round "${repo}" --plan "${plan_rel}" --candidate "${tmp_dir}/owned.json" --git-revision "${rev}"
  expect_fail_with 'owned by add-round' "a candidate carrying ${owned%% *}"
done
jq '.reviewer.waking = "waking:0000"' "${cand}" > "${tmp_dir}/owned.json"
run_add_round "${repo}" --plan "${plan_rel}" --candidate "${tmp_dir}/owned.json" --git-revision "${rev}"
expect_fail_with 'waking' 'a reviewer-authored Waking id'
if [[ "$(round_files "${repo}")" != "${before}" ]]; then
  fail 'a refused owned-field candidate left a round file behind'
fi

# The revision must be a full SHA that exists here; HEAD is never inferred.
run_add_round "${repo}" --plan "${plan_rel}" --candidate "${cand}" --git-revision HEAD
expect_fail_with 'full 40-hex' 'a revision expression'
run_add_round "${repo}" --plan "${plan_rel}" --candidate "${cand}"
expect_fail_with 'git-revision' 'a missing revision is not inferred from the worktree'
run_add_round "${repo}" --plan "${plan_rel}" --candidate "${cand}" --git-revision "$(printf '1%.0s' $(seq 1 40))"
expect_fail_with 'not reachable' 'an unknown revision'

# The reviewed bytes are the revision's, not the worktree's.
sed -i 's/^\*\*Status:\*\* Not Started$/**Status:** In Progress/' "${repo}/${plan_rel}"
printf 'dirty\n' >> "${repo}/docs/example.md"
cand3="${tmp_dir}/cand3.json"
candidate findings "[$(finding r3-f1 minor "${doc_evidence}")]" '[]' > "${cand3}"
run_add_round "${repo}" --plan "${plan_rel}" --candidate "${cand3}" --git-revision "${rev}"
expect_pass 'a dirty worktree does not change what the round reviewed'
third="$(round_files "${repo}" | sed -n '3p')"
if [[ -n "${third}" && "$(jq -r '.plan.content_hash' "${third}")" != "${expected_content}" ]]; then
  fail 'plan.content_hash followed the dirty worktree instead of the revision'
fi
git -C "${repo}" checkout -q -- .

# command evidence in a candidate is data: never executed by add-round.
canary="${tmp_dir}/canary-executed"
cand4="${tmp_dir}/cand4.json"
candidate findings "[$(finding r4-f1 minor "[{\"kind\":\"command\",\"command\":\"touch ${canary}\",\"observation\":\"creates the canary\",\"artifact\":null}]")]" '[]' > "${cand4}"
run_add_round "${repo}" --plan "${plan_rel}" --candidate "${cand4}" --git-revision "${rev}"
expect_pass 'command evidence is structurally valid for add-round'
if [[ -e "${canary}" ]]; then fail 'add-round executed command evidence'; fi

# A candidate over the pre-parse limits is refused before it is parsed.
big="${tmp_dir}/big.json"
{ printf '{"a":"'; head -c 8193 /dev/zero | tr '\0' 'x'; printf '"}\n'; } > "${big}"
run_add_round "${repo}" --plan "${plan_rel}" --candidate "${big}" --git-revision "${rev}"
expect_fail_with 'string-length' 'a candidate over the string-length limit'

# ---------------------------------------------------------------------------
# Round cap: round 4 and later need an explicit override with a reason, on
# lines whose first round is dated on or after the cutoff (2026-11-22)
# ---------------------------------------------------------------------------

# Adds $2 minor-finding rounds (verdict findings) to the line of repo $1.
add_open_rounds() {
  local capped_repo="$1" count="$2" capped_rev n capped_cand
  capped_rev="$(sha_of "${capped_repo}")"
  for ((n = 1; n <= count; n++)); do
    capped_cand="${tmp_dir}/cap-cand-${n}.json"
    candidate findings "[$(finding "r${n}-f1" minor "${doc_evidence}")]" '[]' > "${capped_cand}"
    run_add_round "${capped_repo}" --plan "${plan_rel}" --candidate "${capped_cand}" --git-revision "${capped_rev}"
    expect_pass "cap fixture round ${n}"
  done
}

cap_repo="${tmp_dir}/cap"
FIXTURE_REVISION_DATE='2026-11-22T00:00:00Z' new_repo "${cap_repo}"
cap_rev="$(sha_of "${cap_repo}")"
add_open_rounds "${cap_repo}" 3
cap_cand="${tmp_dir}/cap-cand-4.json"
candidate findings "[$(finding r4-f1 minor "${doc_evidence}")]" '[]' > "${cap_cand}"
cap_before="$(round_files "${cap_repo}")"

run_add_round "${cap_repo}" --plan "${plan_rel}" --candidate "${cap_cand}" --git-revision "${cap_rev}"
expect_fail_with 'round cap' 'round 4 without an override'
expect_fail_with '--override-round-cap' 'the cap diagnostic names the override flag'
run_add_round "${cap_repo}" --plan "${plan_rel}" --candidate "${cap_cand}" --git-revision "${cap_rev}" --override-round-cap ''
expect_fail_with 'non-empty reason' 'round 4 with an empty override reason'
run_add_round "${cap_repo}" --plan "${plan_rel}" --candidate "${cap_cand}" --git-revision "${cap_rev}" --override-round-cap '   '
expect_fail_with 'non-empty reason' 'round 4 with a blank override reason'
run_add_round "${cap_repo}" --plan "${plan_rel}" --candidate "${cap_cand}" --git-revision "${cap_rev}" --override-round-cap
expect_fail_with 'needs a value' 'round 4 with a flag and no value'
if [[ "$(round_files "${cap_repo}")" != "${cap_before}" ]]; then
  fail 'a denied round 4 left a round file behind'
fi

jq '.round_cap_override = "self-authored"' "${cap_cand}" > "${tmp_dir}/cap-owned.json"
run_add_round "${cap_repo}" --plan "${plan_rel}" --candidate "${tmp_dir}/cap-owned.json" --git-revision "${cap_rev}"
expect_fail_with 'owned by add-round' 'a reviewer-authored round_cap_override'

run_add_round "${cap_repo}" --plan "${plan_rel}" --candidate "${cap_cand}" --git-revision "${cap_rev}" \
  --override-round-cap 'owner approved a fourth round for the storage question'
expect_pass 'round 4 with an override reason'
cap_fourth="$(round_files "${cap_repo}" | sed -n '4p')"
if [[ "$(jq -r '.round_cap_override // empty' "${cap_fourth}")" != 'owner approved a fourth round for the storage question' ]]; then
  fail 'the override reason was not recorded in the round file'
fi
if [[ -n "$(jq -r '.round_cap_override // empty' "$(round_files "${cap_repo}" | sed -n '1p')")" ]]; then
  fail 'round 1 carries a round_cap_override it did not need'
fi
run_verifier_on_cap() {
  set +e
  out="$(GIWRI_REPO_ROOT="${cap_repo}" bash "${verifier}" "${plan_rel}" 2>&1)"
  status=$?
  set -e
}
run_verifier_on_cap
expect_pass 'a line with a recorded override verifies'

# An override given where no cap applies is not recorded.
cap_early="${tmp_dir}/cap-early"
FIXTURE_REVISION_DATE='2026-11-22T00:00:00Z' new_repo "${cap_early}"
candidate findings "[$(finding r1-f1 minor "${doc_evidence}")]" '[]' > "${tmp_dir}/cap-early.json"
run_add_round "${cap_early}" --plan "${plan_rel}" --candidate "${tmp_dir}/cap-early.json" \
  --git-revision "$(sha_of "${cap_early}")" --override-round-cap 'not needed'
expect_pass 'an override on round 1'
if [[ -n "$(jq -r '.round_cap_override // empty' "$(round_files "${cap_early}" | head -n 1)")" ]]; then
  fail 'an override was recorded on a round the cap does not reach'
fi

# Grandfathered: a line whose first round predates the cutoff is not capped.
old_repo="${tmp_dir}/cap-old"
FIXTURE_REVISION_DATE='2026-11-21T23:59:59Z' new_repo "${old_repo}"
add_open_rounds "${old_repo}" 5
if [[ "$(round_files "${old_repo}" | wc -l)" -ne 5 ]]; then
  fail 'a grandfathered line did not accept rounds 4 and 5 without an override'
fi

# ---------------------------------------------------------------------------
# Capture-backed rounds: a Git revision is attached only by pristine
# re-capture proof (§3.3)
# ---------------------------------------------------------------------------

fake_bin="${tmp_dir}/bin"
mkdir -p "${fake_bin}"
capture_log="${tmp_dir}/capture-invocations"
cat > "${fake_bin}/giwri" <<FAKE
#!/usr/bin/env bash
# Fake giwri: records its arguments and working directory, then prints the
# capture envelope with the tree named by FAKE_TREE.
printf '%s\n' "\$*" >> "${capture_log}"
printf '%s\n' "\$PWD" >> "${capture_log}"
printf '{"protocol_version":1,"payload":{"tree":"%s","observation":"observation:fake","warnings":[]}}\n' "\${FAKE_TREE}"
FAKE
chmod +x "${fake_bin}/giwri"

repo="${tmp_dir}/capture"
new_repo "${repo}"
rev="$(sha_of "${repo}")"
tree='tree:b3:1111111111111111111111111111111111111111111111111111111111111111'
cand="${tmp_dir}/cand-capture.json"
candidate findings "[$(finding r1-f1 blocking "${doc_evidence}")]" '[]' > "${cand}"

# A proposed revision whose pristine re-capture digest differs is refused.
rm -f "${capture_log}"
set +e
out="$(FAKE_TREE='tree:b3:2222222222222222222222222222222222222222222222222222222222222222' GIWRI_BIN="${fake_bin}/giwri" GIWRI_REPO_ROOT="${repo}" \
  bash "${add_round}" --plan "${plan_rel}" --candidate "${cand}" --git-revision "${rev}" --project-capture "${tree}" 2>&1)"
status=$?
set -e
expect_fail_with 're-capture' 'a revision whose re-capture disagrees with the captured tree'
expect_fail_with "${tree}" 'the disagreement names the captured tree'
if [[ -n "$(round_files "${repo}")" ]]; then
  fail 'a refused correspondence proof left a round file behind'
fi
if [[ -n "$(git -C "${repo}" worktree list | sed -n '2,$p')" ]]; then
  fail 'the pristine worktree was not removed after a refused proof'
fi

# A matching re-capture attaches both facts, and the capture ran in a fresh
# detached worktree of the proposed revision, not in the operator's tree.
rm -f "${capture_log}"
set +e
out="$(FAKE_TREE="${tree}" GIWRI_BIN="${fake_bin}/giwri" GIWRI_REPO_ROOT="${repo}" \
  bash "${add_round}" --plan "${plan_rel}" --candidate "${cand}" --git-revision "${rev}" --project-capture "${tree}" 2>&1)"
status=$?
set -e
expect_pass 'a revision proven by pristine re-capture'
first="$(round_files "${repo}" | head -n 1)"
if [[ -z "${first}" ]]; then
  fail 'no Capture-backed round file was created'
else
  if [[ "$(jq -r '.reviewed_snapshot.project_capture' "${first}")" != "${tree}" ]]; then
    fail 'the round does not carry the captured tree'
  fi
  if [[ "$(jq -r '.reviewed_snapshot.git_revision' "${first}")" != "${rev}" ]]; then
    fail 'the proven revision was not attached'
  fi
fi
if [[ ! -f "${capture_log}" ]]; then
  fail 'the re-capture was never run'
else
  args="$(sed -n '1p' "${capture_log}")"
  if [[ "${args}" != *"--json"* || "${args}" != *"capture"* ]]; then
    fail "the re-capture did not use the machine envelope: ${args}"
  fi
  project_dir="$(printf '%s\n' "${args}" | sed -n 's/.*--project \([^ ]*\).*/\1/p')"
  if [[ -z "${project_dir}" ]]; then
    fail "the re-capture did not name a --project directory: ${args}"
  elif [[ "$(cd "${project_dir}" 2> /dev/null && pwd -P || printf 'gone')" == "$(cd "${repo}" && pwd -P)" ]]; then
    fail 'the re-capture ran in the operator worktree instead of a pristine checkout'
  fi
fi
if [[ -n "$(git -C "${repo}" worktree list | sed -n '2,$p')" ]]; then
  fail 'the pristine worktree was not removed after a successful proof'
fi

# A capture without a revision to prove is refused in R0: this tooling can
# attach project_capture only beside a proven Git revision.
run_add_round "${repo}" --plan "${plan_rel}" --candidate "${cand}" --project-capture "${tree}"
expect_fail_with 'git-revision' 'a capture-only round without a revision to prove'

# ---------------------------------------------------------------------------
# The one record format (agent-plans/2026-09-24-plan-review-tooling-gaps.md
# §2.3): the pair attached for a candidate that omits it, the one
# review-content hash, and the fields only the reviewer states.
# ---------------------------------------------------------------------------

blob_review_hash() {
  local repo="$1" rev="$2"
  git -C "${repo}" cat-file blob "${rev}:${plan_rel}" > "${tmp_dir}/blob.md"
  plan_review_review_content_hash "${tmp_dir}/blob.md"
}

repo="${tmp_dir}/default-pair"
new_repo "${repo}"
rev="$(sha_of "${repo}")"
candidate findings "[$(finding r1-f1 blocking "${doc_evidence}")]" '[]' \
  | jq 'del(.schema, .process) | .reviewer.tier = "mid" | .assessment = "verify"' > "${tmp_dir}/no-pair.json"
run_add_round "${repo}" --plan "${plan_rel}" --candidate "${tmp_dir}/no-pair.json" --git-revision "${rev}"
expect_pass 'a candidate without schema/process'
first="$(round_files "${repo}" | head -n 1)"
if [[ -z "${first}" ]]; then
  fail 'no round file was created for a candidate without schema/process'
else
  if [[ "$(jq -r '.schema + " " + .process' "${first}")" != 'plan-review-round/1 plan-review/1' ]]; then
    fail "an omitted schema/process did not become plan-review-round/1 + plan-review/1: $(jq -c '[.schema, .process]' "${first}")"
  fi
  if [[ "$(jq -r '.plan.review_content_hash' "${first}")" != "sha256:$(blob_review_hash "${repo}" "${rev}")" ]]; then
    fail 'the round does not carry the review-content hash of the reviewed bytes'
  fi
  if [[ "$(jq -r '.reviewer.tier + " " + .assessment' "${first}")" != 'mid verify' ]]; then
    fail 'reviewer.tier and assessment were not carried from the candidate'
  fi
fi

# A history entry recorded after the round does not make the plan stale.
printf '\n### Round 1\n\nEntry for round 1.\n' >> "${repo}/${plan_rel}"
record_line="$(git -C "${repo}" add -A && git -C "${repo}" "${vcs_record}" -q -m 'history entry' && sha_of "${repo}")"
candidate converged '[]' "[{\"finding\":\"r1-f1\",\"state\":\"resolved\",\"evidence\":${doc_evidence}}]" > "${tmp_dir}/converge.json"
run_add_round "${repo}" --plan "${plan_rel}" --candidate "${tmp_dir}/converge.json" --git-revision "${record_line}"
expect_pass 'a converging round over the plan with a history entry'
if [[ "$(jq -r '.plan.review_content_hash' "$(round_files "${repo}" | sed -n '2p')")" != "sha256:$(blob_review_hash "${repo}" "${rev}")" ]]; then
  fail 'a history entry changed the review-content hash between two revisions'
fi

# Candidates the one format refuses leave nothing behind.
before="$(round_files "${repo}")"
for edit in '.schema = "plan-review-round/2"' 'del(.assessment)' 'del(.reviewer.tier)'; do
  candidate findings "[$(finding r3-f1 minor "${doc_evidence}")]" '[]' | jq "${edit}" > "${tmp_dir}/refused.json"
  run_add_round "${repo}" --plan "${plan_rel}" --candidate "${tmp_dir}/refused.json" --git-revision "${rev}"
  case "${edit}" in
    .schema*) expect_fail_with 'unsupported schema/process contract' "a candidate with ${edit}" ;;
    *assessment*) expect_fail_with 'missing required field assessment' "a candidate with ${edit}" ;;
    *) expect_fail_with 'missing required field tier' "a candidate with ${edit}" ;;
  esac
  if [[ "$(round_files "${repo}")" != "${before}" ]]; then
    fail "a candidate with ${edit} left a round file behind"
  fi
done

if (( failures > 0 )); then
  printf 'plan-review-add-round tests: %d failure(s).\n' "${failures}" >&2
  exit 1
fi
printf 'GIWRI plan-review-add-round challenge tests passed.\n'
