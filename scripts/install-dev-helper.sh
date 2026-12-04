#!/usr/bin/env bash
set -euo pipefail

# Puts a freshly built sandbox helper where an AppArmor profile can attach to
# it, so the kernel-isolation suite can run on a workstation.
#
# WHY THIS IS NEEDED
#
# AppArmor attaches profiles by executable path, and the profile that grants
# GIWRI's helper the capabilities it needs inside its own user namespace names
# `/usr/lib/giwri/giwri-sandbox-helper` exactly. A helper reached out of
# `target/debug` is a helper no profile can confine, so on a host with
# `kernel.apparmor_restrict_unprivileged_userns=1` — Ubuntu 24.04 and later —
# `unshare(CLONE_NEWUSER)` succeeds, AppArmor transitions the caller into the
# stock `unprivileged_userns` profile whose first rule is `audit deny
# capability`, and the write to `/proc/self/uid_map` fails with EPERM three
# steps later. Every sandbox conformance test then skips, and a regression in
# the helper's namespace setup reaches CI unmeasured. One did, on 2026-09-08.
#
# CI runners take the other route the profile's own comment names: they relax
# the sysctl, which is acceptable on an ephemeral host and wrong on a
# workstation. This script is the workstation route.
#
# WHAT IT COSTS YOU
#
# It grants a capability-bearing profile to a binary you built. The install is
# root-owned and non-user-writable afterwards, which is the same trust model
# the package has — but the bytes came from your working tree rather than from
# a signed archive, so run this only against a tree you would run anyway.
#
# `docs/packaging-and-host-integration.md` is the authority on the layout and
# on why the path is fixed.

cd "$(dirname "${BASH_SOURCE[0]}")/.."

packaged_helper=/usr/lib/giwri/giwri-sandbox-helper
profile_source=packaging/apparmor/giwri-sandbox-helper
profile_target=/etc/apparmor.d/giwri-sandbox-helper
profile_name=giwri-sandbox-helper

# Three jobs, and they are not the same job. The default puts the suite's own
# helper where a profile can attach, which is what lets the kernel-isolation
# criteria run. `--package` builds and installs the whole .deb from this tree,
# which gives a coherent engine and helper for running workflows — and, because
# a packaged helper is a release build while the suite compares against its own
# debug build, sends the suite back to skipping. `--restore` puts the archive's
# package back. Pick by what you are about to do.
mode=helper
profile=debug
case "${1:-}" in
    '') ;;
    --debug) ;;
    --release) profile=release ;;
    --package) mode=package ;;
    --restore) mode=restore ;;
    *)
        printf "install-dev-helper.sh: unrecognized argument '%s'\n" "$1" >&2
        printf "usage: install-dev-helper.sh [--debug|--release|--package|--restore]\n" >&2
        printf "  (default)   install this tree's test-built helper; the suite then runs\n" >&2
        printf "  --package   build and install the .deb from this tree; workflows then run\n" >&2
        printf "  --restore   reinstall the archive's giwri package\n" >&2
        exit 2
        ;;
esac

if [ "${mode}" = restore ]; then
    echo "Reinstalling the archive's giwri package (requires root)."
    sudo apt-get install --reinstall -y giwri
    echo
    echo "Restored. The packaged engine and its own helper are in step again, and"
    echo "the kernel-isolation suite will skip until this script is run without"
    echo "--restore."
    exit 0
fi

if [ "${mode}" = package ]; then
    for tool in cargo-deb cargo-about; do
        if ! command -v "${tool}" >/dev/null 2>&1; then
            printf "%s is required for --package. Install it with:\n" "${tool}" >&2
            printf "    cargo install %s --locked\n" "${tool}" >&2
            exit 2
        fi
    done
    # The attribution bundle is a packaged asset, and a stale one is a licence
    # obligation met with last week's answer. CI regenerates it in the packaging
    # job for the same reason.
    echo "Regenerating the third-party attribution bundle..."
    bash ./scripts/attributions.sh
    echo "Building the workspace in release..."
    cargo build --release --workspace
    echo "Packaging..."
    cargo deb -p giwri-cli --no-build
    package="$(ls -t target/debian/giwri_*.deb 2>/dev/null | head -1)"
    if [ -z "${package}" ]; then
        echo "cargo deb reported success but left no package under target/debian." >&2
        exit 1
    fi
    echo
    echo "Installing ${package} (requires root)."
    echo "This replaces the packaged engine as well as its helper, so both come from"
    echo "this tree and agree on the sandbox protocol."
    # A tree build is versioned by cargo-deb from Cargo.toml (0.1.0-1), which can
    # sort below a package installed from another build (0.1.0+git<sha>), and
    # apt refuses that as a downgrade under -y. Installing this tree's package is
    # the point of --package whatever the version order says.
    sudo apt-get install -y --allow-downgrades "./${package}"
    echo
    echo "Installed. Workflows run against a coherent packaged GIWRI."
    echo
    echo "The kernel-isolation suite will now skip: a packaged helper is a release"
    echo "build, and the suite compares against the helper it was built beside. Run"
    echo "this script with no argument to put the suite's own helper back."
    exit 0
fi

