#!/usr/bin/env bash
# Runs a CI command as a non-root user, establishing "non-root" from inside the
# job instead of requiring a runner that is configured that way.
#
#   bash ./scripts/ci-drop-root.sh COMMAND [ARG...]
#
# Why: the workspace carries permission-denied witnesses — tests that chmod a
# directory 000 or 0555 and assert the refusal GIWRI reports, such as giwri-cli's
# init_command::tests::an_unlistable_root_is_a_located_refusal_that_writes_nothing
# and an_unwritable_root_is_a_located_refusal, capture_walk's unreadable-entry
# cases and settlement_staging's unremovable-staging case. uid 0 reads and
# writes through mode bits, so as root those witnesses either fail or prove
# nothing. CI's smoke, test and coverage jobs once demanded an `unprivileged`
# runner label for that; only one runner carried it. This wrapper lets a runner
# whose jobs run as uid 0 (a rootless-podman container, for one) take the jobs
# too, with the witnesses still meaningful.
#
# What it does:
#   - Not root: exec the command unchanged. Nothing else happens.
#   - Root: ensure a build user exists (GIWRI_CI_BUILD_USER, default giwri-ci;
#     created with useradd when absent), hand the checkout to it, prove with a
#     probe that setpriv can actually become it and that it can reach the
#     checkout, then re-run this script as that user with its own HOME,
#     CARGO_HOME and RUSTUP_HOME, which execs the command.
#   - Fail closed: if any of that is impossible, or the re-run still finds
#     itself uid 0, refuse with the reason. It never runs the command as root.
#
# Why the whole command runs as the build user, rather than building as root
# and running only the test binaries as the user through cargo's
# `target.<triple>.runner`: a runner covers test executables but not what else
# these jobs run — cargo-llvm-cov's profraw writes into target/, the
# provenance tests' git reading HOME, doctests, smoke.sh's own commands — and
# each of those would need its own writability or environment patch, with any
# one missed silently running as root. Running the step as the user makes the
# job look exactly like the non-root runner the witnesses were written for. The
# cost is that the user needs its own toolchain: the Rust toolchain steps run
# through this wrapper too, so rustup installs into the user's HOME, which a
# long-lived container keeps between jobs.
#
# Why setpriv: it changes real and effective uid and gid and initializes the
# supplementary groups in one exec, with no PAM session, no login shell and no
# environment reset, so the job's environment (GIWRI_REQUIRE_SANDBOX,
# RUSTUP_TOOLCHAIN, GITHUB_*) reaches the command untouched. It ships in
# util-linux, which Debian- and Ubuntu-derived images carry.
#
# $GITHUB_PATH and $GITHUB_ENV stay root-owned and are not written as the build
# user: the wrapper puts the user's ~/.cargo/bin on PATH itself.
set -euo pipefail

self="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")"

refuse() {
    {
        printf 'ci-drop-root: refusing to run this command as root: %s\n' "$1"
        printf 'ci-drop-root: the permission-denied witnesses (chmod-000/0555 refusal tests such as\n'
        printf '  giwri-cli init_command::tests::an_unlistable_root_is_a_located_refusal_that_writes_nothing)\n'
        printf '  only measure anything when mode bits bind, and uid 0 bypasses them. Run the job on a\n'
        printf '  non-root runner, or give this one a usable non-root build user.\n'
    } >&2
    exit 1
}

# $EUID cannot be shadowed; `id -u` can, which is how the witness harness
# drives the root paths without root. Either one saying 0 counts as root, so
# a shadowed `id` can never make real root look unprivileged.
is_root() {
    [[ "${EUID}" -eq 0 || "$(id -u)" -eq 0 ]]
}

