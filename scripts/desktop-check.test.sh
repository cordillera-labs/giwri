#!/usr/bin/env bash
set -euo pipefail

# Witness tests for scripts/desktop-check.sh — the desktop application's gate,
# the one scripts/check.sh runs so the all-repository gate includes the desktop
# leg (docs/engineering-rules.md).
#
# What is witnessed here is the part that can silently stop biting: the host
# library preflight. A missing WebKitGTK stack must refuse the gate with the
# exact `apt install` line, because the alternative — discovering it inside
# webkit2gtk-sys's build script after a long install-and-build — is the
# illegible failure that preflight exists to replace. So the preflight is
# driven with `pkg-config` shadowed on PATH, in both directions: reporting the
# libraries missing must refuse, and reporting them present must not.
#
# `--preflight-only` is what makes that possible without a build: the harness
# never installs a node graph, never compiles a Tauri crate, and asserts that
# it did not, by shadowing `pnpm` and `cargo` with shims that would leave a
# marker file behind if they were ever reached.

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "${script_dir}/.." && pwd)"
gate="${script_dir}/desktop-check.sh"
tmp_dir="$(mktemp -d)"
trap 'rm -rf "${tmp_dir}"' EXIT

failures=0

fail() {
    printf 'desktop gate test failed: %s\n' "$1" >&2
    failures=$((failures + 1))
}

apt_line='sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev'

# A scratch bin directory holding a `pkg-config` that answers as told, plus
# `pnpm` and `cargo` shims that record having been called. `node` is left as
# the host's own, since the preflight only asks whether it exists.
shadow_bin="${tmp_dir}/bin"
marker="${tmp_dir}/heavy-work-was-reached"
mkdir -p "${shadow_bin}"
printf '#!/usr/bin/env bash\nexit "${GIWRI_TEST_PKG_CONFIG_STATUS:-0}"\n' > "${shadow_bin}/pkg-config"
for tool in pnpm cargo; do
    printf '#!/usr/bin/env bash\nprintf "%%s %%s\\n" "%s" "$*" >> "%s"\nexit 0\n' \
        "${tool}" "${marker}" > "${shadow_bin}/${tool}"
done
chmod +x "${shadow_bin}"/*

out=''
status=0

run_preflight() {
    set +e
    out="$(PATH="${shadow_bin}:${PATH}" GIWRI_TEST_PKG_CONFIG_STATUS="$1" \
        bash "${gate}" --preflight-only 2>&1)"
    status=$?
    set -e
}

# ---------------------------------------------------------------------------
# The libraries reported missing: refused, with the install line in the output.
# ---------------------------------------------------------------------------
run_preflight 1
if (( status == 0 )); then
    fail "the preflight passed with the host libraries reported missing; output:
${out}"
fi
if [[ "${out}" != *"${apt_line}"* ]]; then
    fail "the refusal did not carry the apt install line; output:
${out}"
fi

# The refusal must be on stderr: it is the diagnostic a runner's log is read
# for, and a diagnostic on stdout is one a `>/dev/null` caller loses.
set +e
stderr_only="$(PATH="${shadow_bin}:${PATH}" GIWRI_TEST_PKG_CONFIG_STATUS=1 \
    bash "${gate}" --preflight-only 2>&1 >/dev/null)"
set -e
if [[ "${stderr_only}" != *"${apt_line}"* ]]; then
    fail "the apt install line was not written to stderr; stderr was:
${stderr_only}"
fi

# ---------------------------------------------------------------------------
# The libraries reported present: the preflight passes. Without this the
# refusal above would be satisfied by a preflight that always refuses.
# ---------------------------------------------------------------------------
run_preflight 0
if (( status != 0 )); then
    fail "the preflight refused a host whose libraries are present; output:
${out}"
fi
if [[ "${out}" != *"preflights passed"* ]]; then
    fail "the passing preflight said nothing about having run; output:
${out}"
fi

# ---------------------------------------------------------------------------
# --preflight-only installs nothing and builds nothing.
# ---------------------------------------------------------------------------
if [ -e "${marker}" ]; then
    fail "--preflight-only reached pnpm or cargo:
$(cat "${marker}")"
fi

# An argument the gate does not recognize is refused rather than treated as the
# default, the way scripts/pre-commit.sh refuses one: a tolerated argument
# silently means "run everything", so a typo in --preflight-only would start a
# full desktop build where the caller asked for a seconds-long preflight.
set +e
PATH="${shadow_bin}:${PATH}" bash "${gate}" --preflight-onlyy >/dev/null 2>&1
status=$?
set -e
if (( status == 0 )); then
    fail 'an unrecognized argument was accepted'
fi
if [ -e "${marker}" ]; then
    fail "an unrecognized argument fell through to the gate's real work:
$(cat "${marker}")"
fi

# ---------------------------------------------------------------------------
# The all-repository gate includes the desktop leg. This is a claim
# docs/engineering-rules.md makes in prose (choice 9 of
# agent-plans/2026-09-10-desktop-frontend-scaffold.md), and it is one line of
# scripts/check.sh away from being quietly untrue.
# ---------------------------------------------------------------------------
if ! grep -q 'scripts/desktop-check.sh' "${repo_root}/scripts/check.sh"; then
    fail 'scripts/check.sh does not run scripts/desktop-check.sh (the gate no longer includes the desktop leg)'
fi
if ! grep -q 'scripts/node-supply-chain.sh' "${repo_root}/scripts/desktop-check.sh"; then
    fail 'scripts/desktop-check.sh does not run the node supply-chain gate'
fi

if (( failures > 0 )); then
    printf '\n%d desktop gate test(s) failed.\n' "${failures}" >&2
    exit 1
fi

printf 'GIWRI desktop gate tests passed.\n'
