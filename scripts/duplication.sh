#!/usr/bin/env bash
set -euo pipefail

# Copy-paste detection over the workspace's Rust sources. Three things fail it:
#
#   * a production clone occurrence with no `clone-accepted:` marker beside it
#     (UNTRIAGED): every occurrence of a production clone must carry, in the
#     source, a line comment stating why the copy is the better design. The
#     marker is `// clone-accepted: <reason>` on its own line, anywhere in the
#     doc/attribute block above the function, impl, or block it heads; it
#     covers that item through its closing brace. A marker with no reason is
#     EMPTY and covers nothing; a marker covering no clone is STALE (the copy
#     it explained was extracted) and is removed. Test-only clones are
#     reported as mass and never need a marker;
#   * a CEILING: production duplication past it turns the check red;
#   * a recorded BASELINE (ratchet): any rise in absolute production duplicate
#     lines fails even far under the ceiling, until it is extracted or recorded
#     deliberately with --update; a percentage rise with no new duplicate line
#     is only warned about. A fall asks to be locked in, and the ratchet turns one way —
#     --update refuses to record an over-ceiling number, and refuses while any
#     occurrence is untriaged or any marker is stale or empty.
#
# A clone is not a defect. The check asks for the reason to stand beside the
# code, not for the clone to go away. scripts/duplication-judge.py owns the
# marker lexeme, the classification, and every verdict; this script is the scan
# around it, and the scan is shared with the harness's real-scan test through
# scripts/lib/duplication-scan.sh.
#
# Usage:
#   scripts/duplication.sh            report; fail on untriaged/empty/stale or over the ceiling
#   scripts/duplication.sh --update   re-record the aggregate baseline from this run
#
# GIWRI_DUPLICATION_ROOT names another checkout to judge with this one's tooling
# (its crates/ and, if present, its scripts/duplication-baseline.json); the
# harness uses it to run the hook's blocking stage over a fixture repository.

cd "$(dirname "${BASH_SOURCE[0]}")/.."
repo_root="$(pwd)"
judged_root="${GIWRI_DUPLICATION_ROOT:-${repo_root}}"

# shellcheck source=lib/duplication-scan.sh
source "${repo_root}/scripts/lib/duplication-scan.sh"

# Production ceiling, as a percentage of production (non-test) lines. Roughly
# double the state this ratchet started from: room for honest growth, red well
# before creep doubles the workspace's copy-paste. Raising it to make a run pass
# defeats the point of having it.
ceiling="${GIWRI_DUPLICATION_CEILING:-1.5}"

# Sanctioned exceptions: paths whose parallel spelling is by design, each with
# its justification beside it. Patterns are matched against paths relative to
# crates/. Adding an entry is a deliberate, greppable decision, the same shape
# the dylint corpus uses for its allow attributes. This is the path-level
# exception for a whole file (a conformance harness); an item-level exception
# is a clone-accepted marker in the source.
ignore=(
    # (empty — no production duplication in this workspace has yet been judged
    # parallel by design)
)

jscpd="$(giwri_jscpd_ensure "${repo_root}")"

# The marker lines are scanned text: jscpd in mild mode matches comment tokens,
# one per comment line, so an unadorned marker inside a span in one copy would
# SPLIT the record, a differing marker above one copy would shrink it, and one
# line is enough to carry a pair at the 8-line floor into the report. The scan
# is therefore told to look through marker lines. Three measured properties of
# jscpd 5.1.1's --ignore-pattern decide the spelling, and all three fail
# SILENTLY (the scan runs with the marker tokens in), which is why the harness
# pins them by token count: the regex is applied to the whole file text, so a
# bare `^` anchors to the file start and matches nothing; lookaround is
# unsupported, so a `(?!...)` pattern drops nothing; and the option value is
# comma-separated, so a pattern containing a comma is split into two that match
# nothing. The pattern is the judge's own lexeme with `(?m)` in front, obtained
# from the judge so the scanner and the judge name exactly the same lines.
marker_pattern="$(giwri_clone_marker_pattern "${repo_root}")"

work="$(mktemp -d)"
trap 'rm -rf "${work}"' EXIT
report="${work}/jscpd-report.json"

# The report is written into a scratch directory and never lands in the tree,
# and the judge refuses to read anything but a report this run produced: a
# scanner that dies must fail with "nothing to judge" rather than fall through
# to a stale snapshot of a tree that has since changed.
rm -f "${report}"

# jscpd is invoked with the relative path "crates" from judged_root (the scan's
# cwd), so the file names inside its report are relative to judged_root, not
# to SOURCE_ROOT ("${judged_root}/crates") below. REPORT_ROOT tells the judge
# that, so a reported "crates/giwri-engine/src/foo.rs" resolves to the same
# source-tree entry as SOURCE_ROOT's own "giwri-engine/src/foo.rs" rather than
# missing the lookup and silently counting as production.
ignore_args=()
for pattern in ${ignore[@]+"${ignore[@]}"}; do
    ignore_args+=(--ignore "crates/${pattern}")
done
if ! (cd "${judged_root}" && giwri_jscpd_scan "${jscpd}" "crates" "${work}" "${marker_pattern}" \
        ${ignore_args[@]+"${ignore_args[@]}"} >/dev/null); then
    echo "jscpd exited non-zero; the verdict below stands only if it left a report." >&2
fi

# The judge's own words are the verdict, on stdout and stderr as it wrote them,
# and also gathered into one file for the CI job summary.
verdict="${work}/verdict.txt"
status=0
REPORT="${report}" \
BASELINE="${judged_root}/scripts/duplication-baseline.json" \
CEILING="${ceiling}" \
SOURCE_ROOT="${judged_root}/crates" \
REPORT_ROOT="${judged_root}" \
IGNORE="$(printf '%s\n' ${ignore[@]+"${ignore[@]}"})" \
    python3 "${repo_root}/scripts/duplication-judge.py" "$@" \
    > "${work}/verdict.out" 2> "${work}/verdict.err" || status=$?
cat "${work}/verdict.out"
cat "${work}/verdict.err" >&2
cat "${work}/verdict.out" "${work}/verdict.err" > "${verdict}"

# CI reads the job summary before it reads a log, so the verdict goes there too.
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
    {
        printf '## Code duplication\n\n```text\n'
        cat "${verdict}"
        printf '```\n'
    } >> "${GITHUB_STEP_SUMMARY}"
fi

exit "${status}"
