#!/usr/bin/env bash
# Lets root's git read this job's checkout when an earlier job on the same
# persistent runner handed it to the build user.
#
#   bash ./scripts/ci-trust-checkout.sh
#
# Every CI job runs this right after actions/checkout. scripts/ci-drop-root.sh
# chowns the checkout to its build user and never hands it back (a cancelled
# job could not), and actions/checkout reuses a persistent runner's checkout in
# place. The next job's root steps would then meet a repository another user
# owns, and git refuses it as "detected dubious ownership" (actions/checkout's
# own safe.directory entry is temporary and gone by then). That job may never
# reach a ci-drop-root.sh step before its first git call, so the trust is
# established here, at the start of every job, as well as by ci-drop-root.sh
# when it hands the checkout over.
#
# It acts only as root over a checkout root does not own, trusts that one
# checkout and nothing else, and adds the entry once. That grants nothing new:
# the same job's root steps already run this checkout's own scripts.
set -euo pipefail

workspace="${GITHUB_WORKSPACE:-${PWD}}"

if [[ "${EUID}" -ne 0 && "$(id -u)" -ne 0 ]]; then
    exit 0
fi
if [[ "${workspace}" == / || ! -e "${workspace}/.git" ]]; then
    exit 0
fi
if [[ "$(stat -c %u "${workspace}")" == 0 ]]; then
    exit 0
fi
if ! command -v git >/dev/null 2>&1; then
    exit 0
fi
if ! git config --system --get-all safe.directory 2>/dev/null | grep -qxF -- "${workspace}"; then
    git config --system --add safe.directory "${workspace}"
fi