if [ "$(uname -s)" != Linux ]; then
    echo "The sandbox helper is Linux-only; there is nothing to install here." >&2
    exit 2
fi

# Built the way the suite builds it, which is not the same as building the bin
# on its own. `cargo test --test kernel_isolation` links the helper under the
# test target's feature unification — dev-dependencies participate — and
# produces a different binary from `cargo build --bin`. Measured on 2026-09-08:
# the two differ by about eleven kilobytes and by every hash. Installing the
# wrong one is silent: the suite compares bytes, finds a mismatch, and skips
# exactly as it would have with nothing installed at all.
#
# Built first either way, so a compile error costs no sudo prompt.
echo "Building the helper as the suite builds it (${profile})..."
if [ "${profile}" = release ]; then
    cargo test --release -p giwri-sandbox --test kernel_isolation --no-run
    built=target/release/giwri-sandbox-helper
else
    cargo test -p giwri-sandbox --test kernel_isolation --no-run
    built=target/debug/giwri-sandbox-helper
fi

# Root is needed to write under /usr and to reload a profile, and that cannot be
# designed away: a capability-granting profile attached to a path its user can
# write would be a privilege-escalation primitive rather than a sandbox. What
# can be avoided is asking for root when there is nothing to do — the helper
# changes far less often than the tree around it, so an unchanged binary and an
# unchanged profile mean this is already done.
helper_current=false
profile_current=false
if [ -e "${packaged_helper}" ] && cmp -s "${built}" "${packaged_helper}"; then
    helper_current=true
fi
if [ -e "${profile_target}" ] && cmp -s "${profile_source}" "${profile_target}"; then
    profile_current=true
fi

if [ "${helper_current}" = true ] && [ "${profile_current}" = true ]; then
    echo
    echo "${packaged_helper} is already this build's helper, and the profile beside"
    echo "it is current. Nothing to install, and no root needed."
    echo
    echo "    cargo test -p giwri-sandbox --test kernel_isolation"
    exit 0
fi

# A packaged installation is half-replaced by this, and the half that stays is
# the engine. The two handshake on a protocol version and a build fingerprint,
# so a development helper under an older packaged `giwri` is refused at the
# handshake rather than misunderstood — loud, but it does stop that install
# from starting a Waking until the package is reinstalled. Say so before taking
# root, not after.
if command -v dpkg-query >/dev/null 2>&1 &&
    dpkg-query -W -f='${Status}' giwri 2>/dev/null | grep -q "install ok installed"; then
    echo
    echo "NOTE: the giwri package is installed on this host, and $(command -v giwri || echo /usr/bin/giwri)"
    echo "      is its engine. Replacing the packaged helper with one built here means that"
    echo "      engine talks to this tree's helper; if the two disagree on the sandbox"
    echo "      protocol version, the packaged giwri will refuse to start a Waking until you"
    echo "      restore it:"
    echo
    echo "          sudo apt-get install --reinstall giwri"
    echo
    echo "      Workflows run from this tree are unaffected: engine and helper both come"
    echo "      from it."
fi

echo
if [ "${helper_current}" = true ]; then
    echo "The installed helper is current; the profile is not. Reloading it (requires root)."
elif [ "${profile_current}" = true ]; then
    echo "The profile is current; the installed helper is not."
fi
echo "Installing ${built} to ${packaged_helper} (requires root)."
echo "It will be owned by root and writable by nobody else, which is what makes"
echo "the profile's capability grant safe to attach to it."
sudo install -D -o root -g root -m 0755 "${built}" "${packaged_helper}"

# The profile is a dpkg conffile in a real installation. Reinstalling it here
# keeps a workstation's policy in step with the tree being tested, which is the
# whole point: a profile older than the helper it names can deny a capability
# the helper has since started needing, and the failure reads as a sandbox that
# does not work rather than as policy that is out of date.
echo "Installing and reloading the AppArmor profile..."
sudo install -D -o root -g root -m 0644 "${profile_source}" "${profile_target}"
sudo apparmor_parser -r -T -W "${profile_target}"

echo
if command -v aa-status >/dev/null 2>&1 && sudo aa-status --json 2>/dev/null | grep -q "\"${profile_name}\""; then
    echo "Loaded: the ${profile_name} profile is in the kernel's policy."
else
    # Not fatal: aa-status may be absent, and apparmor_parser already succeeded.
    echo "Note: could not confirm the profile through aa-status; apparmor_parser reported success." >&2
fi

echo
echo "Installed. ${packaged_helper} now carries the profile's grant."
echo
echo "This makes \`giwri awaken\` work against a real sandbox on this host: the"
echo "engine resolves the packaged path before the build layout, so a development"
echo "run now reaches a helper a profile can attach to."
echo
echo "It also makes the kernel-isolation suite run. That suite probes the installed"
echo "helper when it is byte-identical to the one it was built beside — identical"
echo "bytes being the same artifact, at a path a profile can attach to — and says"
echo "so when it is not."
echo
echo "    cargo test -p giwri-sandbox --test kernel_isolation"
echo
echo "Re-run this script whenever the helper changes; an installed copy older"
echo "than your tree is a stale artifact that will disagree with it."