if (( $# == 0 )); then
    echo 'usage: ci-drop-root.sh COMMAND [ARG...]' >&2
    exit 2
fi

if [[ -n "${GIWRI_CI_DROPPED_ROOT:-}" ]]; then
    # The re-run as the build user. This check is the last line of defence and
    # stands on its own: the probe below can be wrong, this cannot be skipped.
    if is_root; then
        refuse 'still uid 0 after dropping to the build user'
    fi
    exec "$@"
fi

if ! is_root; then
    exec "$@"
fi

user="${GIWRI_CI_BUILD_USER:-giwri-ci}"

if ! command -v setpriv >/dev/null 2>&1; then
    refuse 'setpriv (util-linux) is not installed, so there is no way to change uid'
fi

if ! getent passwd "${user}" >/dev/null 2>&1; then
    if ! useradd --create-home --user-group --shell /bin/bash "${user}" >&2; then
        refuse "could not create the build user '${user}'"
    fi
fi
entry="$(getent passwd "${user}")" || refuse "could not create the build user '${user}'"
uid="$(cut -d: -f3 <<< "${entry}")"
gid="$(cut -d: -f4 <<< "${entry}")"
home="$(cut -d: -f6 <<< "${entry}")"
if [[ "${uid}" == 0 ]]; then
    refuse "the build user '${user}' is uid 0, so dropping to it changes nothing"
fi

# Hand the checkout over. actions/checkout wrote it as root; the user must be
# able to write target/ and anything the tests create beside the sources.
# Only a checkout is ever given away, never whatever directory this happens to
# be started in.
workspace="${GITHUB_WORKSPACE:-${PWD}}"
if [[ "${workspace}" == / || ! -e "${workspace}/.git" ]]; then
    refuse "${workspace} is not a checkout, so it will not be handed to '${user}'"
fi
chown -R "${uid}:${gid}" "${workspace}"

# The checkout stays the build user's after this job. On a persistent runner the
# next job's checkout reuses it in place without reclaiming it, and that job's
# steps that are not wrapped run git as root, which refuses a repository another
# user owns ("detected dubious ownership"; actions/checkout's own safe.directory
# entry is temporary and gone by then). Restoring ownership afterwards would not
# survive a cancelled job, which never reaches the restore, so root instead
# trusts this one checkout in its system git config, once. That grants nothing
# new: the same job's root steps already run this checkout's own scripts.
if command -v git >/dev/null 2>&1 &&
    ! git config --system --get-all safe.directory 2>/dev/null | grep -qxF -- "${workspace}"; then
    git config --system --add safe.directory "${workspace}"
fi

as_user=(setpriv "--reuid=${uid}" "--regid=${gid}" --init-groups --
    env "HOME=${home}" "USER=${user}" "LOGNAME=${user}"
    "CARGO_HOME=${home}/.cargo" "RUSTUP_HOME=${home}/.rustup"
    "PATH=${home}/.cargo/bin:${PATH}")

# Prove the drop before running anything: setresuid can be refused (a rootless
# container with a single mapped uid has no other uid to become), and a
# checkout under an unreadable parent such as /root cannot be reached by the
# user even once it owns the checkout itself.
# shellcheck disable=SC2016 # expanded by the inner shell, as the build user
if ! "${as_user[@]}" bash -c 'test "$(id -u)" -ne 0' >/dev/null 2>&1; then
    if "${as_user[@]}" true >/dev/null 2>&1; then
        refuse "setpriv ran but the build user '${user}' is still uid 0"
    fi
    refuse "could not drop to the build user '${user}' (uid ${uid}): setpriv was refused"
fi
# shellcheck disable=SC2016 # expanded by the inner shell, as the build user
if ! "${as_user[@]}" bash -c 'cd -- "$1" && test -w . && test -r "$2"' probe \
    "${workspace}" "${self}" >/dev/null 2>&1; then
    refuse "the build user '${user}' cannot reach ${workspace}; is a parent directory unreadable to it?"
fi

exec "${as_user[@]}" GIWRI_CI_DROPPED_ROOT=1 bash "${self}" "$@"
