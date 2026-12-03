#!/usr/bin/env bash
set -euo pipefail

# Witness tests for scripts/ci-drop-root.sh, the wrapper CI's smoke, test and
# coverage jobs run their build and test commands through so that a runner
# whose job uid is 0 (a rootless-podman container, for one) still executes the
# permission-denied witnesses as an ordinary user.
#
# What can silently stop biting here is the fail-closed half: a wrapper that,
# on a root runner, quietly ran the command as root would turn every
# permission-denied witness into a pass-by-bypass or a spurious failure, and a
# wrapper that swallowed the command's exit status would turn a red suite
# green. So the root paths are driven with `id`, `getent`, `useradd`, `chown`
# and `setpriv` shadowed on PATH, the way desktop-check.test.sh shadows
# pkg-config: no root is needed for the stubbed cases, and no account is ever
# created on the host running this.
#
# One case is real rather than stubbed: with GIWRI_TEST_DOCKER=1 the wrapper
# runs as genuine uid 0 inside a throwaway `docker run --rm` container and must
# make a chmod-000 directory unreadable to the command it wraps. It is opt-in
# because CI hosts differ in whether Docker is reachable; when it does not run,
# this harness says SKIPPED rather than letting silence read as success.

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
wrapper="${script_dir}/ci-drop-root.sh"
tmp_dir="$(mktemp -d)"
trap 'rm -rf "${tmp_dir}"' EXIT

# These witnesses drive the root paths by shadowing `id`, and the scripts
# under test also consult $EUID, which no stub can change. Run as real root,
# every non-root case would take the root path and fail confusingly, so refuse
# up front. CI runs this harness through scripts/ci-drop-root.sh, which leaves
# a non-root runner's job as it is and drops a root runner's to the build user.
if [[ "${EUID}" -eq 0 ]]; then
    echo "ci-drop-root test: run this as a non-root user (CI wraps it in scripts/ci-drop-root.sh)" >&2
    exit 1
fi

# CI runs this harness through ci-drop-root.sh itself, so the build user's
# environment carries the wrapper's re-run marker; every wrapper started here
# would otherwise take the re-run branch. Each case starts the wrapper afresh,
# and the one that wants the re-run branch sets the marker itself.
unset GIWRI_CI_DROPPED_ROOT

failures=0

fail() {
    printf 'ci-drop-root test failed: %s\n' "$1" >&2
    failures=$((failures + 1))
}

# ---------------------------------------------------------------------------
# Shadowed host tools.
#
# `id` answers from GIWRI_TEST_UID (the "current" uid). `setpriv` records its
# arguments and runs the command after `--`, exporting the --reuid it was given
# as the new GIWRI_TEST_UID — unless GIWRI_TEST_SETPRIV is `fail` (it refuses,
# as setresuid(2) does without CAP_SETUID or a mapped uid) or `noop` (it
# "succeeds" without changing uid, the case the wrapper must still catch).
# `getent passwd` answers from a passwd file the test controls, and `useradd`
# appends to it unless told to fail. `chown` only records.
# ---------------------------------------------------------------------------
shadow_bin="${tmp_dir}/bin"
log="${tmp_dir}/calls"
passwd="${tmp_dir}/passwd"
mkdir -p "${shadow_bin}"

cat > "${shadow_bin}/id" <<'STUB'
#!/usr/bin/env bash
case "$*" in
    -u) printf '%s\n' "${GIWRI_TEST_UID}" ;;
    *) printf 'unexpected id %s\n' "$*" >&2; exit 64 ;;
esac
STUB

cat > "${shadow_bin}/setpriv" <<'STUB'
#!/usr/bin/env bash
printf 'setpriv %s\n' "$*" >> "${GIWRI_TEST_LOG}"
if [[ "${GIWRI_TEST_SETPRIV:-ok}" == fail ]]; then
    echo 'setpriv: setresuid failed: Invalid argument' >&2
    exit 1
fi
uid=''
while (( $# )); do
    case "$1" in
        --reuid=*) uid="${1#--reuid=}" ;;
        --) shift; break ;;
    esac
    shift
done
if [[ "${GIWRI_TEST_SETPRIV:-ok}" != noop ]]; then
    export GIWRI_TEST_UID="${uid}"
fi
exec "$@"
STUB

