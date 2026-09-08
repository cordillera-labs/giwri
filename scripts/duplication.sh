#!/usr/bin/env bash
set -euo pipefail

# Copy-paste detection over the workspace's Rust sources, judged against two
# lines rather than one:
#
#   * a CEILING (fails): production duplication past it turns the check red;
#   * a recorded BASELINE (ratchet): any rise is warned about even far under the
#     ceiling, so creep is a sequence of deliberate decisions rather than
#     something nobody ever said yes to. A fall asks to be locked in, and the
#     ratchet turns one way — --update refuses to record an over-ceiling number.
#
# The ceiling binds PRODUCTION clones. Most of this workspace's duplicated mass
# is test-gated fixture prose, where parallel spellings are what make each test
# readable on its own; the total, the clone count, and the test-clone mass are
# reported for the record but not gated. scripts/duplication-judge.py owns that
# classification and every verdict; this script is the scan around it.
#
# Usage:
#   scripts/duplication.sh            report; warn on a rise, fail over the ceiling
#   scripts/duplication.sh --update   re-record the baseline from this run

cd "$(dirname "${BASH_SOURCE[0]}")/.."
repo_root="$(pwd)"

# Sensitivity. These flags live here and nowhere else. They match corpbook's
# jscpd settings deliberately, so the two repositories' duplication numbers stay
# comparable; changing them here breaks that comparison, which is a manual
# invariant rather than a checked one (docs/engineering-rules.md).
min_lines=8
min_tokens=60

# Production ceiling, as a percentage of production (non-test) lines. Roughly
# double the state this ratchet started from: room for honest growth, red well
# before creep doubles the workspace's copy-paste. Raising it to make a run pass
# defeats the point of having it.
ceiling="${GIWRI_DUPLICATION_CEILING:-1.5}"

# Sanctioned exceptions: paths whose parallel spelling is by design, each with
# its justification beside it. Patterns are matched against paths relative to
# crates/. Adding an entry is a deliberate, greppable decision, the same shape
# the dylint corpus uses for its allow attributes.
ignore=(
    # (empty — no production duplication in this workspace has yet been judged
    # parallel by design)
)

# What this check needs from the host, named before it is needed rather than
# discovered halfway through npm's output.
if ! command -v node >/dev/null 2>&1 || ! command -v npm >/dev/null 2>&1; then
    echo "the duplication check cannot run on this host. Missing: node and npm (node >= 18)" >&2
    echo "On Ubuntu: sudo apt install nodejs npm" >&2
    echo "The Cordillera Labs dev bootstrap (scripts/bootstrap-dev.sh) names it too." >&2
    exit 1
fi

# jscpd is pinned by package-lock.json — the integrity boundary for this
# repository's one npm dependency. The installed tree is compared against that
# lock before the scan, and `npm ci --ignore-scripts` puts the locked tree in
# place when it diverges, so an ordinary run costs nothing and a stale
# node_modules can never be what gets measured with.
jscpd="${repo_root}/node_modules/.bin/jscpd"
locked_version="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["packages"]["node_modules/jscpd"]["version"])' \
    "${repo_root}/package-lock.json")"
installed_version=""
if [ -r "${repo_root}/node_modules/jscpd/package.json" ]; then
    installed_version="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["version"])' \
        "${repo_root}/node_modules/jscpd/package.json")"
fi

if [ ! -x "${jscpd}" ] || [ "${installed_version}" != "${locked_version}" ]; then
    echo "installing jscpd ${locked_version} from the lock (npm ci --ignore-scripts)..." >&2
    if ! npm ci --ignore-scripts >&2; then
        echo "the locked npm tree could not be installed, and the duplication check needs it." >&2
        echo "A host without network access needs node_modules/ already in place." >&2
        exit 1
    fi
fi

work="$(mktemp -d)"
trap 'rm -rf "${work}"' EXIT
report="${work}/jscpd-report.json"

# The report is written into a scratch directory and never lands in the tree,
# and the judge refuses to read anything but a report this run produced: a
# scanner that dies must fail with "nothing to judge" rather than fall through
# to a stale snapshot of a tree that has since changed.
rm -f "${report}"

# jscpd is invoked with the relative path "crates" from repo_root (this
# script's cwd, above), so the file names inside its report are relative to
# repo_root, not to SOURCE_ROOT ("${repo_root}/crates") below. REPORT_ROOT
# tells the judge that, so a reported "crates/giwri-engine/src/foo.rs" resolves
# to the same source-tree entry as SOURCE_ROOT's own "giwri-engine/src/foo.rs"
# rather than missing the lookup and silently counting as production.
scan=("${jscpd}" "crates" --min-lines "${min_lines}" --min-tokens "${min_tokens}" \
    --mode mild --format rust --reporters json --output "${work}" --silent)
for pattern in "${ignore[@]}"; do
    scan+=(--ignore "crates/${pattern}")
done

if ! "${scan[@]}" >/dev/null; then
    echo "jscpd exited non-zero; the verdict below stands only if it left a report." >&2
fi

# The judge's own words are the verdict, on stdout and stderr as it wrote them,
# and also gathered into one file for the CI job summary.
verdict="${work}/verdict.txt"
status=0
REPORT="${report}" \
BASELINE="${repo_root}/scripts/duplication-baseline.json" \
CEILING="${ceiling}" \
SOURCE_ROOT="${repo_root}/crates" \
REPORT_ROOT="${repo_root}" \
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
