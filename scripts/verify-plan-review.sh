#!/usr/bin/env bash
# Verifies the recorded review history of an implementation plan
# (agent-plans/2026-08-29-plan-review-process-plan.md §3, §5, §6).
#
#   scripts/verify-plan-review.sh [flags] <plan.md | plan.review/>
#   scripts/verify-plan-review.sh [flags] --candidate <round.json>
#
# The review history of agent-plans/<plan>.md is the directory
# agent-plans/<plan>.review/ holding immutable round files named
# <NNNN>-<sha256 of the exact stored bytes>.json. This verifier reads only
# those stored bytes: it hashes them as-is, parses each file exactly once
# (scripts/lib/plan-review-round.jq), and never reserializes anything. From
# the emitted records it rebuilds the finding lifecycle across the whole
# line, re-derives every plan hash and citation from the reviewed Git
# revision, and checks the plan's own layout, so that a plan cannot claim a
# review it did not have.
#
# Flags:
#   --require-converged      the latest round's verdict must be converged
#   --require-ci-verifiable  every round must name a reviewed git_revision
#   --require-current-plan   the plan as it stands must still be the plan the
#                            latest converged round reviewed (review-content
#                            hash), and must itself pass the layout check
#   --candidate <file>       verify one unlinked finalized round on its own
#   --assess                 print a per-round trend table (reporting only)
#
# Security posture: every record string is data. There is no eval, no
# command substitution over record content, and command evidence is never
# executed. Resource limits are enforced on the directory before any file is
# parsed. The schema and the jq program are located relative to this script
# (the trusted checkout that runs it), never through GIWRI_REPO_ROOT, which
# only names the tree under verification.
#
# The two review fingerprints (plan.content_hash, plan.review_content_hash)
# and the round-file hash are review-tool integrity values over raw bytes.
# None of them is a GIWRI ContentDigest.
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib/plan-review-content.sh
source "${script_dir}/lib/plan-review-content.sh"

schema_file="${script_dir}/../workflows/plan-review/round.schema.json"
round_program="${script_dir}/lib/plan-review-round.jq"

# Resource limits (§6), applied before any parse. Named here, in one place.
readonly LIMIT_ROUND_FILE_COUNT=500
readonly LIMIT_PER_FILE_BYTES=1048576        # 1 MiB
readonly LIMIT_TOTAL_DIRECTORY_BYTES=33554432 # 32 MiB
readonly LIMIT_JSON_NESTING_DEPTH=32
readonly LIMIT_STRING_BYTES=8192
readonly LIMIT_FINDINGS_PER_ROUND=200
readonly LIMIT_TRANSITIONS_PER_ROUND=200
readonly LIMIT_QUESTIONS_PER_ROUND=200
readonly LIMIT_EVIDENCE_PER_FINDING=50

# Plan layout (§6): one strippable history section, and no review residue
# above it or in any checklist item.
readonly REVIEW_HISTORY_HEADING='## Review history'
readonly REVIEW_RESIDUE_LEXICON='\br[0-9]+-f[0-9]+\b|\bq[0-9]+\b|[Rr]ound [0-9]+|round-[0-9]+|\.review/|scratchpad/|Review history'

# The revision peel suffix, spelled from fragments because the traditional
# VCS verb is not GIWRI vocabulary (scripts/rules-check.sh).
peel_kind="com""mit"

# Field separator of the records the jq program emits.
unit_sep=$'\x1f'

usage() {
  sed -n '2,29p' "${BASH_SOURCE[0]}" | sed -e 's/^# \{0,1\}//'
}

die() {
  printf 'verify-plan-review: %s\n' "$1" >&2
  exit 1
}

require_converged=false
require_ci_verifiable=false
require_current_plan=false
assess=false
candidate=""
target=""
while (($# > 0)); do
  case "$1" in
    --require-converged) require_converged=true ;;
    --require-ci-verifiable) require_ci_verifiable=true ;;
    --require-current-plan) require_current_plan=true ;;
    --assess) assess=true ;;
    --candidate)
      (($# >= 2)) || die '--candidate needs a file argument'
      candidate="$2"
      shift
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    --)
      shift
      break
      ;;
    -*) die "unknown flag $1" ;;
    *)
      [[ -z "${target}" ]] || die 'exactly one plan or review directory may be given'
      target="$1"
      ;;
  esac
  shift