cat > "${shadow_bin}/getent" <<'STUB'
#!/usr/bin/env bash
[[ "$1" == passwd ]] || exit 64
line="$(grep "^$2:" "${GIWRI_TEST_PASSWD}" || true)"
[[ -n "${line}" ]] || exit 2
printf '%s\n' "${line}"
STUB

cat > "${shadow_bin}/useradd" <<'STUB'
#!/usr/bin/env bash
printf 'useradd %s\n' "$*" >> "${GIWRI_TEST_LOG}"
if [[ "${GIWRI_TEST_USERADD:-ok}" == fail ]]; then
    echo 'useradd: cannot lock /etc/passwd' >&2
    exit 1
fi
user="${!#}"
printf '%s:x:1777:1777::%s:/bin/bash\n' "${user}" "${GIWRI_TEST_HOME_ROOT}/${user}" \
    >> "${GIWRI_TEST_PASSWD}"
STUB

cat > "${shadow_bin}/chown" <<'STUB'
#!/usr/bin/env bash
printf 'chown %s\n' "$*" >> "${GIWRI_TEST_LOG}"
STUB

# `git config --system` answers from, and appends to, a file the test controls,
# so the root path's safe.directory entry is observable without touching the
# host's /etc/gitconfig.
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

# A workspace the wrapper is willing to hand over: it insists on a checkout.
workspace="${tmp_dir}/workspace"
mkdir -p "${workspace}/.git"

out=''
err=''
status=0

# run_wrapper ENV... -- COMMAND...: run the wrapper from the workspace with the
# shadowed tools first on PATH, capturing stdout, stderr and status apart.
run_wrapper() {
    local -a assignments=()
    while [[ "$1" != -- ]]; do
        assignments+=("$1")
        shift
    done
    shift
    : > "${log}"
    set +e
    out="$(cd "${workspace}" && env PATH="${shadow_bin}:${PATH}" \
        GIWRI_TEST_LOG="${log}" GIWRI_TEST_PASSWD="${passwd}" GIWRI_TEST_GITCONFIG="${gitconfig}" \
        GIWRI_TEST_HOME_ROOT="${tmp_dir}/home" GITHUB_WORKSPACE="${workspace}" \
        "${assignments[@]}" bash "${wrapper}" "$@" 2>"${tmp_dir}/stderr")"
    status=$?
    set -e
    err="$(cat "${tmp_dir}/stderr")"
}

gitconfig="${tmp_dir}/gitconfig"

reset_passwd() {
    : > "${gitconfig}"
    printf 'root:x:0:0::/root:/bin/bash\n' > "${passwd}"
    printf 'giwri-ci:x:1500:1600::%s/giwri-ci:/bin/bash\n' "${tmp_dir}/home" >> "${passwd}"
}

# The probe command every case wraps: report the uid and HOME the command
# sees, echo its arguments one per line, and exit with a chosen status.
# shellcheck disable=SC2016 # expanded by the wrapped shell
probe=(bash -c 'printf "uid=%s home=%s\n" "$(id -u)" "${HOME}"; printf "arg=%s\n" "$@"; exit 7' probe)

witness_phrase='permission-denied witnesses'

expect_refusal() {
    local label="$1" phrase="$2"
    if (( status == 0 )); then
        fail "${label}: the wrapper succeeded; stdout:
${out}"
    fi
    if [[ "${out}" == *uid=* ]]; then
        fail "${label}: the wrapped command ran; stdout:
${out}"
    fi
    if [[ "${err}" != *"${witness_phrase}"* ]]; then
        fail "${label}: the refusal does not name the ${witness_phrase}; stderr:
${err}"
    fi
    if [[ "${err}" != *"${phrase}"* ]]; then
        fail "${label}: the refusal does not say '${phrase}'; stderr:
${err}"
    fi
}

# ---------------------------------------------------------------------------
# A non-root runner: the command runs unchanged, as the current user, with its
# arguments and exit status intact, and nothing privileged is attempted.
# ---------------------------------------------------------------------------
reset_passwd
run_wrapper GIWRI_TEST_UID=1000 HOME=/home/runner -- "${probe[@]}" 'two words' '' '*'
if (( status != 7 )); then
    fail "non-root passthrough returned ${status}, not the command's 7; stderr:
${err}"
fi
expected_out='uid=1000 home=/home/runner
arg=two words
arg=
arg=*'
if [[ "${out}" != "${expected_out}" ]]; then
    fail "non-root passthrough changed the command's view; stdout:
