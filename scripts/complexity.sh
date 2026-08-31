#!/usr/bin/env bash
set -euo pipefail

# Report-only complexity metrics: modified and classic cyclomatic (from the
# in-repo tools/complexity, using syn) and cognitive complexity (from
# rust-code-analysis), per function, ranked. This is a measurement, not a gate —
# engineering-rules.md defers a complexity *threshold* until the distribution is
# known, and this is how the distribution is known. It always exits 0.
#
# Modified cyclomatic counts a whole `match` as one decision rather than one per
# arm, so a flat dispatch table is not charged as if it were deeply nested code.
# Cognitive complexity penalises nesting rather than counting branches. Both
# ignore the flat-dispatch distortion that makes classic cyclomatic a size proxy.
#
# Usage:
#   scripts/complexity.sh            # ranked report to stdout
#   scripts/complexity.sh --json     # merged per-function records as JSON lines
#   TOP=40 scripts/complexity.sh     # show the top 40 rather than the default

cd "$(dirname "${BASH_SOURCE[0]}")/.."

work="$(mktemp -d)"
trap 'rm -rf "${work}"' EXIT

# Modified + classic cyclomatic from the in-repo tool (always available).
# Quiet while it succeeds, and never quiet when it does not: a discarded build
# failure would leave this reporting on a stale binary, or on none, with the
# reason it could not be rebuilt thrown away.
if ! build_output="$(cargo build --release --manifest-path tools/complexity/Cargo.toml 2>&1)"; then
  echo "complexity: the report tool could not be built:" >&2
  echo "$build_output" >&2
  exit 1
fi
# The tool exits non-zero when it could not measure something (an unreadable or
# unparsable file, an unwalkable directory, a lost write) — its records are then
# an incomplete picture of the workspace. This report stays report-only and
# still exits 0, but it must not present a truncated dataset as a whole one, so
# the failure is surfaced as a visible warning rather than swallowed.
scan_warning=""
if ! ./tools/complexity/target/release/giwri-complexity crates \
    > "${work}/cyclo.jsonl" 2> "${work}/cyclo.err"; then
    cat "${work}/cyclo.err" >&2
    scan_warning="$(tail -n 1 "${work}/cyclo.err")"
    [ -n "${scan_warning}" ] || scan_warning="the complexity scan failed for an unreported reason"
fi

# Cognitive from rust-code-analysis, if it is installed. The report degrades
# gracefully to cyclomatic-only when it is not, rather than failing.
cog_dir=""
if command -v rust-code-analysis-cli >/dev/null 2>&1; then
    cog_dir="${work}/cog"
    mkdir -p "${cog_dir}"
    rust-code-analysis-cli --metrics --output-format json \
        --output "${cog_dir}" --paths crates >/dev/null 2>&1 || true
fi

CYCLO="${work}/cyclo.jsonl" COG_DIR="${cog_dir}" TOP="${TOP:-25}" MODE="${1:-report}" \
SCAN_WARNING="${scan_warning}" python3 - <<'PY'
import json, os, sys

top = int(os.environ.get("TOP", "25"))
mode = os.environ.get("MODE", "report")
cog_dir = os.environ.get("COG_DIR", "")

# Base records: modified + classic cyclomatic, keyed by (file, name, line).
rows = {}
with open(os.environ["CYCLO"]) as fh:
    for line in fh:
        line = line.strip()
        if not line:
            continue
        r = json.loads(line)
        r["cognitive"] = None
        rows[(r["file"], r["name"], r["line"])] = r

def anchor(src):
    idx = src.find("crates/")
    return src[idx:] if idx >= 0 else src

if cog_dir and os.path.isdir(cog_dir):
    def walk(space, path):
        m = space.get("metrics", {})
        if space.get("kind") in ("function", "method"):
            cog = m.get("cognitive", {}).get("sum")
            key = (path, space.get("name") or "<anon>", space.get("start_line"))
            if key in rows and cog is not None:
                rows[key]["cognitive"] = cog
        for child in space.get("spaces", []):
            walk(child, path)
    for dp, _d, files in os.walk(cog_dir):
        for f in files:
            if not f.endswith(".json"):
                continue
            try:
                data = json.load(open(os.path.join(dp, f)))
            except (json.JSONDecodeError, OSError):
                continue
            walk(data, anchor(data.get("name", "")))

records = list(rows.values())
if not records:
    print("no metrics were produced")
    sys.exit(0)

if mode == "--json":
    for r in records:
        print(json.dumps(r))
    sys.exit(0)

n = len(records)
def count_at(key, thresh):
    return sum(1 for r in records if (r.get(key) or 0) >= thresh)

have_cog = any(r["cognitive"] is not None for r in records)
print(f"Complexity report — {n} functions across the workspace (report-only, no gate)\n")
warning = os.environ.get("SCAN_WARNING", "")
if warning:
    print(f"WARNING: {warning}")
    print("WARNING: the numbers below are drawn from an incomplete scan.\n")
print("Distribution (functions at or above each level):")
print(f"  modified cyclomatic >= 10: {count_at('modified',10):4d}   >= 15: {count_at('modified',15):4d}   >= 20: {count_at('modified',20):4d}")
print(f"  classic  cyclomatic >= 10: {count_at('classic',10):4d}   >= 15: {count_at('classic',15):4d}   >= 20: {count_at('classic',20):4d}")
if have_cog:
    print(f"  cognitive           >= 10: {count_at('cognitive',10):4d}   >= 15: {count_at('cognitive',15):4d}   >= 20: {count_at('cognitive',20):4d}")

def show(key, label):
    ranked = sorted(records, key=lambda r: (r.get(key) or 0), reverse=True)[:top]
    width = max((len(r["name"]) for r in ranked), default=4)
    print(f"\nTop {len(ranked)} by {label}:")
    print(f"  {'mod':>4} {'cyc':>4} {'cog':>4} {'sloc':>5}  {'function'.ljust(width)}  location")
    for r in ranked:
        cog = "-" if r["cognitive"] is None else str(int(r["cognitive"]))
        print(f"  {r['modified']:>4} {r['classic']:>4} {cog:>4} {r['sloc']:>5}  {r['name'].ljust(width)}  {r['file']}:{r['line']}")

show("modified", "modified cyclomatic")
if have_cog:
    show("cognitive", "cognitive")
PY
