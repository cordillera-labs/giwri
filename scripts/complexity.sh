#!/usr/bin/env bash
set -euo pipefail

# Report-only complexity metrics: cyclomatic and cognitive complexity per
# function, computed by rust-code-analysis across the crates. This is a
# measurement, not a gate — engineering-rules.md defers a complexity *threshold*
# until the distribution is known, and this is how the distribution is known.
# It always exits 0; it never fails a build.
#
# Usage:
#   scripts/complexity.sh            # ranked report to stdout
#   scripts/complexity.sh --json     # raw per-function records as JSON lines
#   TOP=40 scripts/complexity.sh     # show the top 40 rather than the default

cd "$(dirname "${BASH_SOURCE[0]}")/.."

if ! command -v rust-code-analysis-cli >/dev/null 2>&1; then
    echo "rust-code-analysis-cli is not installed; run: cargo install rust-code-analysis-cli" >&2
    exit 0
fi

out="$(mktemp -d)"
trap 'rm -rf "${out}"' EXIT

# One metrics tree per source file, as JSON, excluding generated and vendored.
rust-code-analysis-cli \
    --metrics \
    --output-format json \
    --output "${out}" \
    --paths crates \
    >/dev/null 2>&1 || true

TOP="${TOP:-25}" MODE="${1:-report}" python3 - "${out}" <<'PY'
import json, os, sys

root = sys.argv[1]
top = int(os.environ.get("TOP", "25"))
mode = os.environ.get("MODE", "report")

rows = []

def walk(space, path):
    # A "space" is a function/impl/module region with its own metrics.
    m = space.get("metrics", {})
    cyc = m.get("cyclomatic", {}).get("sum")
    cog = m.get("cognitive", {}).get("sum")
    kind = space.get("kind")
    name = space.get("name") or "<anon>"
    start = space.get("start_line")
    if kind in ("function", "method") and cyc is not None:
        rows.append({
            "file": path,
            "name": name,
            "line": start,
            "cyclomatic": cyc,
            "cognitive": cog if cog is not None else 0.0,
            "sloc": m.get("loc", {}).get("sloc"),
            "nargs": m.get("nargs", {}).get("total_functions"),
        })
    for child in space.get("spaces", []):
        walk(child, path)

for dirpath, _dirs, files in os.walk(root):
    for f in files:
        if not f.endswith(".json"):
            continue
        with open(os.path.join(dirpath, f)) as fh:
            try:
                data = json.load(fh)
            except json.JSONDecodeError:
                continue
        # The record names the original source path.
        src = data.get("name", "")
        # Strip everything up to and including the crates/ segment for brevity.
        idx = src.find("crates/")
        rel = src[idx:] if idx >= 0 else src
        walk(data, rel)

if not rows:
    print("no metrics were produced (is rust-code-analysis-cli working?)")
    sys.exit(0)

if mode == "--json":
    for r in rows:
        print(json.dumps(r))
    sys.exit(0)

n = len(rows)
def pct(key, thresh):
    return sum(1 for r in rows if (r[key] or 0) >= thresh)

print(f"Complexity report — {n} functions across the workspace (report-only, no gate)\n")
print("Distribution (functions at or above each level):")
print(f"  cyclomatic >= 10: {pct('cyclomatic',10):4d}   >= 15: {pct('cyclomatic',15):4d}   >= 20: {pct('cyclomatic',20):4d}   >= 30: {pct('cyclomatic',30):4d}")
print(f"  cognitive  >= 10: {pct('cognitive',10):4d}   >= 15: {pct('cognitive',15):4d}   >= 20: {pct('cognitive',20):4d}   >= 30: {pct('cognitive',30):4d}")

def show(key):
    ranked = sorted(rows, key=lambda r: (r[key] or 0), reverse=True)[:top]
    width = max((len(r["name"]) for r in ranked), default=4)
    print(f"\nTop {len(ranked)} by {key}:")
    print(f"  {'cyc':>4} {'cog':>4} {'sloc':>5}  {'function'.ljust(width)}  location")
    for r in ranked:
        cog = int(r['cognitive']) if r['cognitive'] is not None else 0
        print(f"  {int(r['cyclomatic']):>4} {cog:>4} {str(r['sloc'] or '?'):>5}  {r['name'].ljust(width)}  {r['file']}:{r['line']}")

show("cognitive")
show("cyclomatic")
PY
