#!/usr/bin/env bash
# One home for the plan-review pre-parse resource limits
# (agent-plans/2026-08-29-plan-review-process-plan.md §6), shared by
# scripts/verify-plan-review.sh and scripts/plan-review-add-round.sh so a
# candidate body is bounded by exactly the rules a finalized round is.
#
# This file is sourced, not executed. It defines constants and functions
# and does nothing else, so it must not set shell options or read
# arguments: its callers own both.

readonly PLAN_REVIEW_LIMIT_ROUND_FILE_COUNT=500
readonly PLAN_REVIEW_LIMIT_PER_FILE_BYTES=1048576        # 1 MiB
readonly PLAN_REVIEW_LIMIT_TOTAL_DIRECTORY_BYTES=33554432 # 32 MiB
readonly PLAN_REVIEW_LIMIT_JSON_NESTING_DEPTH=32
readonly PLAN_REVIEW_LIMIT_STRING_BYTES=8192
readonly PLAN_REVIEW_LIMIT_FINDINGS_PER_ROUND=200
readonly PLAN_REVIEW_LIMIT_TRANSITIONS_PER_ROUND=200
readonly PLAN_REVIEW_LIMIT_QUESTIONS_PER_ROUND=200
readonly PLAN_REVIEW_LIMIT_EVIDENCE_PER_FINDING=50

# The per-round record-count limits as the JSON object
# scripts/lib/plan-review-round.jq receives through --argjson limits.
plan_review_limits_json() {
  printf '{"findings":%d,"transitions":%d,"questions":%d,"evidence":%d}' \
    "${PLAN_REVIEW_LIMIT_FINDINGS_PER_ROUND}" "${PLAN_REVIEW_LIMIT_TRANSITIONS_PER_ROUND}" \
    "${PLAN_REVIEW_LIMIT_QUESTIONS_PER_ROUND}" "${PLAN_REVIEW_LIMIT_EVIDENCE_PER_FINDING}"
}

# Size in bytes of one file, from metadata only.
plan_review_file_size() {
  if stat -c %s "$1" > /dev/null 2>&1; then
    stat -c %s "$1"
  else
    stat -f %z "$1"
  fi
}

# Structural pre-parse walk: maximum bracket nesting depth outside strings
# and maximum string length in bytes, without parsing JSON. Runs byte-wise
# (LC_ALL=C); brackets inside strings are not structure, and an escaped
# quote does not end a string. Prints "<limit-name> <value>" and fails when
# a bound is exceeded.
plan_review_structural_limits() {
  LC_ALL=C awk -v max_depth="${PLAN_REVIEW_LIMIT_JSON_NESTING_DEPTH}" \
    -v max_string="${PLAN_REVIEW_LIMIT_STRING_BYTES}" '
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

# Applies the per-file size and structural bounds to one file, failing with
# a diagnostic naming the limit. $1 file, $2 label.
plan_review_check_file_limits() {
  local file="$1" label="$2" size structural
  size="$(plan_review_file_size "${file}")"
  if ((size > PLAN_REVIEW_LIMIT_PER_FILE_BYTES)); then
    printf '%s: limit per-file-size (%d bytes) exceeded: %d bytes\n' \
      "${label}" "${PLAN_REVIEW_LIMIT_PER_FILE_BYTES}" "${size}" >&2
    return 1
  fi
  if ! structural="$(plan_review_structural_limits "${file}")"; then
    printf '%s: limit %s (%d levels / %d bytes) exceeded: %s\n' \
      "${label}" "${structural%% *}" "${PLAN_REVIEW_LIMIT_JSON_NESTING_DEPTH}" \
      "${PLAN_REVIEW_LIMIT_STRING_BYTES}" "${structural#* }" >&2
    return 1
  fi
}
