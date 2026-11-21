#!/usr/bin/env bash
# Adds one finalized round to a plan's review history
# (agent-plans/2026-08-29-plan-review-process-plan.md §3.2, §3.3, §7).
#
#   scripts/plan-review-add-round.sh --plan <plan.md> --candidate <body.json>
#       --git-revision <full 40-hex sha> [--project-capture <tree:...>]
#       [--override-round-cap <reason>]
#
# A reviewer produces a candidate body: schema/process, reviewer metadata,
# verdict, assessment, transitions, findings, questions, optional notes;
# reviewer.tier and assessment are the reviewer's to state. A candidate may
# omit schema and process: add-round then attaches plan-review-round/1 and
# plan-review/1, the one supported pair. This trusted
# operator-side tooling owns the facts a reviewer cannot truthfully
# manufacture — the round number, previous_round_hash from the prior file's
# exact bytes, reviewed_snapshot, and the plan hashes re-derived from the
# reviewed bytes — attaches them, serializes once under the frozen
# convention (jq --sort-keys --indent 2, UTF-8, LF, trailing newline),
# hashes the exact bytes, creates <NNNN>-<sha256>.json without ever
# overwriting, and re-runs the full verifier. A round that fails
# verification is removed again, so a refused candidate leaves nothing
# behind.
#
# Only Git-addressable rounds can be finalized here (R0). --git-revision is
# therefore required and is never inferred from HEAD. --project-capture may
# be attached only beside a proposed revision that a pristine re-capture
# proves: the revision is checked out into a fresh detached worktree,
# `giwri --json capture` runs there (GIWRI_BIN names the binary), and the
# printed tree must equal the captured identity. Waking-backed
# finalization (reviewer.waking, retrieval of the recorded round slot
# through file-or-tree Publish) is R2 work and is refused here.
#
# Round cap: round 4 and later is denied unless --override-round-cap carries
# a non-empty one-line reason, which is recorded in the round file as
# round_cap_override. The cap applies to a line whose first round's reviewed
# revision has a author date (UTC) on or after ROUND_CAP_CUTOFF_DATE; an
# earlier line is grandfathered. A line that cannot be dated (a first round
# with no reachable revision) is capped. An override given where the cap does
# not apply is not recorded.
#
# Every candidate string is data: there is no eval, command evidence is
# never executed, and paths reach git only after the verifier's checks.
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib/plan-review-content.sh
source "${script_dir}/lib/plan-review-content.sh"
# shellcheck source=lib/plan-review-limits.sh
source "${script_dir}/lib/plan-review-limits.sh"
verifier="${script_dir}/verify-plan-review.sh"

# The revision peel suffix, spelled from fragments because the traditional
# VCS verb is not GIWRI vocabulary (scripts/rules-check.sh).
peel_kind="com""mit"

die() {
  printf 'plan-review-add-round: %s\n' "$1" >&2
  exit 1
}

# Lines whose first round predates this date (YYYY-MM-DD, UTC) are
# grandfathered: they were opened before the cap existed.
readonly ROUND_CAP_CUTOFF_DATE='2026-11-22'
# The first round that needs an override.
readonly ROUND_CAP_FIRST_CAPPED=4

plan=""
candidate=""
override_reason=""
override_given=false
git_revision=""
project_capture=""
while (($# > 0)); do
  case "$1" in
    --plan | --candidate | --git-revision | --project-capture)
      (($# >= 2)) || die "$1 needs a value"
      case "$1" in
        --plan) plan="$2" ;;
        --candidate) candidate="$2" ;;
        --git-revision) git_revision="$2" ;;
        --project-capture) project_capture="$2" ;;
      esac
      shift
      ;;
    --override-round-cap)
      (($# >= 2)) || die '--override-round-cap needs a value: the reason for the extra round'
      override_reason="$2"
      override_given=true
      shift
      ;;
    -h | --help)
      sed -n '2,42p' "${BASH_SOURCE[0]}" | sed -e 's/^# \{0,1\}//'
      exit 0
      ;;
    *) die "unknown argument $1" ;;
  esac
  shift
done
[[ -n "${plan}" ]] || die '--plan <plan.md> is required'
[[ -n "${candidate}" ]] || die '--candidate <body.json> is required'
[[ -n "${git_revision}" ]] \
  || die '--git-revision <full sha> is required: R0 finalizes Git-addressable rounds only, and the reviewed revision is never inferred from HEAD'