${out}"
fi
if [[ -s "${log}" ]]; then
    fail "non-root passthrough attempted privileged work:
$(cat "${log}")"
fi

# ---------------------------------------------------------------------------
# A root runner with the build user present: the workspace is handed over, the
# command runs as that user with its HOME, arguments and status intact.
# ---------------------------------------------------------------------------
reset_passwd
run_wrapper GIWRI_TEST_UID=0 HOME=/root -- "${probe[@]}" 'two words' '' '*'
if (( status != 7 )); then
    fail "root drop returned ${status}, not the command's 7; stderr:
${err}"
fi
expected_out="uid=1500 home=${tmp_dir}/home/giwri-ci
arg=two words
arg=
arg=*"
if [[ "${out}" != "${expected_out}" ]]; then
    fail "root drop did not run the command as the build user; stdout:
${out}
stderr:
${err}"
fi
if ! grep -qx "chown -R 1500:1600 ${workspace}" "${log}"; then
    fail "root drop did not hand the workspace to the build user; calls:
$(cat "${log}")"
fi
if ! grep -q -- '--reuid=1500 --regid=1600 --init-groups' "${log}"; then
    fail "root drop did not change real and effective uid and gid together; calls:
$(cat "${log}")"
fi
if grep -q '^useradd' "${log}"; then
    fail "root drop created a build user that already existed"
fi
# The checkout now belongs to the build user, and on a persistent runner it
# stays that way into the next job, whose steps that are not wrapped run git
# as root and would refuse the repository as "dubious ownership". Root marks
# this one checkout safe, once, in its system git config.
if [[ "$(grep -c "^git config --system --add safe.directory ${workspace}\$" "${log}")" != 1 ]]; then
    fail "root drop did not mark the handed-over checkout safe for root's git; calls:
$(cat "${log}")"
fi

# A checkout already marked safe is not marked again: the entry does not pile
# up across jobs on a long-lived runner.
run_wrapper GIWRI_TEST_UID=0 HOME=/root -- true
if grep -q '^git config' "${log}"; then
    fail "an already-safe checkout was marked again; calls:
$(cat "${log}")"
fi
if [[ "$(grep -cxF "${workspace}" "${gitconfig}")" != 1 ]]; then
    fail "the safe.directory entry is not present exactly once:
$(cat "${gitconfig}")"
fi

# The status of a successful command is propagated too, not just failures.
reset_passwd
run_wrapper GIWRI_TEST_UID=0 HOME=/root -- true
if (( status != 0 )); then
    fail "root drop turned a successful command into status ${status}; stderr:
${err}"
fi

# The build user is named by GIWRI_CI_BUILD_USER and created when absent.
reset_passwd
run_wrapper GIWRI_TEST_UID=0 HOME=/root GIWRI_CI_BUILD_USER=builder -- "${probe[@]}"
if [[ "${out}" != "uid=1777 home=${tmp_dir}/home/builder"$'\n'"arg=" ]]; then
    fail "an absent build user was not created and used; stdout:
${out}
stderr:
${err}"
fi
if ! grep -q '^useradd .*builder$' "${log}"; then
    fail "an absent build user was not created with useradd; calls:
$(cat "${log}")"
fi

# ---------------------------------------------------------------------------
# Refusals: a root job that cannot become someone else must not run at all.
# ---------------------------------------------------------------------------

# setresuid refused (a container with a single mapped uid, or no CAP_SETUID).
reset_passwd
run_wrapper GIWRI_TEST_UID=0 HOME=/root GIWRI_TEST_SETPRIV=fail -- "${probe[@]}"
expect_refusal 'setpriv refused' 'could not drop'

# The build user cannot be created.
reset_passwd
run_wrapper GIWRI_TEST_UID=0 HOME=/root GIWRI_CI_BUILD_USER=builder GIWRI_TEST_USERADD=fail \
    -- "${probe[@]}"
expect_refusal 'useradd refused' 'could not create'

# The named build user is itself uid 0: dropping to it changes nothing.
reset_passwd
run_wrapper GIWRI_TEST_UID=0 HOME=/root GIWRI_CI_BUILD_USER=root -- "${probe[@]}"
expect_refusal 'build user is root' 'uid 0'

