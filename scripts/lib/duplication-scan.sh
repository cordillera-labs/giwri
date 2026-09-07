#!/usr/bin/env bash
# The scan half of the duplication check, shared by scripts/duplication.sh and
# the one real-scan test in scripts/duplication.test.sh so that what the test
# pins is the scan the check actually runs: same pinned scanner, same
# sensitivity flags, same --ignore-pattern. Sourced, not executed.

# Sensitivity. These flags live here and nowhere else. They match corpbook's
# jscpd settings deliberately, so the two repositories' duplication numbers stay
# comparable; changing them here breaks that comparison, which is a manual
# invariant rather than a checked one (docs/engineering-rules.md).
min_lines=8
min_tokens=60

# giwri_jscpd_ensure <repo_root>: prints the path of the pinned jscpd, installing
# the locked tree when the one in place is missing or diverges.
giwri_jscpd_ensure() {
    local repo_root="$1" jscpd locked_version installed_version=""
    # What this check needs from the host, named before it is needed rather
    # than discovered halfway through npm's output.
    if ! command -v node >/dev/null 2>&1 || ! command -v npm >/dev/null 2>&1; then
        echo "the duplication check cannot run on this host. Missing: node and npm (node >= 18)" >&2
        echo "On Ubuntu: sudo apt install nodejs npm" >&2
        echo "The Cordillera Labs dev bootstrap (scripts/bootstrap-dev.sh) names it too." >&2
        return 1
    fi
    # jscpd is pinned by package-lock.json — the integrity boundary for this
    # repository's one npm dependency. The installed tree is compared against
    # that lock before the scan, and `npm ci --ignore-scripts` puts the locked
    # tree in place when it diverges, so an ordinary run costs nothing and a
    # stale node_modules can never be what gets measured with.
    jscpd="${repo_root}/node_modules/.bin/jscpd"
    locked_version="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["packages"]["node_modules/jscpd"]["version"])' \
        "${repo_root}/package-lock.json")"
    if [ -r "${repo_root}/node_modules/jscpd/package.json" ]; then
        installed_version="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["version"])' \
            "${repo_root}/node_modules/jscpd/package.json")"
    fi
    if [ ! -x "${jscpd}" ] || [ "${installed_version}" != "${locked_version}" ]; then
        echo "installing jscpd ${locked_version} from the lock (npm ci --ignore-scripts)..." >&2
        if ! (cd "${repo_root}" && npm ci --ignore-scripts >&2); then
            echo "the locked npm tree could not be installed, and the duplication check needs it." >&2
            echo "A host without network access needs node_modules/ already in place." >&2
            return 1
        fi
    fi
    printf '%s\n' "${jscpd}"
}

# giwri_clone_marker_pattern <repo_root>: the scanner's --ignore-pattern for
# clone-accepted marker lines. The lexeme has one home, the judge; this asks it.
giwri_clone_marker_pattern() {
    python3 "$1/scripts/duplication-judge.py" --marker-pattern
}

# giwri_jscpd_scan <jscpd> <target> <output_dir> <marker_pattern> [--ignore ...]
# Runs the scan with the check's flags and leaves <output_dir>/jscpd-report.json.
# An empty <marker_pattern> scans with marker lines as ordinary comment tokens
# (the negative control the real-scan test needs); the check itself never does.
giwri_jscpd_scan() {
    local jscpd="$1" target="$2" output="$3" marker_pattern="$4"
    shift 4
    local scan=("${jscpd}" "${target}" --min-lines "${min_lines}" --min-tokens "${min_tokens}" \
        --mode mild --format rust --reporters json --output "${output}" --silent)
    if [ -n "${marker_pattern}" ]; then
        scan+=(--ignore-pattern "${marker_pattern}")
    fi
    scan+=("$@")
    "${scan[@]}"
}
