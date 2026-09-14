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
# the workspace's locked tree when the one in place is missing or diverges.
giwri_jscpd_ensure() {
    local repo_root="$1" jscpd pinned_version installed_version=""
    # What this check needs from the host, named before it is needed rather
    # than discovered halfway through the package manager's output. pnpm owns
    # the whole node graph here (root tooling plus apps/*), so npm is not a
    # substitute: it would resolve a second, unlocked tree beside pnpm's.
    if ! command -v node >/dev/null 2>&1 || ! command -v pnpm >/dev/null 2>&1; then
        echo "the duplication check cannot run on this host. Missing: node and pnpm (node >= 22)" >&2
        echo "On Ubuntu: sudo apt install nodejs, then 'corepack enable' or 'npm install -g pnpm@12.3.4'" >&2
        echo "The Cordillera Labs dev bootstrap (scripts/bootstrap-dev.sh) names them too." >&2
        return 1
    fi
    # jscpd is pinned exactly in the root package.json, and pnpm-lock.yaml is
    # the integrity boundary for the tree that pin resolves to. The pin is read
    # from the manifest rather than the lock because the manifest is where the
    # decision is written; the lock is what makes installing it reproducible.
    #
    # An inexact pin (a range, a tag, a git URL) is refused rather than
    # tolerated: this scanner's exact version is part of what the duplication
    # numbers mean, and a range would let a routine install change them
    # silently.
    jscpd="${repo_root}/node_modules/.bin/jscpd"
    pinned_version="$(python3 -c \
        'import json,sys; print(json.load(open(sys.argv[1]))["devDependencies"]["jscpd"])' \
        "${repo_root}/package.json" 2>/dev/null || true)"
    # The same shape scripts/node-supply-chain.sh demands of the packageManager
    # pin: a full major.minor.patch and nothing after it, so a partial version
    # or a pre-release tag is refused along with a range.
    if [[ ! "${pinned_version}" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
        echo "the duplication check needs an exact jscpd version in ${repo_root}/package.json" >&2
        echo "devDependencies.jscpd is '${pinned_version}', which is not an exact major.minor.patch version." >&2
        return 1
    fi
    if [ -r "${repo_root}/node_modules/jscpd/package.json" ]; then
        installed_version="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["version"])' \
            "${repo_root}/node_modules/jscpd/package.json")"
    fi
    if [ ! -x "${jscpd}" ] || [ "${installed_version}" != "${pinned_version}" ]; then
        echo "installing jscpd ${pinned_version} from the lock (pnpm install --frozen-lockfile --ignore-scripts)..." >&2
        if ! (cd "${repo_root}" && pnpm install --frozen-lockfile --ignore-scripts >&2); then
            echo "the locked pnpm tree could not be installed, and the duplication check needs it." >&2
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