# setpriv reports success but the uid did not change.
reset_passwd
run_wrapper GIWRI_TEST_UID=0 HOME=/root GIWRI_TEST_SETPRIV=noop -- "${probe[@]}"
expect_refusal 'uid 0 after the drop' 'still uid 0'

# The dropped half on its own, still uid 0: the last line of defence, which no
# probe ahead of it is allowed to stand in for.
reset_passwd
run_wrapper GIWRI_TEST_UID=0 HOME=/root GIWRI_CI_DROPPED_ROOT=1 -- "${probe[@]}"
expect_refusal 'marked dropped but uid 0' 'still uid 0'

# No setpriv on PATH at all. PATH holds only the shadowed tools plus links to
# the few real ones the wrapper needs, so the host's own setpriv is not found.
reset_passwd
bare_bin="${tmp_dir}/bare-bin"
mkdir -p "${bare_bin}"
for tool in id getent useradd chown; do
    ln -s "${shadow_bin}/${tool}" "${bare_bin}/${tool}"
done
for tool in bash basename env cat cut dirname grep; do
    ln -s "$(command -v "${tool}")" "${bare_bin}/${tool}"
done
: > "${log}"
set +e
out="$(cd "${workspace}" && env PATH="${bare_bin}" GIWRI_TEST_LOG="${log}" \
    GIWRI_TEST_PASSWD="${passwd}" GITHUB_WORKSPACE="${workspace}" GIWRI_TEST_UID=0 HOME=/root \
    "${bare_bin}/bash" "${wrapper}" "${probe[@]}" 2>"${tmp_dir}/stderr")"
status=$?
set -e
err="$(cat "${tmp_dir}/stderr")"
expect_refusal 'no setpriv' 'setpriv'

# A workspace that is not a checkout is never chowned: the wrapper must not be
# able to give away an arbitrary directory it happens to be started in.
reset_passwd
saved_workspace="${workspace}"
workspace="${tmp_dir}/not-a-checkout"
mkdir -p "${workspace}"
run_wrapper GIWRI_TEST_UID=0 HOME=/root -- "${probe[@]}"
expect_refusal 'not a checkout' 'checkout'
if grep -q '^chown' "${log}"; then
    fail "a directory that is not a checkout was chowned"
fi
workspace="${saved_workspace}"

# No command at all is a usage error, not a silent success.
run_wrapper GIWRI_TEST_UID=1000 --
if (( status != 2 )); then
    fail "no command returned ${status}, not the usage status 2"
fi

# ---------------------------------------------------------------------------
# Real uid 0, opt-in: inside a throwaway container the wrapper must make mode
# bits bind for the wrapped command, which is the whole point. As a control,
# the same command run as root without the wrapper must read through them.
# ---------------------------------------------------------------------------
if [[ "${GIWRI_TEST_DOCKER:-0}" == 1 ]]; then
    image="${GIWRI_TEST_DOCKER_IMAGE:-ubuntu:24.04}"
    set +e
    docker_out="$(docker run --rm -v "${wrapper}:/opt/ci-drop-root.sh:ro" -v "${script_dir}/ci-trust-checkout.sh:/opt/ci-trust-checkout.sh:ro" "${image}" bash -c '
        set -u
        mkdir -p /w/.git /w/sealed && cd /w && chmod 000 /w/sealed
        check="test \"\$(id -u)\" -ne 0 && ! ls /w/sealed >/dev/null 2>&1 && touch /w/written"
        bash -c "ls /w/sealed >/dev/null" && echo "control: root reads a chmod-000 directory"
        bash /opt/ci-drop-root.sh bash -c "${check}"
        echo "wrapped status $?"
        test "$(stat -c %U /w/written)" = giwri-ci && echo "written by giwri-ci"
    ' 2>&1)"
    set -e
    for expected in 'control: root reads a chmod-000 directory' 'wrapped status 0' \
        'written by giwri-ci'; do
        if [[ "${docker_out}" != *"${expected}"* ]]; then
            fail "real-root container did not report '${expected}'; output:
${docker_out}"
        fi
    done
    echo 'ci-drop-root: real uid-0 container case passed.'
else
    echo 'SKIPPED ci-drop-root real uid-0 container case: set GIWRI_TEST_DOCKER=1 to run it.'
fi

if (( failures > 0 )); then
    printf '%d ci-drop-root witness(es) failed.\n' "${failures}" >&2
    exit 1
fi
echo 'GIWRI ci-drop-root witnesses passed.'
