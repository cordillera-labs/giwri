#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/.." && pwd)"
tmpdir="$(mktemp -d)"
trap 'rm -rf "$tmpdir"' EXIT
mkdir -p "$tmpdir/bin"
delete_log="$tmpdir/deleted"

cat > "$tmpdir/bin/gh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail

if [ "${1:-}" != "api" ]; then
  echo "unexpected gh command: $*" >&2
  exit 2
fi
shift

if [ "${1:-}" = "--paginate" ]; then
  endpoint="${2:-}"
  case "$endpoint" in
    "repos/${GITHUB_REPOSITORY}/actions/artifacts?per_page=100")
      # id, name, size, created_at, head_branch. Deliberately not pre-sorted.
      cat <<'ROWS'
1	giwri-deb-x86_64-unknown-linux-gnu	400	2026-09-10T00:00:00Z	feature/old
3	giwri-deb-x86_64-unknown-linux-gnu	500	2026-09-11T00:00:00Z	release/0.1.0
2	giwri-deb-x86_64-unknown-linux-gnu	450	2026-09-12T00:00:00Z	feature/new
4	giwri-tauri-screenshots-pr-101	100	2026-09-10T00:00:00Z	feature/open
5	giwri-tauri-screenshots-pr-101	120	2026-09-12T00:00:00Z	feature/open
6	giwri-tauri-screenshots-pr-102	130	2026-09-12T00:00:00Z	feature/closed
7	giwri-tauri-screenshots-pr-999	140	2026-09-12T00:00:00Z	mystery
8	armillary-stress-101-hardware	200	2026-09-10T00:00:00Z	feature/open
9	armillary-stress-101-hardware	220	2026-09-12T00:00:00Z	feature/open
10	armillary-stress-102-software	230	2026-09-12T00:00:00Z	feature/closed
11	armillary-stress-99999999991-hardware	240	2026-09-10T00:00:00Z	main
12	armillary-stress-99999999992-hardware	250	2026-09-12T00:00:00Z	main
13	unrelated-report	300	2026-09-12T00:00:00Z	main
ROWS
      ;;
    "repos/${GITHUB_REPOSITORY}/pulls?state=all&per_page=100")
      printf '101\topen\n102\tclosed\n'
      ;;
    *)
      echo "unexpected paginated endpoint: $endpoint" >&2
      exit 2
      ;;
  esac
  exit 0
fi

if [ "${1:-}" = "-X" ] && [ "${2:-}" = "DELETE" ]; then
  endpoint="${3:-}"
  printf '%s\n' "${endpoint##*/}" >> "${FAKE_GH_DELETE_LOG:?}"
  exit 0
fi

echo "unexpected gh api invocation: $*" >&2
exit 2
EOF
chmod +x "$tmpdir/bin/gh"

export PATH="$tmpdir/bin:$PATH"
export GITHUB_REPOSITORY="cordillera-labs/giwri"
export FAKE_GH_DELETE_LOG="$delete_log"

dry_output="$(bash "$repo_root/scripts/sweep-actions-artifacts.sh")"
[ ! -e "$delete_log" ] || [ ! -s "$delete_log" ]
printf '%s\n' "$dry_output" | grep -Fq 'Sweep mode: dry-run'
printf '%s\n' "$dry_output" | grep -Fq 'Delete:     6 artifact(s), 1300 bytes'
printf '%s\n' "$dry_output" | grep -Fq 'unresolved PR state; fail-safe preserve'

apply_output="$(bash "$repo_root/scripts/sweep-actions-artifacts.sh" --apply)"
printf '%s\n' "$apply_output" | grep -Fq 'Sweep mode: apply'
printf '%s\n' "$apply_output" | grep -Fq 'Failures:   0'

sort -n "$delete_log" > "$tmpdir/deleted.sorted"
cat > "$tmpdir/expected" <<'EOF'
1
4
6
8
10
11
EOF
diff -u "$tmpdir/expected" "$tmpdir/deleted.sorted"

echo "sweep-actions-artifacts: fixture policy passed"