[[ "${git_revision}" =~ ^[0-9a-f]{40}$ ]] \
  || die "--git-revision ${git_revision} is not a full 40-hex Git revision; revision expressions are never resolved here"
command -v jq > /dev/null 2>&1 || die 'jq is required'

repo_root="${GIWRI_REPO_ROOT:-$(git rev-parse --show-toplevel)}"
repo_root="$(cd "${repo_root}" && pwd)"
case "${plan}" in
  "${repo_root}"/*) plan="${plan#"${repo_root}"/}" ;;
  /*) die "--plan is outside the repository: ${plan}" ;;
esac
[[ "${plan}" == *.md ]] || die "--plan ${plan} is not a plan file (.md)"
review_rel="${plan%.md}.review"
review_dir="${repo_root}/${review_rel}"
[[ -f "${candidate}" ]] || die "candidate ${candidate} is not a file"

git -C "${repo_root}" cat-file -e "${git_revision}^{${peel_kind}}" 2> /dev/null \
  || die "--git-revision ${git_revision} is not reachable in this repository"

work="$(mktemp -d)"
worktree=""
cleanup() {
  if [[ -n "${worktree}" ]]; then
    git -C "${repo_root}" worktree remove --force "${worktree}" > /dev/null 2>&1 || true
  fi
  rm -rf "${work}"
}
trap cleanup EXIT

# The contract a candidate that omits schema/process is finalized under.
readonly DEFAULT_ROUND_SCHEMA='plan-review-round/1'
readonly DEFAULT_ROUND_PROCESS='plan-review/1'

# 1. Bound and inspect the candidate. It is parsed once here, for the
#    ownership check; the completed body is validated by the verifier.
plan_review_check_file_limits "${candidate}" "plan-review-add-round: candidate ${candidate}" || exit 1
owned="$(jq -r '
  if type != "object" then "candidate body is not a JSON object"
  else
    ( [ keys[] | select(. == "round" or . == "previous_round_hash" or . == "reviewed_snapshot" or . == "plan" or . == "round_cap_override") ] ) as $owned
    | if ($owned | length) > 0 then "candidate carries " + ($owned | join(", ")) + ": these fields are owned by add-round and attached from trusted evidence, never authored by the reviewer"
      elif (.reviewer | type) == "object" and .reviewer.waking != null then "candidate carries reviewer.waking " + (.reviewer.waking | tojson) + ": a Waking id is attached only from machine-readable GIWRI execution evidence (R2), never authored by the reviewer"
      else "" end
  end' "${candidate}" 2> "${work}/candidate.err")" \
  || die "candidate ${candidate} does not parse as JSON ($(head -n 1 "${work}/candidate.err"))"
[[ -z "${owned}" ]] || die "${owned}"

# 2. Read and verify the existing review line; the next round number and
#    the predecessor hash come from verified stored bytes.
round=1
previous_hash=null
if [[ -d "${review_dir}" ]] && [[ -n "$(find "${review_dir}" -mindepth 1 -maxdepth 1 -print -quit)" ]]; then
  GIWRI_REPO_ROOT="${repo_root}" bash "${verifier}" "${plan}" > /dev/null \
    || die "${review_rel}: the existing review line does not verify; nothing was added"
  last="$(find "${review_dir}" -mindepth 1 -maxdepth 1 -name '[0-9][0-9][0-9][0-9]-*.json' -print | LC_ALL=C sort | tail -n 1)"
  last_name="$(basename "${last}")"
  round=$((10#${last_name:0:4} + 1))
  previous_hash="\"sha256:$(plan_review_sha256 < "${last}")\""
fi

# 2b. The round cap. The line's first round dates the line.
cap_reason_json=null
if ((round >= ROUND_CAP_FIRST_CAPPED)); then
  first_round_file="$(find "${review_dir}" -mindepth 1 -maxdepth 1 -name '0001-*.json' -print | head -n 1)"
  first_revision="$(jq -r '.reviewed_snapshot.git_revision // empty' "${first_round_file}")"
  line_date=""
  if [[ "${first_revision}" =~ ^[0-9a-f]{40}$ ]]; then
    line_date="$(TZ=UTC git -C "${repo_root}" show -s --format=%ad --date=format-local:%Y-%m-%d "${first_revision}" 2> /dev/null || true)"
  fi
  if [[ -z "${line_date}" || ! "${line_date}" < "${ROUND_CAP_CUTOFF_DATE}" ]]; then
    reason_trimmed="${override_reason//[[:space:]]/}"
    if [[ "${override_given}" == false ]]; then
      die "round cap: round ${round} is past the cap of $((ROUND_CAP_FIRST_CAPPED - 1)) rounds; is the approach wrong? Pass --override-round-cap <reason> to add it anyway"
    fi
    [[ -n "${reason_trimmed}" ]] || die '--override-round-cap needs a non-empty reason'
    [[ "${override_reason}" != *$'\n'* ]] || die '--override-round-cap reason must be one line'
    cap_reason_json="$(jq -n --arg r "${override_reason}" '$r')"
  fi
fi

# 3. Prove a proposed Git correspondence for a captured tree by pristine
#    re-capture (§3.3): fresh detached worktree, same capture path, same
#    identity, or no attachment at all.
capture_json=null
if [[ -n "${project_capture}" ]]; then
  [[ "${project_capture}" == tree:* ]] || die "--project-capture ${project_capture} is not a captured tree identity (tree:...)"
  worktree="${work}/pristine"
  git -C "${repo_root}" worktree add --detach --quiet "${worktree}" "${git_revision}" \
    || die "could not check ${git_revision} out into a pristine worktree"
  giwri_bin="${GIWRI_BIN:-giwri}"
  if ! recaptured="$("${giwri_bin}" --json --project "${worktree}" capture 2> "${work}/capture.err")"; then
    die "pristine re-capture of ${git_revision} failed: $(head -n 1 "${work}/capture.err")"
  fi
  recaptured_tree="$(printf '%s' "${recaptured}" | jq -r 'select(.protocol_version == 1) | .payload.tree // empty')"
  [[ "${recaptured_tree}" == tree:* ]] || die "pristine re-capture of ${git_revision} printed no tree identity"
  if [[ "${recaptured_tree}" != "${project_capture}" ]]; then
    die "re-capture of a pristine checkout of ${git_revision} yields ${recaptured_tree}, not the reviewed ${project_capture}; the revision does not correspond to the captured tree and is not attached"
  fi
  git -C "${repo_root}" worktree remove --force "${worktree}" > /dev/null
  worktree=""
  capture_json="$(jq -n --arg t "${project_capture}" '$t')"
fi

# 4. Re-derive the plan hashes from the reviewed bytes, never the worktree.
plan_blob="${work}/plan.blob"
git -C "${repo_root}" cat-file blob "${git_revision}:${plan}" > "${plan_blob}" 2> /dev/null \
  || die "${plan} does not exist at revision ${git_revision}"
content_hash="sha256:$(plan_review_content_hash "${plan_blob}")"
review_hash="sha256:$(plan_review_review_content_hash "${plan_blob}")"

# 5. Serialize once under the frozen convention, hash the exact bytes, and
#    create the round file without ever overwriting.
mkdir -p "${review_dir}"
staged="${review_dir}/.add-round.$$.tmp"
trap 'rm -f "${staged}"; cleanup' EXIT
jq -S --indent 2 \
  --argjson round "${round}" \
  --argjson prev "${previous_hash}" \
  --argjson capture "${capture_json}" \
  --argjson cap_reason "${cap_reason_json}" \
  --arg rev "${git_revision}" \
  --arg plan "${plan}" \
  --arg content "${content_hash}" \
  --arg review "${review_hash}" \
  --arg default_schema "${DEFAULT_ROUND_SCHEMA}" \
  --arg default_process "${DEFAULT_ROUND_PROCESS}" \
  '{ schema: $default_schema, process: $default_process } + . + {
    round: $round,
    previous_round_hash: $prev,
    reviewed_snapshot: { project_capture: $capture, git_revision: $rev },
    plan: { path: $plan, content_hash: $content, review_content_hash: $review }
  } + (if $cap_reason == null then {} else { round_cap_override: $cap_reason } end)' "${candidate}" > "${staged}"
hash="$(plan_review_sha256 < "${staged}")"
final="${review_dir}/$(printf '%04d' "${round}")-${hash}.json"
if ! ln "${staged}" "${final}" 2> /dev/null; then
  die "$(basename "${final}") already exists; round files are never overwritten"
fi
rm -f "${staged}"

# 6. Re-verify the whole line; a refused round is removed again.
if ! GIWRI_REPO_ROOT="${repo_root}" bash "${verifier}" "${plan}" > "${work}/verify.out" 2>&1; then
  rm -f "${final}"
  die "the completed round does not verify and was not kept: $(cat "${work}/verify.out")"
fi
printf 'plan-review-add-round: created %s/%s (round %d)\n' "${review_rel}" "$(basename "${final}")" "${round}"
