#!/usr/bin/env bash
set -euo pipefail

# Witness tests for scripts/ci-trust-checkout.sh, the step every CI job runs
# right after actions/checkout so that root's git accepts a persistent
# runner's checkout that an earlier job's ci-drop-root.sh handed to the build
# user.
#
# What can silently stop biting: the step doing nothing on the runner that
# needs it (root, checkout owned by someone else), which turns the next git
# call into "detected dubious ownership"; and the step trusting more than the
# one checkout, or piling the entry up job after job. `id`, `stat` and `git`
# are shadowed on PATH, so no root is needed and the host's /etc/gitconfig is
# never touched.

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
script="${script_dir}/ci-trust-checkout.sh"
tmp_dir="$(mktemp -d)"
trap 'rm -rf "${tmp_dir}"' EXIT

# These witnesses drive the root paths by shadowing `id`, and the scripts
# under test also consult $EUID, which no stub can change. Run as real root,
# every non-root case would take the root path and fail confusingly, so refuse
# up front. CI runs this harness through scripts/ci-drop-root.sh, which leaves
# a non-root runner's job as it is and drops a root runner's to the build user.
if [[ "${EUID}" -eq 0 ]]; then
    echo "ci-trust-checkout test: run this as a non-root user (CI wraps it in scripts/ci-drop-root.sh)" >&2
    exit 1
fi

failures=0

fail() {
    printf 'ci-trust-checkout test failed: %s\n' "$1" >&2
    failures=$((failures + 1))
}

shadow_bin="${tmp_dir}/bin"
log="${tmp_dir}/calls"
gitconfig="${tmp_dir}/gitconfig"
mkdir -p "${shadow_bin}"

cat > "${shadow_bin}/id" <<'STUB'
#!/usr/bin/env bash
case "$*" in
    -u) printf '%s\n' "${GIWRI_TEST_UID}" ;;
    *) printf 'unexpected id %s\n' "$*" >&2; exit 64 ;;
esac
STUB

# `stat -c %u PATH` answers the owner the test chose.
cat > "${shadow_bin}/stat" <<'STUB'
#!/usr/bin/env bash
[[ "$1" == -c && "$2" == %u ]] || { printf 'unexpected stat %s\n' "$*" >&2; exit 64; }
printf '%s\n' "${GIWRI_TEST_OWNER}"
STUB

cat > "${shadow_bin}/git" <<'STUB'
#!/usr/bin/env bash
case "$*" in
    'config --system --get-all safe.directory')
        cat "${GIWRI_TEST_GITCONFIG}" 2>/dev/null ;;
    'config --system --add safe.directory '*)
        printf 'git %s\n' "$*" >> "${GIWRI_TEST_LOG}"
        printf '%s\n' "${!#}" >> "${GIWRI_TEST_GITCONFIG}" ;;
    *) printf 'unexpected git %s\n' "$*" >&2; exit 64 ;;
esac
STUB
chmod +x "${shadow_bin}"/*

workspace="${tmp_dir}/work/giwri"
mkdir -p "${workspace}/.git"
not_a_checkout="${tmp_dir}/work/plain"
mkdir -p "${not_a_checkout}"

status=0
err=''

# run_trust UID OWNER [WORKSPACE]
run_trust() {
    : > "${log}"
    set +e
    (cd "${3:-${workspace}}" && env PATH="${shadow_bin}:${PATH}" \
        GIWRI_TEST_UID="$1" GIWRI_TEST_OWNER="$2" GIWRI_TEST_LOG="${log}" \
        GIWRI_TEST_GITCONFIG="${gitconfig}" GITHUB_WORKSPACE="${3:-${workspace}}" \
        bash "${script}") 2>"${tmp_dir}/stderr"
    status=$?
    set -e
    err="$(cat "${tmp_dir}/stderr")"
}

# A non-root job reads its own checkout; nothing to trust.
: > "${gitconfig}"
run_trust 1000 1500
if (( status != 0 )) || [[ -s "${log}" ]]; then
    fail "a non-root job changed git config or failed (status ${status}): $(cat "${log}") ${err}"
fi

# Root over a checkout root owns: git accepts it already.
run_trust 0 0
if (( status != 0 )) || [[ -s "${log}" ]]; then
    fail "a root-owned checkout was marked safe or the step failed (status ${status}): $(cat "${log}") ${err}"
fi

# Root over a checkout an earlier job handed to the build user: this is the
# mercury case that failed quality-preflight with "dubious ownership".
run_trust 0 1500
if (( status != 0 )); then
    fail "trusting a build-user-owned checkout failed (status ${status}): ${err}"
fi
if [[ "$(grep -c "^git config --system --add safe.directory ${workspace}\$" "${log}")" != 1 ]]; then
    fail "root did not mark the build-user-owned checkout safe; calls:
$(cat "${log}")"
fi

# The next job finds it already trusted and adds nothing.
run_trust 0 1500
if (( status != 0 )) || [[ -s "${log}" ]]; then
    fail "an already-safe checkout was marked again (status ${status}): $(cat "${log}")"
fi
if [[ "$(grep -cxF "${workspace}" "${gitconfig}")" != 1 ]]; then
    fail "the safe.directory entry is not present exactly once:
$(cat "${gitconfig}")"
fi

# Only a checkout is ever trusted, never whatever directory the step started in.
: > "${gitconfig}"
run_trust 0 1500 "${not_a_checkout}"
if (( status != 0 )) || [[ -s "${log}" ]]; then
    fail "a directory that is not a checkout was marked safe (status ${status}): $(cat "${log}")"
fi

if (( failures > 0 )); then
    printf '%d ci-trust-checkout test(s) failed\n' "${failures}" >&2
    exit 1
fi
echo 'ci-trust-checkout tests passed'