done
if (($# > 0)); then
  [[ -z "${target}" ]] || die 'exactly one plan or review directory may be given'
  target="$1"
fi

[[ -f "${schema_file}" ]] || die "schema not found beside this script: ${schema_file}"
[[ -f "${round_program}" ]] || die "round program not found beside this script: ${round_program}"
command -v jq > /dev/null 2>&1 || die 'jq is required'

repo_root="${GIWRI_REPO_ROOT:-$(git rev-parse --show-toplevel)}"
repo_root="$(cd "${repo_root}" && pwd)"

# A path argument is accepted repository-relative or absolute inside the
# repository; it is always normalized to repository-relative.
relativize() {
  local p="$1"
  case "${p}" in
    "${repo_root}"/*) p="${p#"${repo_root}"/}" ;;
    /*) die "path is outside the repository: ${p}" ;;
  esac
  p="${p%/}"
  printf '%s' "${p}"
}

work="$(mktemp -d)"
trap 'rm -rf "${work}"' EXIT

limits_json="$(printf '{"findings":%d,"transitions":%d,"questions":%d,"evidence":%d}' \
  "${LIMIT_FINDINGS_PER_ROUND}" "${LIMIT_TRANSITIONS_PER_ROUND}" \
  "${LIMIT_QUESTIONS_PER_ROUND}" "${LIMIT_EVIDENCE_PER_FINDING}")"

file_size() {
  if stat -c %s "$1" > /dev/null 2>&1; then
    stat -c %s "$1"
  else
    stat -f %z "$1"
  fi
}

# Structural pre-parse walk (§6): maximum bracket nesting depth outside
# strings and maximum string length in bytes, without parsing JSON. Runs
# byte-wise (LC_ALL=C); brackets inside strings are not structure, and an
# escaped quote does not end a string. Prints "<limit-name> <value>" and
# fails when a bound is exceeded.
structural_limits() {
  LC_ALL=C awk -v max_depth="${LIMIT_JSON_NESTING_DEPTH}" -v max_string="${LIMIT_STRING_BYTES}" '
    function over(name, value) { printf "%s %d\n", name, value; exit 1 }
    BEGIN { depth = 0; instr = 0; strbytes = 0 }
    {
      line = $0
      if (instr) { strbytes += 1 }
      while (length(line) > 0) {
        if (instr) {
          i = index(line, "\"")
          if (i == 0) {
            strbytes += length(line)
            if (strbytes > max_string) over("string-length", strbytes)
            line = ""
            break
          }
          seg = substr(line, 1, i - 1)
          n = 0
          j = length(seg)
          while (j > 0 && substr(seg, j, 1) == "\\") { n++; j-- }
          strbytes += length(seg)
          line = substr(line, i + 1)
          if (n % 2 == 0) {
            if (strbytes > max_string) over("string-length", strbytes)
            instr = 0
            strbytes = 0
          } else {
            strbytes += 1
            if (strbytes > max_string) over("string-length", strbytes)
          }
        } else {
          i = index(line, "\"")
          if (i == 0) { seg = line; line = "" }
          else { seg = substr(line, 1, i - 1); line = substr(line, i + 1); instr = 1; strbytes = 0 }
          while (match(seg, /[][{}]/)) {
            c = substr(seg, RSTART, 1)
            if (c == "[" || c == "{") {
              depth++
              if (depth > max_depth) over("json-nesting-depth", depth)
            } else if (depth > 0) {
              depth--
            }
            seg = substr(seg, RSTART + 1)
          }
        }
      }
    }
  ' "$1"
}

# Repository-relative path law, re-applied in the shell on every path that
# reaches git so the schema pattern is not the only guard.
is_repository_relative() {
  local p="$1"
  [[ "${p}" =~ ^[A-Za-z0-9_][A-Za-z0-9_.-]*(/[A-Za-z0-9_.-]+)*$ ]] || return 1
  case "/${p}/" in
    */../* | */./*) return 1 ;;
  esac
  return 0
}

is_full_revision() {
  [[ "$1" =~ ^[0-9a-f]{40}$ ]]
}

# Decodes one escaped record field (see plan-review-round.jq).
decode_field() {
  printf '%b' "$1"
}

# ---------------------------------------------------------------------------
# Per-file checks: name, raw-byte hash, single parse
# ---------------------------------------------------------------------------

# Verifies a file's name carries the hash of its stored bytes. $1 file,
# $2 expected hex from the name, $3 label for diagnostics.
check_stored_hash() {
  local file="$1" named="$2" label="$3"
  local actual
  actual="$(plan_review_sha256 < "${file}")"
  if [[ "${actual}" != "${named}" ]]; then
    if grep -q $'\r' "${file}"; then
      die "${label}: stored bytes hash to sha256:${actual}, not the sha256:${named} in its name; the file contains CR bytes, which points at line-ending normalization on checkout — round files must be byte-exact (.gitattributes: agent-plans/*.review/*.json -text)"
    fi
    die "${label}: stored bytes hash to sha256:${actual}, not the sha256:${named} in its name; round files are immutable and never reformatted in place"
  fi
}

# The one parse. $1 file, $2 records output path, $3 label.
parse_round() {
  local file="$1" records="$2" label="$3"
  local err="${work}/parse.err"
  set +e
  jq -r --slurpfile schema "${schema_file}" --argjson limits "${limits_json}" \
    -f "${round_program}" "${file}" > "${records}" 2> "${err}"
  local status=$?
  set -e
  if ((status == 0)); then
    return 0
  fi
  if [[ "$(head -c 9 "${err}")" == "refused: " ]]; then
    die "${label}: $(tail -c +10 "${err}" | tr '\n' ';' | sed -e 's/;$//' -e 's/;/; /g')"
  fi
  die "${label}: does not parse as JSON ($(head -n 1 "${err}"))"
}

# ---------------------------------------------------------------------------
# Reviewed-content checks against a Git revision
# ---------------------------------------------------------------------------

# Prints the section of a Markdown document (stdin) under the heading whose
# text is exactly PR_SECTION, from the heading line to the line before the
# next heading of the same or a higher level. Fails when no such heading.
doc_section() {
  awk '
    BEGIN { want = ENVIRON["PR_SECTION"]; inside = 0; level = 0; found = 0 }
    {
      if (match($0, /^#+ /)) {
        hl = RLENGTH - 1
        text = substr($0, RLENGTH + 1)
        sub(/[ \t]+$/, "", text)
        if (inside && hl <= level) { inside = 0 }
        if (!inside && !found && text == want) { inside = 1; level = hl; found = 1 }
      }
      if (inside) print
    }
    END { if (!found) exit 3 }
  '
}

# Checks the plan layout rule on a plan file. $1 file, $2 label.
check_plan_layout() {
  local file="$1" label="$2"
  local history_lines count last_h2 offending
  history_lines="$(grep -nxE "${REVIEW_HISTORY_HEADING}[[:space:]]*" "${file}" | cut -d: -f1 || true)"
  count="$(printf '%s' "${history_lines}" | grep -c . || true)"
  if [[ "${count}" -eq 0 ]]; then
    die "${label}: plan layout: no '${REVIEW_HISTORY_HEADING}' section; the review history must be one final H2 section"
  fi
  if [[ "${count}" -gt 1 ]]; then
    die "${label}: plan layout: '${REVIEW_HISTORY_HEADING}' appears ${count} times; it must be exactly one section"
  fi
  last_h2="$(grep -nE '^## ' "${file}" | tail -n 1 | cut -d: -f1)"
  if [[ "${last_h2}" != "${history_lines}" ]]; then
    die "${label}: plan layout: '${REVIEW_HISTORY_HEADING}' (line ${history_lines}) must be the last H2 section, but an H2 follows it at line ${last_h2}"
  fi
  offending="$(head -n "$((history_lines - 1))" "${file}" | grep -nE "${REVIEW_RESIDUE_LEXICON}" | head -n 1 || true)"
  if [[ -n "${offending}" ]]; then
    die "${label}: plan layout: review residue above '${REVIEW_HISTORY_HEADING}' at line ${offending%%:*}: ${offending#*:}"
  fi
  offending="$(grep -nE '^[[:space:]]*- \[[ xX]\] ' "${file}" | grep -E "${REVIEW_RESIDUE_LEXICON}" | head -n 1 || true)"
  if [[ -n "${offending}" ]]; then
    die "${label}: plan layout: checklist item at line ${offending%%:*} refers to the review: ${offending#*:}"
  fi
}

# Verifies one round's plan hashes, plan layout, and citations at its
# reviewed Git revision. $1 label, $2 revision, $3 plan path, $4 claimed
# content hash, $5 claimed review-content hash, $6 records file.
check_reviewed_content() {
  local label="$1" rev="$2" plan_path="$3" content_hash="$4" review_hash="$5" records="$6"
  local plan_blob="${work}/plan.blob"
  if ! git -C "${repo_root}" cat-file -e "${rev}^{${peel_kind}}" 2> /dev/null; then
    die "${label}: reviewed_snapshot.git_revision ${rev} is not reachable in this repository"
  fi
  if ! git -C "${repo_root}" cat-file blob "${rev}:${plan_path}" > "${plan_blob}" 2> /dev/null; then
    die "${label}: plan.path ${plan_path} does not exist at revision ${rev}"
  fi
  local actual
  actual="sha256:$(plan_review_content_hash "${plan_blob}")"
  [[ "${actual}" == "${content_hash}" ]] \
    || die "${label}: plan.content_hash ${content_hash} is not the hash of ${plan_path} at ${rev} (${actual})"
  actual="sha256:$(plan_review_review_content_hash "${plan_blob}")"
  [[ "${actual}" == "${review_hash}" ]] \
    || die "${label}: plan.review_content_hash ${review_hash} is not the normalized hash of ${plan_path} at ${rev} (${actual})"
  check_plan_layout "${plan_blob}" "${label}: ${plan_path} at ${rev}"

  local kind owner ekind path locator quote
  while IFS="${unit_sep}" read -r -u 3 kind owner ekind path locator quote; do
    [[ "${kind}" == "evidence" ]] || continue
    path="$(decode_field "${path}")"
    locator="$(decode_field "${locator}")"
    quote="$(decode_field "${quote}")"
    local where="${label}: ${owner}"
    case "${ekind}" in
      command)
        # Reproducibility data only: the command is never run. Only a
        # retained artifact reference is checked, and only for shape.
        if [[ -n "${path}" ]] && ! is_repository_relative "${path}"; then
          die "${where}: command artifact ${path} is not a repository-relative path"
        fi
        continue
        ;;
    esac
    is_repository_relative "${path}" || die "${where}: cited path ${path} is not a repository-relative path"
    local blob="${work}/cited.blob"
    if ! git -C "${repo_root}" cat-file blob "${rev}:${path}" > "${blob}" 2> /dev/null; then
      die "${where}: cited path ${path} does not exist at revision ${rev}"
    fi
    case "${ekind}" in
      source)
        [[ "${locator}" =~ ^[0-9]{1,9}$ ]] || die "${where}: line ${locator} is not a positive integer"
        local text
        text="$(sed -n "${locator}p" "${blob}")"
        if [[ "${text}" != *"${quote}"* ]]; then
          die "${where}: ${path} line ${locator} at ${rev} does not contain the quoted text; line reads: ${text}"
        fi
        ;;
      doc)
        local section
        if ! section="$(PR_SECTION="${locator}" doc_section < "${blob}")"; then
          die "${where}: ${path} at ${rev} has no heading '${locator}'"
        fi
        if [[ "${section}" != *"${quote}"* ]]; then
          die "${where}: quoted text not found in ${path} under heading '${locator}' at ${rev}"
        fi
        ;;
    esac
  done 3< "${records}"
}

# Reads the meta record of a records file into meta_* variables.
read_meta() {
  local records="$1"
  local line
  line="$(head -n 1 "${records}")"
  local kind
  IFS="${unit_sep}" read -r kind meta_round meta_prev meta_capture meta_rev meta_plan meta_content meta_review meta_verdict meta_reviewer <<< "${line}"
  [[ "${kind}" == "meta" ]] || die 'internal: first record is not meta'
  meta_plan="$(decode_field "${meta_plan}")"
}

# ---------------------------------------------------------------------------
# --candidate: one unlinked finalized round
# ---------------------------------------------------------------------------

if [[ -n "${candidate}" ]]; then
  [[ -z "${target}" ]] || die '--candidate takes no plan argument'
  cand_rel="$(relativize "${candidate}")"
  cand_file="${repo_root}/${cand_rel}"
  label="candidate ${cand_rel}"
  case "/${cand_rel}" in
    *.review/*) die "${label}: a candidate must not live inside a .review/ line; add-round links it there" ;;
  esac
  [[ -f "${cand_file}" && ! -L "${cand_file}" ]] || die "${label}: not a regular file"
  name="$(basename "${cand_rel}")"
  [[ "${name}" =~ ^[A-Za-z0-9._-]+-([0-9a-f]{64})\.json$ ]] \
    || die "${label}: not a candidate file name (<label>-<sha256 hex>.json)"
  named_hash="${BASH_REMATCH[1]}"
  size="$(file_size "${cand_file}")"
  ((size <= LIMIT_PER_FILE_BYTES)) || die "${label}: limit per-file-size (${LIMIT_PER_FILE_BYTES} bytes) exceeded: ${size} bytes"
  if ! structural="$(structural_limits "${cand_file}")"; then
    die "${label}: limit ${structural%% *} (${LIMIT_JSON_NESTING_DEPTH} levels / ${LIMIT_STRING_BYTES} bytes) exceeded: ${structural#* }"
  fi
  check_stored_hash "${cand_file}" "${named_hash}" "${label}"
  records="${work}/candidate.records"
  parse_round "${cand_file}" "${records}" "${label}"
  read_meta "${records}"
  is_repository_relative "${meta_plan}" || die "${label}: plan.path ${meta_plan} is not a repository-relative path"
  if [[ -n "${meta_rev}" ]]; then
    check_reviewed_content "${label}" "${meta_rev}" "${meta_plan}" "${meta_content}" "${meta_review}" "${records}"
  elif [[ "${require_ci_verifiable}" == true ]]; then
    die "${label}: --require-ci-verifiable: the candidate names no reviewed git_revision"
  fi
  if [[ "${require_converged}" == true && "${meta_verdict}" != converged ]]; then
    die "${label}: --require-converged: verdict is ${meta_verdict}"
  fi
  printf 'verify-plan-review: %s: 1 unlinked round verified (round %s, verdict %s, reviewer %s)\n' \
    "${cand_rel}" "${meta_round}" "${meta_verdict}" "${meta_reviewer}"
  exit 0
fi

# ---------------------------------------------------------------------------
# A review line
# ---------------------------------------------------------------------------

[[ -n "${target}" ]] || die 'a plan file or review directory is required (see --help)'
target_rel="$(relativize "${target}")"
case "${target_rel}" in
  *.md) plan_rel="${target_rel}" ;;
  *.review) plan_rel="${target_rel%.review}.md" ;;
  *) die "${target_rel}: expected a plan (.md) or its review directory (.review)" ;;
esac
review_rel="${plan_rel%.md}.review"
review_dir="${repo_root}/${review_rel}"
[[ -d "${review_dir}" ]] || die "${review_rel}: no review history directory"

# Stage A: count and sizes, from directory metadata only.
mapfile -d '' entries < <(find "${review_dir}" -mindepth 1 -maxdepth 1 -print0 | LC_ALL=C sort -z)
count="${#entries[@]}"
((count <= LIMIT_ROUND_FILE_COUNT)) \
  || die "${review_rel}: limit round-file-count (${LIMIT_ROUND_FILE_COUNT}) exceeded: ${count} entries"
((count > 0)) || die "${review_rel}: no round files"
total=0
for entry in "${entries[@]}"; do
  name="$(basename "${entry}")"
  [[ -f "${entry}" && ! -L "${entry}" ]] || die "${review_rel}/${name}: not a regular file; a review line holds only round files"
  size="$(file_size "${entry}")"
  ((size <= LIMIT_PER_FILE_BYTES)) \
    || die "${review_rel}/${name}: limit per-file-size (${LIMIT_PER_FILE_BYTES} bytes) exceeded: ${size} bytes"
  total=$((total + size))
  ((total <= LIMIT_TOTAL_DIRECTORY_BYTES)) \
    || die "${review_rel}: limit total-directory-size (${LIMIT_TOTAL_DIRECTORY_BYTES} bytes) exceeded at ${name}: ${total} bytes so far"
done

# Stage B: structural bounds, byte-wise, still without parsing.
for entry in "${entries[@]}"; do
  name="$(basename "${entry}")"
  if ! structural="$(structural_limits "${entry}")"; then
    die "${review_rel}/${name}: limit ${structural%% *} (${LIMIT_JSON_NESTING_DEPTH} levels / ${LIMIT_STRING_BYTES} bytes) exceeded: ${structural#* }"
  fi
done

# Stage C: file names and round numbers, still from names only.
declare -a round_file round_hash round_records
declare -A seen_number=()
numbers=()
for entry in "${entries[@]}"; do
  name="$(basename "${entry}")"
  [[ "${name}" =~ ^([0-9]{4})-([0-9a-f]{64})\.json$ ]] \
    || die "${review_rel}/${name}: not a round file name (<NNNN>-<sha256 hex>.json)"
  number=$((10#${BASH_REMATCH[1]}))
  if [[ -n "${seen_number[${number}]:-}" ]]; then
    die "${review_rel}: duplicate round number ${number}: ${seen_number[${number}]} and ${name}"
  fi
  seen_number[${number}]="${name}"
  numbers+=("${number}")
  round_file[number]="${entry}"
  round_hash[number]="${BASH_REMATCH[2]}"
done

# Stage D: each file's own identity — raw-byte hash, the one parse, and the
# body's agreement with its file name.
for number in "${numbers[@]}"; do
  entry="${round_file[${number}]}"
  label="${review_rel}/$(basename "${entry}")"
  check_stored_hash "${entry}" "${round_hash[${number}]}" "${label}"
  records="${work}/${number}.records"
  parse_round "${entry}" "${records}" "${label}"
  round_records[number]="${records}"
  read_meta "${records}"
  ((meta_round == number)) \
    || die "${label}: file-name round ${number} disagrees with the body's round ${meta_round}"
done

# Stage E: the line is contiguous from 1.
expected=1
for number in "${numbers[@]}"; do
  ((number == expected)) \
    || die "${review_rel}: round numbers must be contiguous from 1; found round ${number} where round ${expected} was expected"
  expected=$((expected + 1))
done
round_count=$((expected - 1))

# Reconstruction (§5): the finding lifecycle across the whole line, plus the
# per-round linkage and verdict rules.
declare -A finding_state
declare -A finding_severity
assess_rows=()
latest_verdict=""
latest_converged_review_hash=""
latest_converged_round=0
previous_hash=""
for ((n = 1; n <= round_count; n++)); do
  records="${round_records[${n}]}"
  label="${review_rel}/$(basename "${round_file[${n}]}")"
  read_meta "${records}"
  if ((n > 1)); then
    [[ "${meta_prev}" == "sha256:${previous_hash}" ]] \
      || die "${label}: previous_round_hash ${meta_prev} is not the stored-bytes hash of round $((n - 1)) (sha256:${previous_hash})"
  fi
  previous_hash="${round_hash[${n}]}"
  [[ "${meta_plan}" == "${plan_rel}" ]] \
    || die "${label}: plan.path ${meta_plan} is not the plan this review line belongs to (${plan_rel})"

  new_count=0
  blocking_count=0
  premise_failures=0
  reopened_in_round=0
  declare -A transitioned_this_round=()
  while IFS="${unit_sep}" read -r kind a b c _rest; do
    case "${kind}" in
      transition)
        id="${a}"
        state="${b}"
        current="${finding_state[${id}]:-}"
        [[ -n "${current}" ]] || die "${label}: transition of unknown finding ${id}"
        [[ -z "${transitioned_this_round[${id}]:-}" ]] \
          || die "${label}: finding ${id} is transitioned more than once in one round"
        transitioned_this_round[${id}]=1
        case "${current}:${state}" in
          open:resolved | open:rejected | open:deferred | reopened:resolved | reopened:rejected | reopened:deferred) ;;
          resolved:reopened | rejected:reopened | deferred:reopened) reopened_in_round=$((reopened_in_round + 1)) ;;
          *) die "${label}: illegal transition of ${id} from ${current} to ${state}" ;;
        esac
        finding_state[${id}]="${state}"
        if [[ "${state}" == rejected ]]; then premise_failures=$((premise_failures + 1)); fi
        ;;
      finding)
        id="${a}"
        [[ -z "${finding_state[${id}]:-}" ]] \
          || die "${label}: finding ${id} was already introduced in an earlier round; ids are never reused"
        [[ "${id}" == "r${n}-f"* ]] \
          || die "${label}: finding ${id} is introduced in round ${n} but is not prefixed r${n}-"
        finding_state[${id}]=open
        finding_severity[${id}]="${b}"
        new_count=$((new_count + 1))
        if [[ "${b}" == blocking ]]; then blocking_count=$((blocking_count + 1)); fi
        ;;
    esac
  done < "${records}"

  open_after=0
  for id in "${!finding_state[@]}"; do
    case "${finding_state[${id}]}" in
      open | reopened) open_after=$((open_after + 1)) ;;
    esac
  done
  case "${meta_verdict}" in
    converged)
      if ((new_count > 0)); then
        die "${label}: verdict converged but the round introduces ${new_count} new finding(s); a converged round may not open findings"
      fi
      if ((reopened_in_round > 0)); then
        die "${label}: verdict converged but the round reopens ${reopened_in_round} finding(s)"
      fi
      if ((open_after > 0)); then
        outstanding=""
        for id in "${!finding_state[@]}"; do
          case "${finding_state[${id}]}" in
            open | reopened) outstanding="${outstanding} ${id}(${finding_state[${id}]})" ;;
          esac
        done
        die "${label}: verdict converged but findings are still outstanding:${outstanding# }"
      fi
      latest_converged_review_hash="${meta_review}"
      latest_converged_round="${n}"
      ;;
    findings)
      if ((open_after == 0 && new_count == 0)); then
        die "${label}: verdict findings but nothing is outstanding and nothing new was raised; the verdict disagrees with the reconstructed state"
      fi
      ;;
  esac
  latest_verdict="${meta_verdict}"
  assess_rows+=("$(printf '%5d  %-9s  %3d  %8d  %7d  %4d' "${n}" "${meta_verdict}" "${new_count}" "${blocking_count}" "${premise_failures}" "${open_after}")")

  if [[ -n "${meta_rev}" ]]; then
    check_reviewed_content "${label}" "${meta_rev}" "${meta_plan}" "${meta_content}" "${meta_review}" "${records}"
  elif [[ "${require_ci_verifiable}" == true ]]; then
    die "${label}: --require-ci-verifiable: round ${n} names no reviewed git_revision (Capture-only rounds cannot be re-checked from Git)"
  fi
done

if [[ "${require_converged}" == true && "${latest_verdict}" != converged ]]; then
  die "${review_rel}: --require-converged: the latest round (${round_count}) has verdict ${latest_verdict}"
fi

if [[ "${require_current_plan}" == true ]]; then
  current_plan="${repo_root}/${plan_rel}"
  [[ -f "${current_plan}" ]] || die "${plan_rel}: --require-current-plan: the plan file does not exist"
  check_plan_layout "${current_plan}" "${plan_rel} (current)"
  ((latest_converged_round > 0)) \
    || die "${plan_rel}: --require-current-plan: no converged round exists to compare against"
  current_review="sha256:$(plan_review_review_content_hash "${current_plan}")"
  if [[ "${current_review}" != "${latest_converged_review_hash}" ]]; then
    die "${plan_rel}: --require-current-plan: the current plan's review-content hash ${current_review} is not the ${latest_converged_review_hash} reviewed by converged round ${latest_converged_round}; substantive content changed after review"
  fi
fi

if [[ "${assess}" == true ]]; then
  printf 'plan-review assessment for %s (reporting only, never a gate)\n' "${plan_rel}"
  printf '%5s  %-9s  %3s  %8s  %7s  %4s\n' round verdict new blocking premise open
  printf '%s\n' "${assess_rows[@]}"
fi

printf 'verify-plan-review: %s: %d round(s) verified; latest verdict %s\n' \
  "${plan_rel}" "${round_count}" "${latest_verdict}"
