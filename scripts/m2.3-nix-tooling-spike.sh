#!/usr/bin/env bash
set -euo pipefail

# M2.3 N0 measured tooling probe. This is intentionally a probe, not provider
# implementation: it asks ordinary Nix tooling the exact questions GIWRI's
# adapter will later depend on and records only machine-readable/stdout facts.
#
# It is a manual tool, run by hand on a host that has Nix. No repository gate
# runs it, and none should: it needs a Nix installation, a network-reachable
# binary cache, and a locked flake fixture, none of which the ordinary gate
# has. Its output is evidence for the N0 spike document, transcribed there by
# whoever ran it; the first measured run (2026-09-02) is recorded in that
# document's "Measured evidence" section.
#
# Usage:
#   GIWRI_NIX_SPIKE_INSTALLABLE='path:/absolute/locked/flake#environment' \
#     bash scripts/m2.3-nix-tooling-spike.sh
#
# The installable must be a locked, pure flake output whose output is an
# executable environment (for example a Nix buildEnv) and therefore has a
# `bin/` directory. N0 deliberately does not accept `--impure`, `--file`,
# `--expr`, registry mutation flags, or arbitrary additional Nix arguments.

: "${GIWRI_NIX_SPIKE_INSTALLABLE:?set GIWRI_NIX_SPIKE_INSTALLABLE to a locked pure flake installable}"

case "$GIWRI_NIX_SPIKE_INSTALLABLE" in
  -*|*$'\n'*|*$'\r'*|*$'\t'*)
    echo "refusing unsafe/uncharacterized installable spelling" >&2
    exit 64
    ;;
esac

for tool in nix nix-store; do
  command -v "$tool" >/dev/null 2>&1 || {
    echo "required tool is unavailable: $tool" >&2
    exit 69
  }
done

printf 'nix-version=%s\n' "$(nix --version | tr '\n\r\t' '   ')"

# --no-link leaves no result symlink under the checkout this probe runs from.
# The adapter itself uses --out-link into engine-private storage, so a recorded
# realization keeps a garbage-collection root; this probe records nothing and
# has nothing to root, so it stays link-free.
# --no-write-lock-file means provider resolution cannot rewrite authored state.
# We deliberately do not pass --impure or any expression/file mode.
mapfile -t outputs < <(
  nix build \
    --no-link \
    --print-out-paths \
    --no-write-lock-file \
    -- "$GIWRI_NIX_SPIKE_INSTALLABLE"
)

if (( ${#outputs[@]} != 1 )); then
  printf 'M2.3 V1 requires one environment output; Nix reported %d\n' "${#outputs[@]}" >&2
  exit 65
fi
output=${outputs[0]}

case "$output" in
  /nix/store/*) ;;
  *)
    printf 'Nix reported a non-store output: %q\n' "$output" >&2
    exit 65
    ;;
esac

if [[ ! -d "$output/bin" ]]; then
  printf 'M2.3 V1 requires a provider-produced executable environment with bin/: %s\n' "$output" >&2
  exit 65
fi

# Ask Nix itself for the runtime closure. GIWRI must not reproduce reference
# traversal. Sort only for stable evidence presentation; set membership is the
# provider statement.
mapfile -t closure < <(nix-store --query --requisites "$output" | LC_ALL=C sort -u)
if (( ${#closure[@]} == 0 )); then
  echo "Nix reported an empty closure" >&2
  exit 65
fi
printf 'output=%s\n' "$output"
printf 'closure-count=%d\n' "${#closure[@]}"
printf 'closure-path=%s\n' "${closure[@]}"

# Every projected closure member must already be an immutable native store
# object. This probe checks ownership mode only as evidence; the actual
# read-only guarantee is a sandbox bind-remount property tested by giwri-sandbox.
for path in "${closure[@]}"; do
  case "$path" in
    /nix/store/*) ;;
    *)
      printf 'closure contains a non-store path: %q\n' "$path" >&2
      exit 65
      ;;
  esac
  [[ -e "$path" ]] || {
    printf 'closure member is not present after realization: %q\n' "$path" >&2
    exit 65
  }
done

# A second ordinary realization must converge to the same provider output.
mapfile -t replay_outputs < <(
  nix build \
    --no-link \
    --print-out-paths \
    --no-write-lock-file \
    -- "$GIWRI_NIX_SPIKE_INSTALLABLE"
)
[[ ${#replay_outputs[@]} -eq 1 && ${replay_outputs[0]} == "$output" ]] || {
  printf 'immediate replay disagreed: first=%q replay=%q\n' "$output" "${replay_outputs[*]-}" >&2
  exit 65
}
printf 'immediate-replay=converged\n'

# Binary substitution/build behavior and interrupted-build recovery require a
# fixture that is absent before the first realization. The caller may provide a
# second locked installable for that destructive-to-local-cache experiment.
if [[ -n "${GIWRI_NIX_SPIKE_COLD_INSTALLABLE:-}" ]]; then
  case "$GIWRI_NIX_SPIKE_COLD_INSTALLABLE" in
    -*|*$'\n'*|*$'\r'*|*$'\t'*)
      echo "refusing unsafe/uncharacterized cold installable spelling" >&2
      exit 64
      ;;
  esac
  printf 'cold-installable=%s\n' "$GIWRI_NIX_SPIKE_COLD_INSTALLABLE"
  printf '%s\n' 'cold/interruption characterization must be run on a disposable Nix store; this probe refuses to delete or invalidate shared store objects.'
fi
