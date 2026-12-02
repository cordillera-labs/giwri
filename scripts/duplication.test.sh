#!/usr/bin/env bash
set -euo pipefail

# Witness tests for scripts/duplication-judge.py — the verdict stage of the
# duplication check. The judge is driven here with hand-written jscpd reports
# over a scratch source tree of synthetic .rs files, so every verdict, the
# ratchet's refusal, each classifier edge, and the clone-accepted marker
# obligation (untriaged / empty / stale) are exercised without running a scan.
# A repository-rule guard that silently stops recognizing its target is worse
# than no guard (docs/engineering-rules.md); these are that evidence.
#
# Two kinds of fixture, deliberately kept apart:
#
#   * HAND-AUTHORED reports over planted source. Whether a marker covers an
#     occurrence is a property of the planted source and the report's line
#     numbers alone, so it is testable without a scanner. Every coverage,
#     stability, verdict, and ratchet case below is of this kind.
#   * ONE REAL SCAN, near the end, with the pinned jscpd and the wrapper's own
#     flags. What the scanner does with a marker line — whether the
#     --ignore-pattern actually drops the marker token — is only knowable
#     against a real report, and a wrong pattern fails silently, so that
#     section asserts token counts. It is labelled as the scanner-upgrade
#     canary it is.

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "${script_dir}/.." && pwd)"
judge="${script_dir}/duplication-judge.py"
wrapper="${script_dir}/duplication.sh"
tmp_dir="$(mktemp -d)"
trap 'chmod -R u+rwX "${tmp_dir}" 2>/dev/null || true; rm -rf "${tmp_dir}"' EXIT

failures=0

fail() {
    printf 'duplication judge test failed: %s\n' "$1" >&2
    failures=$((failures + 1))
}

# A source file of `lines` lines whose body is production Rust — brace-less
# constants, which can carry no marker. A production clone reported over a
# filler file is therefore always untriaged; fixtures that need a covered
# clone plant items with `plant` instead.
filler() {
    local path="$1" lines="$2"
    mkdir -p "$(dirname "${path}")"
    python3 -c 'import sys; n=int(sys.argv[2]); open(sys.argv[1],"w").write("".join(f"pub const K{i}: usize = {i};\n" for i in range(n)))' "${path}" "${lines}"
}

# A fixture writer for Rust items with markers at named positions. A spec
# arrives on stdin, one directive per line, and every named position is
# written to `<path>.lines` as `label=line` (1-based) so a hand-authored report
# can name a span by item — "marker above X, occurrence starting at X's `)`"
# — instead of by a line number counted by hand.
#
#   doc N                 N `/// ...` lines
#   attr [TEXT]           `#[inline]`, or `#[TEXT]`
#   marker LABEL [TEXT]   `// clone-accepted: TEXT` (TEXT may be empty); LABEL=line
#   comment TEXT          `// TEXT`
#   blank                 an empty line
#   raw TEXT              TEXT verbatim
#   label LABEL           LABEL = the line the next directive writes first
#   consts N [PREFIX]     N brace-less `pub const PREFIXi: usize = i;`
#   fn NAME BODY [SIG]    a fn whose signature spans SIG lines (default 1) and
#                         whose body has BODY `let` lines; NAME.start, NAME.open
#                         (the `{` line), NAME.body (first body line), NAME.end
#   impl NAME BODY        `impl NAME { ... }` with BODY method lines; same labels
#   mod NAME BODY [test]  `mod NAME { ... }` with BODY const lines, gated when
#                         `test` is given (NAME.start is then the gate line)
#   open NAME TEXT        `TEXT {` — NAME.start, NAME.open
#   lines N [PREFIX]      N indented `let PREFIX_i = compute(i)?;` lines
#   close NAME            `}` — NAME.end
planter="${tmp_dir}/plant.py"
cat > "${planter}" <<'INNER'
import sys

out, labels = [], {}
pending = []

def emit(line, label=None):
    out.append(line)
    if label:
        labels[label] = len(out)
    for name in pending:
        labels[name] = len(out)
    pending.clear()

def body_lines(count, prefix):
    for i in range(1, count + 1):
        emit(f"    let {prefix}_{i} = compute(first, second, {i})?;")

for spec in sys.stdin:
    parts = spec.rstrip("\n").split(" ")
    directive, args = parts[0], parts[1:]
    if not directive:
        continue
    if directive == "doc":
        for i in range(1, int(args[0]) + 1):
            emit(f"/// Documentation line {i}.")
    elif directive == "attr":
        emit(f"#[{args[0] if args else 'inline'}]")
    elif directive == "marker":
        emit("// clone-accepted:" + (" " + " ".join(args[1:]) if args[1:] else ""), args[0])
    elif directive == "comment":
        emit("// " + " ".join(args))
    elif directive == "blank":
        emit("")
    elif directive == "raw":
        emit(" ".join(args))
    elif directive == "label":
        pending.append(args[0])
    elif directive == "consts":
        prefix = args[1] if len(args) > 1 else "K"
        for i in range(1, int(args[0]) + 1):
            emit(f"pub const {prefix}{i}: usize = {i};")
    elif directive == "fn":
        name, body = args[0], int(args[1])
        signature = int(args[2]) if len(args) > 2 else 1
        if signature == 1:
            emit(f"pub fn {name}() -> Result<(), Error> {{", f"{name}.start")
            labels[f"{name}.open"] = len(out)
        else:
            emit(f"pub fn {name}(", f"{name}.start")
            for i in range(1, signature - 1):
                emit(f"    parameter_{i}: usize,")
            emit(") -> Result<(), Error> {", f"{name}.open")
        pending.append(f"{name}.body")
        body_lines(body, name)
        emit("}", f"{name}.end")
    elif directive == "impl":
        name, body = args[0], int(args[1])
        emit(f"impl {name} {{", f"{name}.start")
        labels[f"{name}.open"] = len(out)
        pending.append(f"{name}.body")
        for i in range(1, body + 1):
            emit(f"    pub fn method_{i}(&self) -> usize {{ self.field + {i} }}")
        emit("}", f"{name}.end")
    elif directive == "mod":
        name, body = args[0], int(args[1])
        if len(args) > 2 and args[2] == "test":
            emit("#[cfg(test)]", f"{name}.start")
            emit(f"mod {name} {{", f"{name}.open")
        else:
            emit(f"mod {name} {{", f"{name}.start")
            labels[f"{name}.open"] = len(out)
        pending.append(f"{name}.body")
        for i in range(1, body + 1):
            emit(f"    pub const {name.upper()}_{i}: usize = {i};")
        emit("}", f"{name}.end")
    elif directive == "open":
        emit(" ".join(args[1:]) + " {", f"{args[0]}.start")
        labels[f"{args[0]}.open"] = len(out)
    elif directive == "lines":
        body_lines(int(args[0]), args[1] if len(args) > 1 else "value")
    elif directive == "close":
        emit("}", f"{args[0]}.end")
    else:
        raise SystemExit(f"plant: unknown directive {directive!r}")

with open(sys.argv[1], "w") as fh:
    fh.write("\n".join(out) + "\n")
with open(sys.argv[2], "w") as fh:
    fh.write("".join(f"{label}={line}\n" for label, line in labels.items()))
INNER

plant() {
    local path="$1"
    mkdir -p "$(dirname "${path}")"
    python3 "${planter}" "${path}" "${path}.lines"
}

# The 1-based line of a planted label: `at <path> <label>`.
at() {
    local line
    line="$(grep "^$2=" "$1.lines" | cut -d= -f2)"
    if [[ -z "${line}" ]]; then
        printf 'duplication judge test: no planted label %s in %s\n' "$2" "$1" >&2
        exit 2
    fi
    printf '%s' "${line}"
}

# A jscpd JSON report. Clone specs arrive on stdin, one per line:
#   <first name> <first start> <first end> <second name> <second start> <second end>
report_writer="${tmp_dir}/write-report.py"
cat > "${report_writer}" <<'INNER'
import json, os, sys

duplicates = []
for line in sys.stdin:
    parts = line.split()
    if not parts:
        continue
    a_name, a_start, a_end, b_name, b_start, b_end = parts
    duplicates.append({
        "format": "rust",
        "firstFile": {"name": a_name, "start": int(a_start), "end": int(a_end)},
        "secondFile": {"name": b_name, "start": int(b_start), "end": int(b_end)},
    })

duplicated = sum(d["firstFile"]["end"] - d["firstFile"]["start"] for d in duplicates)
report = {
    "duplicates": duplicates,
    "statistics": {
        "total": {
            "clones": len(duplicates),
            "duplicatedLines": duplicated,
            "lines": int(os.environ["TOTAL_LINES"]),
            "percentage": float(os.environ["TOTAL_PCT"]),
            "sources": 2,
        }
    },
}
with open(os.environ["REPORT_OUT"], "w") as fh:
    json.dump(report, fh)
INNER

write_report() {
    REPORT_OUT="$1" TOTAL_LINES="${2:-100000}" TOTAL_PCT="${3:-1.91}" \
        python3 "${report_writer}"
}

write_baseline() {
    printf '{"production_percentage": %s, "production_lines": %s, "production_denominator": 1, "test_lines": 0, "total_percentage": 1.0, "clones": 1, "recorded": "2026-09-01"}\n' \
        "$2" "${3:-20}" > "$1"
}

# Run the judge, capturing merged output and exit code into `out` and `status`.
run_judge() {
    local report="$1" baseline="$2" ceiling="$3" source_root="$4"
    shift 4
    set +e
    out="$(REPORT="${report}" BASELINE="${baseline}" CEILING="${ceiling}" \
        SOURCE_ROOT="${source_root}" python3 "${judge}" "$@" 2>&1)"
    status=$?
    set -e
}

# As run_judge, but also sets REPORT_ROOT — the directory a scan was actually
# invoked from, when it differs from SOURCE_ROOT.
run_judge_rooted() {
    local report="$1" baseline="$2" ceiling="$3" source_root="$4" report_root="$5"
    shift 5
    set +e
    out="$(REPORT="${report}" BASELINE="${baseline}" CEILING="${ceiling}" \
        SOURCE_ROOT="${source_root}" REPORT_ROOT="${report_root}" python3 "${judge}" "$@" 2>&1)"
    status=$?
    set -e
}

expect_status() {
    local want="$1" what="$2"
    if [[ "${status}" != "${want}" ]]; then
        fail "${what}: expected exit ${want}, got ${status}. Output:
${out}"
    fi
}

expect_output() {
    local needle="$1" what="$2"
    if [[ "${out}" != *"${needle}"* ]]; then
        fail "${what}: output did not carry '${needle}'. Output:
${out}"
    fi
}

expect_no_output() {
    local needle="$1" what="$2"
    if [[ "${out}" == *"${needle}"* ]]; then
        fail "${what}: output carried '${needle}' and must not. Output:
${out}"
    fi
}

# The three marker verdicts in one place, so every fixture asks the same way.
expect_untriaged() {
    local what="$1"
    expect_status 1 "${what}"
    expect_output 'untriaged' "${what} is reported as untriaged"
    expect_output 'clone-accepted' "${what} names the marker"
}

# ---------------------------------------------------------------------------
# A two-file production tree: 1000 + 1000 production lines, a 20-line clone,
# so the production percentage is exactly 1.0%. Both copies are marked: this
# tree exercises the aggregate ratchet, whose verdicts are only reachable
# once every production occurrence carries its reason.
# ---------------------------------------------------------------------------
simple="${tmp_dir}/simple"
for name in alpha beta; do
    plant "${simple}/${name}.rs" <<'SPEC'
marker m protocol boilerplate; one adapter per transport reads straighter
fn shared 19
consts 978
SPEC
done
simple_report="${tmp_dir}/simple-report.json"
printf 'alpha.rs 1 21 beta.rs 1 21\n' | write_report "${simple_report}" 100000 1.91

# No baseline: report the number, exit 0, say how a baseline gets recorded.
run_judge "${simple_report}" "${tmp_dir}/absent-baseline.json" 1.5 "${simple}"
expect_status 0 'no baseline'
expect_output 'no baseline' 'no baseline'
expect_output '--update' 'no baseline names the recording route'
expect_output '1.0%' 'no baseline reports the number'

# The ceiling binds whether or not a baseline exists.
run_judge "${simple_report}" "${tmp_dir}/absent-baseline.json" 0.5 "${simple}"
expect_status 1 'no baseline, over ceiling'
expect_output 'ceiling' 'no baseline, over ceiling'

# Steady: a delta inside the 0.05 noise floor is not a move.
steady_baseline="${tmp_dir}/steady.json"
write_baseline "${steady_baseline}" 1.0
run_judge "${simple_report}" "${steady_baseline}" 1.5 "${simple}"
expect_status 0 'steady'
expect_output 'steady' 'steady'

# The percentage rose with no absolute rise (the production denominator
# shrank), under the ceiling: exit 0 with a warning naming the largest pairs.
rose_baseline="${tmp_dir}/rose.json"
write_baseline "${rose_baseline}" 0.5
run_judge "${simple_report}" "${rose_baseline}" 1.5 "${simple}"
expect_status 0 'rose'
expect_output 'WARNING' 'rose warns'
expect_output 'alpha.rs' 'rose names the largest pairs'
expect_output 'beta.rs' 'rose names the largest pairs'

# Fell: exit 0, and ask for the better number to be locked in.
fell_baseline="${tmp_dir}/fell.json"
write_baseline "${fell_baseline}" 1.5
run_judge "${simple_report}" "${fell_baseline}" 1.5 "${simple}"
expect_status 0 'fell'
expect_output 'fell' 'fell'
expect_output '--update' 'fell suggests --update'

# Over the ceiling: exit 1, and point somewhere.
over_baseline="${tmp_dir}/over.json"
write_baseline "${over_baseline}" 0.4
run_judge "${simple_report}" "${over_baseline}" 0.5 "${simple}"
expect_status 1 'over ceiling'
expect_output 'alpha.rs' 'over ceiling names the largest pairs'

# The ceiling is judged unrounded: 188 duplicated lines over a 12500-line
# production denominator is 1.504%, which displays as 1.5% and must still fail
# a 1.5% ceiling.
edge="${tmp_dir}/edge"
filler "${edge}/alpha.rs" 6250
filler "${edge}/beta.rs" 6250
edge_report="${tmp_dir}/edge-report.json"
printf 'alpha.rs 1 189 beta.rs 1 189\n' | write_report "${edge_report}" 100000 2.0
run_judge "${edge_report}" "${tmp_dir}/absent-baseline.json" 1.5 "${edge}"
expect_status 1 'unrounded ceiling'
expect_output '1.5%' 'unrounded ceiling still displays the rounded number'

# --update records the state, and the round trip then reads as steady.
update_baseline="${tmp_dir}/update.json"
run_judge "${simple_report}" "${update_baseline}" 1.5 "${simple}" --update
expect_status 0 '--update'
if [[ ! -f "${update_baseline}" ]]; then
    fail '--update: no baseline was written'
else
    for field in production_percentage production_lines production_denominator \
        test_lines total_percentage clones recorded; do
        if ! grep -q "\"${field}\"" "${update_baseline}"; then
            fail "--update: the recorded baseline has no ${field}"
        fi
    done
    run_judge "${simple_report}" "${update_baseline}" 1.5 "${simple}"
    expect_status 0 '--update round trip'
    expect_output 'steady' '--update round trip reads as steady'
fi

# The percentage may fall only because production grew; absolute duplicated
# production lines are a second ratchet, and any rise of them fails however
# far under the ceiling, naming the largest pairs and the --update route.
absolute_baseline="${tmp_dir}/absolute.json"
write_baseline "${absolute_baseline}" 2.0 19
run_judge "${simple_report}" "${absolute_baseline}" 1.5 "${simple}"
expect_status 1 'absolute production rise under ceiling'
expect_output 'FAIL: absolute production duplicate lines rose 19 -> 20' 'absolute production rise fails'
expect_output 'alpha.rs' 'absolute production rise names the largest pairs'
expect_output '--update' 'absolute production rise names the recording route'
if [[ "${out}" == *"does not fail"* ]]; then
    fail "absolute production rise: still says it does not fail: ${out}"
fi

# The ratchet turns one way: --update refuses an over-ceiling number and leaves
# the recorded baseline exactly as it was.
refuse_baseline="${tmp_dir}/refuse.json"
write_baseline "${refuse_baseline}" 0.4
before="$(cat "${refuse_baseline}")"
run_judge "${simple_report}" "${refuse_baseline}" 0.5 "${simple}" --update
expect_status 1 '--update over ceiling'
expect_output 'NOT' '--update over ceiling says the baseline was left alone'
if [[ "$(cat "${refuse_baseline}")" != "${before}" ]]; then
    fail '--update over ceiling: the baseline was rewritten anyway'
fi

# ---------------------------------------------------------------------------
# Classification. One tree carrying every edge of the §1.2 classifier.
# ---------------------------------------------------------------------------
classify="${tmp_dir}/classify"
mkdir -p "${classify}"
gate='#[cfg(test)]'
linux_gate='#[cfg(all(test, target_os = "linux"))]'

{
    printf 'pub mod plain;\n'
    printf 'pub mod gated_helper;\n'
    printf 'pub mod linux_gated;\n'
    printf '%s\nmod fixture_one;\n' "${gate}"
    printf '%s\nmod fixture_two;\n' "${gate}"
} > "${classify}/lib.rs"

# A production file whose only test-gated item is its trailing `mod tests`.
{
    for i in $(seq 1 40); do printf 'pub const P%d: usize = %d;\n' "$i" "$i"; done
    printf '%s\nmod tests {\n' "${gate}"
    for i in $(seq 1 40); do printf '    const T%d: usize = %d;\n' "$i" "$i"; done
    printf '}\n'
} > "${classify}/plain.rs"

# A test-gated *item* early in the file must not reclassify the production
# code that follows it; only the `mod tests` gate opens the test extent.
{
    printf '%s\npub fn helper_for_tests() {}\n' "${gate}"
    for i in $(seq 1 40); do printf 'pub const Q%d: usize = %d;\n' "$i" "$i"; done
    printf '%s\nmod tests {\n' "${gate}"
    for i in $(seq 1 40); do printf '    const U%d: usize = %d;\n' "$i" "$i"; done
    printf '}\n'
} > "${classify}/gated_helper.rs"

# A gate whose predicate carries a bare `test` token among others still gates.
{
    for i in $(seq 1 40); do printf 'pub const R%d: usize = %d;\n' "$i" "$i"; done
    printf '%s\nmod tests {\n' "${linux_gate}"
    for i in $(seq 1 40); do printf '    const V%d: usize = %d;\n' "$i" "$i"; done
    printf '}\n'
} > "${classify}/linux_gated.rs"

# Whole files declared behind a parent test gate, with no attribute of their own.
for name in fixture_one fixture_two; do
    {
        for i in $(seq 1 60); do printf 'pub const F%d: usize = %d;\n' "$i" "$i"; done
    } > "${classify}/${name}.rs"
done

classify_report="${tmp_dir}/classify-report.json"

# Both sides past their files' `mod tests` gate → a test clone.
printf 'plain.rs 50 60 linux_gated.rs 50 60\n' | write_report "${classify_report}"
run_judge "${classify_report}" "${tmp_dir}/absent-baseline.json" 1.5 "${classify}"
expect_status 0 'classify: both sides in mod tests'
expect_output 'test 10 lines' 'classify: both sides in mod tests are test lines'
expect_output 'production 0.0% (0 lines)' 'classify: no production lines from a test clone'
expect_no_output 'untriaged' 'classify: a test-only record never requires a marker'
expect_output '0 production clone occurrences' 'classify: a test-only record is not an obliged occurrence'

# The production region after an early test-gated item is still production.
# (Flipped with the marker obligation: a production clone over brace-less
# constants can carry no marker, so the run is red and says so; the
# classification line it also asserts is printed first either way.)
printf 'gated_helper.rs 10 20 plain.rs 10 20\n' | write_report "${classify_report}"
run_judge "${classify_report}" "${tmp_dir}/absent-baseline.json" 100 "${classify}"
expect_untriaged 'classify: early test-gated item'
expect_output 'test 0 lines' 'classify: an early test-gated item does not reclassify what follows'

# A file declared behind a parent test gate is test code throughout.
printf 'fixture_one.rs 1 11 fixture_two.rs 1 11\n' | write_report "${classify_report}"
run_judge "${classify_report}" "${tmp_dir}/absent-baseline.json" 1.5 "${classify}"
expect_status 0 'classify: parent-gated files'
expect_output 'test 10 lines' 'classify: a parent-gated file is test code throughout'

# One production side makes the whole clone a production clone — and a mixed
# record obliges its test-gated side too (flipped: both sides untriaged).
printf 'plain.rs 50 60 gated_helper.rs 10 20\n' | write_report "${classify_report}"
run_judge "${classify_report}" "${tmp_dir}/absent-baseline.json" 100 "${classify}"
expect_untriaged 'classify: one production side'
expect_output 'test 0 lines' 'classify: one production side makes a production clone'
expect_output 'plain.rs:50-60 (test-gated)' 'classify: the test-gated side of a mixed record is obliged and named as test-gated'
expect_output 'gated_helper.rs:10-20' 'classify: the production side of a mixed record is obliged'

# A file the judge cannot read fails the run. Its lines cannot enter the
# production denominator and its regions cannot be classified, so every number
# the check would print is measured over a tree it did not see — and a guard
# that reports a smaller percentage because it could not look is worse than no
# guard at all.
sealed="${tmp_dir}/sealed"
filler "${sealed}/alpha.rs" 100
# chmod 000 is not an unreadability witness when CI runs as root: root can
# still open the file. A dangling .rs symlink is listed by os.walk as a source,
# but opening it fails regardless of the runner's effective UID.
ln -s "${sealed}/missing-target.rs" "${sealed}/sealed.rs"
sealed_report="${tmp_dir}/sealed-report.json"
printf 'alpha.rs 1 11 sealed.rs 1 11\n' | write_report "${sealed_report}"
run_judge "${sealed_report}" "${tmp_dir}/absent-baseline.json" 100 "${sealed}"
expect_status 1 'unreadable source'
expect_output 'could not be read' 'unreadable source says what it could not read'
expect_output 'sealed.rs' 'unreadable source names the file'

# A `cfg(not(test))` module is production, declared separately or inline: the
# item exists in production builds and vanishes under `cargo test`, which is the
# opposite of a test gate.
negated="${tmp_dir}/negated"
mkdir -p "${negated}"
{
    printf 'pub mod separate;\n'
    printf '#[cfg(not(test))]\nmod production_only;\n'
} > "${negated}/lib.rs"
{
    printf '#[cfg(not(test))]\nmod inline {\n'
    for i in $(seq 1 40); do printf '    pub const N%d: usize = %d;\n' "$i" "$i"; done
    printf '}\n'
} > "${negated}/separate.rs"
{
    for i in $(seq 1 40); do printf 'pub const M%d: usize = %d;\n' "$i" "$i"; done
} > "${negated}/production_only.rs"
negated_report="${tmp_dir}/negated-report.json"
printf 'production_only.rs 1 11 separate.rs 10 20\n' | write_report "${negated_report}"
run_judge "${negated_report}" "${tmp_dir}/absent-baseline.json" 100 "${negated}"
expect_untriaged 'classify: cfg(not(test))'
expect_output 'test 0 lines' 'classify: a cfg(not(test)) module is production on both sides'

# A test module *after* an unrelated gated item is still found: the scan carries
# on to the next gate rather than concluding the file has no test extent.
printf 'gated_helper.rs 50 60 plain.rs 50 60\n' | write_report "${classify_report}"
run_judge "${classify_report}" "${tmp_dir}/absent-baseline.json" 100 "${classify}"
expect_status 0 'classify: trailing test module after a gated item'
expect_output 'test 10 lines' 'classify: the trailing mod tests is test code'

# ---------------------------------------------------------------------------
# `cfg` predicates are evaluated, not searched for the word `test`. Only a
# predicate no production build can satisfy makes the code it gates test code.
# ---------------------------------------------------------------------------
mixed="${tmp_dir}/mixed"
mkdir -p "${mixed}"

# `any(test, feature = ...)` compiles in a feature build, so the module it gates
# is production code and the clone below is production duplication.
{
    printf '#[cfg(any(test, feature = "extra"))]\nmod either {\n'
    for i in $(seq 1 40); do printf '    pub const A%d: usize = %d;\n' "$i" "$i"; done
    printf '}\n'
} > "${mixed}/either.rs"

# `any(test, not(test))` is a tautology: true in every build there is.
{
    printf '#[cfg(any(test, not(test)))]\nmod always {\n'
    for i in $(seq 1 40); do printf '    pub const B%d: usize = %d;\n' "$i" "$i"; done
    printf '}\n'
} > "${mixed}/always.rs"

# `all(test, feature = ...)` cannot be reached without `test`, whatever the
# feature says, so this one really is test code.
{
    printf '#[cfg(all(test, feature = "extra"))]\nmod only_in_tests {\n'
    for i in $(seq 1 40); do printf '    const C%d: usize = %d;\n' "$i" "$i"; done
    printf '}\n'
} > "${mixed}/narrowed.rs"

# Nested: `all(not(any(not(test), feature = "x")), unix)` reduces to false
# without `test`, through two levels of negation.
{
    printf '#[cfg(all(not(any(not(test), feature = "x")), unix))]\nmod nested {\n'
    for i in $(seq 1 40); do printf '    const D%d: usize = %d;\n' "$i" "$i"; done
    printf '}\n'
} > "${mixed}/nested.rs"

mixed_report="${tmp_dir}/mixed-report.json"

printf 'either.rs 5 15 always.rs 5 15\n' | write_report "${mixed_report}"
run_judge "${mixed_report}" "${tmp_dir}/absent-baseline.json" 100 "${mixed}"
expect_untriaged 'classify: mixed predicates'
expect_output 'test 0 lines' 'classify: any(test, ...) with a production alternative is production'

printf 'narrowed.rs 5 15 nested.rs 5 15\n' | write_report "${mixed_report}"
run_judge "${mixed_report}" "${tmp_dir}/absent-baseline.json" 100 "${mixed}"
expect_status 0 'classify: provably test-only predicates'
expect_output 'test 10 lines' 'classify: all(test, ...) and its nested equivalent are test code'

# ---------------------------------------------------------------------------
# A test-gated inline module is test code for the length of its own braces, and
# no further: production items after it are still production.
# ---------------------------------------------------------------------------
scoped="${tmp_dir}/scoped"
mkdir -p "${scoped}"
{
    printf '#[cfg(test)]\nmod fixtures {\n'
    for i in $(seq 1 20); do printf '    pub const X%d: usize = %d;\n' "$i" "$i"; done
    printf '}\n'
    for i in $(seq 1 60); do printf 'pub const Y%d: usize = %d;\n' "$i" "$i"; done
} > "${scoped}/leading_fixtures.rs"
filler "${scoped}/other.rs" 100
scoped_report="${tmp_dir}/scoped-report.json"
printf 'leading_fixtures.rs 40 50 other.rs 40 50\n' | write_report "${scoped_report}"
run_judge "${scoped_report}" "${tmp_dir}/absent-baseline.json" 100 "${scoped}"
expect_untriaged 'classify: gated fixtures module'
expect_output 'test 0 lines' 'classify: production after a gated fixtures module is still production'

# ...and the module's own lines remain test code: a clone with both sides inside
# a gated fixtures module is test mass, exactly as `mod tests` always was.
{
    printf '#[cfg(test)]\nmod fixtures {\n'
    for i in $(seq 1 20); do printf '    pub const Z%d: usize = %d;\n' "$i" "$i"; done
    printf '}\n'
    for i in $(seq 1 60); do printf 'pub const W%d: usize = %d;\n' "$i" "$i"; done
} > "${scoped}/more_fixtures.rs"
printf 'leading_fixtures.rs 5 15 more_fixtures.rs 5 15\n' | write_report "${scoped_report}"
run_judge "${scoped_report}" "${tmp_dir}/absent-baseline.json" 100 "${scoped}"
expect_status 0 'classify: gated fixtures body'
expect_output 'test 10 lines' 'classify: a gated fixtures module is test code within its own braces'

# ---------------------------------------------------------------------------
# A baseline that is there and cannot be read is not the same answer as none.
# ---------------------------------------------------------------------------
legacy_baseline="${tmp_dir}/legacy.json"
printf '{"production_percentage": 1.0, "recorded": "2026-08-01"}\n' > "${legacy_baseline}"
run_judge "${simple_report}" "${legacy_baseline}" 1.5 "${simple}"
expect_status 1 'legacy baseline'
expect_output 'production_lines' 'legacy baseline names the missing field'
expect_output '--update' 'legacy baseline names the migration route'

# ...and --update is that route, so it still runs.
run_judge "${simple_report}" "${legacy_baseline}" 1.5 "${simple}" --update
expect_status 0 'legacy baseline, --update'
run_judge "${simple_report}" "${legacy_baseline}" 1.5 "${simple}"
expect_status 0 'legacy baseline, re-recorded'
expect_output 'steady' 'legacy baseline, re-recorded reads as steady'

corrupt_baseline="${tmp_dir}/corrupt.json"
printf 'not json at all\n' > "${corrupt_baseline}"
run_judge "${simple_report}" "${corrupt_baseline}" 1.5 "${simple}"
expect_status 1 'corrupt baseline'
expect_output 'could not be read' 'corrupt baseline says so'

# ---------------------------------------------------------------------------
# Report paths are contributor-controlled text and are rendered escaped.
# ---------------------------------------------------------------------------
hostile="${tmp_dir}/hostile"
filler "${hostile}/alpha.rs" 1000
filler "${hostile}/beta.rs" 1000
hostile_report="${tmp_dir}/hostile-report.json"
python3 - "${hostile_report}" <<'INNER'
import json, sys
name = "al\npha\u0007```.rs"
report = {
    "duplicates": [{
        "format": "rust",
        "firstFile": {"name": name, "start": 1, "end": 21},
        "secondFile": {"name": "beta.rs", "start": 1, "end": 21},
    }],
    "statistics": {"total": {"clones": 1, "duplicatedLines": 20, "lines": 100000,
                             "percentage": 1.91, "sources": 2}},
}
with open(sys.argv[1], "w") as fh:
    json.dump(report, fh)
INNER
run_judge "${hostile_report}" "${tmp_dir}/absent-baseline.json" 0.5 "${hostile}"
expect_status 1 'hostile path names'
expect_output '\n' 'a newline in a path is escaped rather than printed'
expect_output '\u0007' 'a control character in a path is escaped'
expect_output '\u0060\u0060\u0060' 'a fence delimiter in a path cannot close the fence'
# ---------------------------------------------------------------------------
# The two ratchets state their causes independently.
# ---------------------------------------------------------------------------
run_judge "${simple_report}" "${absolute_baseline}" 1.5 "${simple}"
expect_status 1 'absolute-only rise'
if [[ "${out}" == *"+-"* ]]; then
    fail "absolute-only rise: a percentage fall was printed as a rise: ${out}"
fi
if [[ "${out}" == *"production duplication rose"* ]]; then
    fail "absolute-only rise: the percentage fell and the warning said it rose: ${out}"
fi

# ---------------------------------------------------------------------------
# A baseline percentage that cannot be compared against is not a baseline.
# Python's JSON parser accepts NaN and Infinity, and every comparison against a
# NaN is false — so the ratchet would report "steady" whatever the number did.
# ---------------------------------------------------------------------------
for spelling in NaN Infinity -Infinity; do
    unusable_baseline="${tmp_dir}/unusable-${spelling}.json"
    printf '{"production_percentage": %s, "production_lines": 20}\n' "${spelling}" \
        > "${unusable_baseline}"
    run_judge "${simple_report}" "${unusable_baseline}" 1.5 "${simple}"
    expect_status 1 "unusable baseline ${spelling}"
    expect_output 'finite' "unusable baseline ${spelling} says why"
    expect_output '--update' "unusable baseline ${spelling} names the recording route"
    # ...and --update is the route out, as it is for every other unreadable one.
    run_judge "${simple_report}" "${unusable_baseline}" 1.5 "${simple}" --update
    expect_status 0 "unusable baseline ${spelling}, --update"
done

# A negative recorded percentage is refused on the same ground.
negative_baseline="${tmp_dir}/negative.json"
printf '{"production_percentage": -1.0, "production_lines": 20}\n' > "${negative_baseline}"
run_judge "${simple_report}" "${negative_baseline}" 1.5 "${simple}"
expect_status 1 'negative baseline'
expect_output 'negative' 'negative baseline says why'

# ---------------------------------------------------------------------------
# Nothing to judge beats judging stale data.
# ---------------------------------------------------------------------------
run_judge "${tmp_dir}/no-such-report.json" "${tmp_dir}/absent-baseline.json" 1.5 "${simple}"
expect_status 1 'missing report'
expect_output 'nothing to judge' 'missing report'

: > "${tmp_dir}/empty-report.json"
run_judge "${tmp_dir}/empty-report.json" "${tmp_dir}/absent-baseline.json" 1.5 "${simple}"
expect_status 1 'empty report'
expect_output 'nothing to judge' 'empty report'

# ---------------------------------------------------------------------------
# Lexical scanning: a `}` inside a string or comment must not close a test
# region early, a `{` inside one must not extend it, and a raw string's own
# braces are just text. Each fixture places the lexical trap inside a
# `#[cfg(test)]` module and clones lines from *after* the trap: the naive
# brace counter this replaces would misjudge the module's own extent, so a
# clone that is actually still (or no longer) inside the module would be
# misclassified.
# ---------------------------------------------------------------------------
lexical="${tmp_dir}/lexical"
mkdir -p "${lexical}"

# A `}` inside a string literal must not close the module early: if it did,
# the clone below (still genuinely inside the module) would read as
# production instead of test.
{
    printf '#[cfg(test)]\nmod fixtures {\n'
    printf '    const TRAP: &str = "}";\n'
    for i in $(seq 1 20); do printf '    pub const X%d: usize = %d;\n' "$i" "$i"; done
    printf '}\n'
    for i in $(seq 1 20); do printf 'pub const Y%d: usize = %d;\n' "$i" "$i"; done
} > "${lexical}/string_brace.rs"

# A `{` inside a line comment must not extend the module past its real close:
# if it did, the production clone below would read as test.
{
    printf '#[cfg(test)]\nmod fixtures {\n'
    printf '    // a stray brace in a comment: {\n'
    for i in $(seq 1 20); do printf '    pub const X%d: usize = %d;\n' "$i" "$i"; done
    printf '}\n'
    printf '// another stray brace outside any module: {\n'
    for i in $(seq 1 20); do printf 'pub const Y%d: usize = %d;\n' "$i" "$i"; done
} > "${lexical}/comment_brace.rs"

# A raw string's own braces are just text, on both sides of the module.
{
    printf '#[cfg(test)]\nmod fixtures {\n'
    printf '    const TRAP: &str = r"{ not real } { still not }";\n'
    for i in $(seq 1 20); do printf '    pub const X%d: usize = %d;\n' "$i" "$i"; done
    printf '}\n'
    for i in $(seq 1 20); do printf 'pub const Y%d: usize = %d;\n' "$i" "$i"; done
} > "${lexical}/raw_string_brace.rs"

lexical_report="${tmp_dir}/lexical-report.json"
for name in string_brace comment_brace raw_string_brace; do
    # Inside the module, past the trap line: still test code.
    printf '%s.rs 5 15 %s.rs 5 15\n' "${name}" "${name}" | write_report "${lexical_report}"
    run_judge "${lexical_report}" "${tmp_dir}/absent-baseline.json" 100 "${lexical}"
    expect_status 0 "lexical: ${name} inside the module"
    expect_output 'test 10 lines' "lexical: ${name} inside the module is still test code"

    # After the module's real close: production, not swallowed by a
    # comment-extended or string-shortened region.
    printf '%s.rs 27 37 %s.rs 27 37\n' "${name}" "${name}" | write_report "${lexical_report}"
    run_judge "${lexical_report}" "${tmp_dir}/absent-baseline.json" 100 "${lexical}"
    expect_untriaged "lexical: ${name} after the module"
    expect_output 'test 0 lines' "lexical: ${name} after the module is production"
done

# ---------------------------------------------------------------------------
# A `#[cfg(` attribute split across lines is tracked, not lost: the module (or
# separately-declared file) it gates is still recognized as test code.
# ---------------------------------------------------------------------------
multiline_cfg="${tmp_dir}/multiline_cfg"
mkdir -p "${multiline_cfg}"

# Multiline inline module gate.
{
    printf '#[cfg(\n    test\n)]\nmod fixtures {\n'
    for i in $(seq 1 20); do printf '    pub const X%d: usize = %d;\n' "$i" "$i"; done
    printf '}\n'
    for i in $(seq 1 20); do printf 'pub const Y%d: usize = %d;\n' "$i" "$i"; done
} > "${multiline_cfg}/inline.rs"

# Multiline separately-declared module gate.
{
    printf '#[cfg(\n    test\n)]\nmod fixture_mod;\n'
    for i in $(seq 1 20); do printf 'pub const Y%d: usize = %d;\n' "$i" "$i"; done
} > "${multiline_cfg}/declared.rs"
# `declared.rs` is not a `mod.rs`, so the child it declares lives in
# `declared/`, not beside it.
mkdir -p "${multiline_cfg}/declared"
for i in $(seq 1 30); do printf 'pub const F%d: usize = %d;\n' "$i" "$i"; done \
    > "${multiline_cfg}/declared/fixture_mod.rs"

multiline_cfg_report="${tmp_dir}/multiline-cfg-report.json"

printf 'inline.rs 6 16 inline.rs 6 16\n' | write_report "${multiline_cfg_report}"
run_judge "${multiline_cfg_report}" "${tmp_dir}/absent-baseline.json" 100 "${multiline_cfg}"
expect_status 0 'multiline cfg: inline module body is test code'
expect_output 'test 10 lines' 'multiline cfg: inline module body is test code'

printf 'inline.rs 27 37 inline.rs 27 37\n' | write_report "${multiline_cfg_report}"
run_judge "${multiline_cfg_report}" "${tmp_dir}/absent-baseline.json" 100 "${multiline_cfg}"
expect_untriaged 'multiline cfg: production after the inline module'
expect_output 'test 0 lines' 'multiline cfg: production after the inline module'

printf 'declared/fixture_mod.rs 1 11 declared/fixture_mod.rs 1 11\n' | write_report "${multiline_cfg_report}"
run_judge "${multiline_cfg_report}" "${tmp_dir}/absent-baseline.json" 100 "${multiline_cfg}"
expect_status 0 'multiline cfg: separately-declared module is test code throughout'
expect_output 'test 10 lines' 'multiline cfg: separately-declared module is test code throughout'

# ---------------------------------------------------------------------------
# Rust module paths: the children of a non-`mod.rs` file `foo.rs` live in
# `foo/`, never beside it. A test-gated `mod bar;` in `foo.rs` is
# `foo/bar.rs`; the sibling `bar.rs` that `lib.rs` declares stays production.
# ---------------------------------------------------------------------------
module_paths="${tmp_dir}/module-paths"
mkdir -p "${module_paths}/foo"
printf 'pub mod foo;\npub mod bar;\npub mod baz;\n' > "${module_paths}/lib.rs"
printf '#[cfg(test)]\nmod bar;\n#[cfg(test)]\nmod baz;\n' > "${module_paths}/foo.rs"
filler "${module_paths}/bar.rs" 40
filler "${module_paths}/baz.rs" 40
filler "${module_paths}/foo/bar.rs" 40
filler "${module_paths}/foo/baz.rs" 40
module_paths_report="${tmp_dir}/module-paths-report.json"
printf 'bar.rs 5 15 baz.rs 5 15\n' | write_report "${module_paths_report}"
run_judge "${module_paths_report}" "${tmp_dir}/absent-baseline.json" 100 "${module_paths}"
expect_untriaged 'module paths: a sibling of a non-mod.rs file is not its child'
expect_output 'test 0 lines' 'module paths: the siblings stay production'
printf 'foo/bar.rs 5 15 foo/baz.rs 5 15\n' | write_report "${module_paths_report}"
run_judge "${module_paths_report}" "${tmp_dir}/absent-baseline.json" 100 "${module_paths}"
expect_status 0 'module paths: the children of foo.rs are in foo/'
expect_output 'test 10 lines' 'module paths: the gated children of foo.rs are test code'

# ---------------------------------------------------------------------------
# Nested `#[cfg(test)]` modules must have their line spans merged before being
# subtracted from the production denominator, or the inner module's lines are
# subtracted twice — enough nesting relative to file size drives the
# denominator non-positive and makes the judge refuse to run at all.
# ---------------------------------------------------------------------------
nested="${tmp_dir}/nested"
mkdir -p "${nested}"
{
    printf '#[cfg(test)]\nmod outer {\n'
    for i in $(seq 1 10); do printf '    pub const O%d: usize = %d;\n' "$i" "$i"; done
    printf '    #[cfg(test)]\n    mod inner {\n'
    for i in $(seq 1 10); do printf '        pub const I%d: usize = %d;\n' "$i" "$i"; done
    printf '    }\n'
    printf '}\n'
    for i in $(seq 1 5); do printf 'pub const P%d: usize = %d;\n' "$i" "$i"; done
} > "${nested}/lib.rs"
# 26 lines of nested #[cfg(test)] module (outer, containing inner), then 5
# production lines: 31 lines total. Summing the outer and inner spans
# independently (26 + 13 = 39) would exceed the file's own 31 lines, driving
# the denominator negative; merged, the union is exactly the outer span (26),
# leaving the 5 production lines it should.
nested_report="${tmp_dir}/nested-report.json"

# A clone in the real production tail (lines 27-31, outside both nested
# spans) is production. This is also the denominator witness: merged, the 5
# production lines (31 total - 26 merged test lines) give a computable,
# positive percentage; summed independently, the spans would total 39 lines
# subtracted from a 31-line file and the judge would refuse to run at all.
printf 'lib.rs 28 30 lib.rs 28 30\n' | write_report "${nested_report}"
run_judge "${nested_report}" "${tmp_dir}/absent-baseline.json" 100 "${nested}"
expect_untriaged 'nested cfg(test): does not refuse to judge (the production tail is unmarked)'
if [[ "${out}" == *"no production lines"* ]]; then
    fail "nested cfg(test): denominator went non-positive from double-subtracted overlap: ${out}"
fi
expect_output 'production 40.0% (2 lines)' 'nested cfg(test): the production tail is measured against the merged 5-line denominator'

# A clone inside the inner module is still test code, and is not counted as
# production mass alongside it.
printf 'lib.rs 16 18 lib.rs 16 18\n' | write_report "${nested_report}"
run_judge "${nested_report}" "${tmp_dir}/absent-baseline.json" 100 "${nested}"
expect_status 0 'nested cfg(test): the inner module is still test code'
expect_output 'test 2 lines' 'nested cfg(test): the inner module is still test code'
expect_output 'production 0.0% (0 lines)' 'nested cfg(test): the inner module is not counted as production'

# ---------------------------------------------------------------------------
# jscpd names a clone's file relative to wherever it was actually invoked
# from, not necessarily SOURCE_ROOT: the real wrapper scans a `crates`-
# relative path from the repository root while SOURCE_ROOT is
# `${repo_root}/crates`, so a report name can arrive as `crates/foo.rs` while
# this tree's own keys are `foo.rs`. Without REPORT_ROOT telling the judge
# where the scan actually ran from, that lookup misses and a test-only clone
# is silently counted as production instead.
# ---------------------------------------------------------------------------
prefixed_root="${tmp_dir}/prefixed_root"
mkdir -p "${prefixed_root}/crates"
{
    printf '#[cfg(test)]\nmod fixtures {\n'
    for i in $(seq 1 20); do printf '    pub const X%d: usize = %d;\n' "$i" "$i"; done
    printf '}\n'
    for i in $(seq 1 40); do printf 'pub const Y%d: usize = %d;\n' "$i" "$i"; done
} > "${prefixed_root}/crates/fixtures_one.rs"
cp "${prefixed_root}/crates/fixtures_one.rs" "${prefixed_root}/crates/fixtures_two.rs"
prefixed_report="${tmp_dir}/prefixed-report.json"
printf 'crates/fixtures_one.rs 5 15 crates/fixtures_two.rs 5 15\n' | write_report "${prefixed_report}"

# REPORT_ROOT set to the actual invocation directory: names resolve, and the
# test-gated clone is correctly excluded from production.
run_judge_rooted "${prefixed_report}" "${tmp_dir}/absent-baseline.json" 100 \
    "${prefixed_root}/crates" "${prefixed_root}"
expect_status 0 'report-root: prefixed names resolve with REPORT_ROOT set'
expect_output 'test 10 lines' 'report-root: a prefixed test clone is recognized as test'
expect_output 'production 0.0% (0 lines)' 'report-root: a prefixed test clone is not counted as production'

# Without REPORT_ROOT (defaulting to SOURCE_ROOT), the same prefixed names do
# not resolve against the tree's un-prefixed keys, and the safe fallback for
# an unrecognized name is production — demonstrating why REPORT_ROOT has to be
# wired up in scripts/duplication.sh, not merely available.
run_judge "${prefixed_report}" "${tmp_dir}/absent-baseline.json" 100 "${prefixed_root}/crates"
expect_status 0 'report-root: prefixed names miss without REPORT_ROOT'
expect_output 'production' 'report-root: an unresolved name falls back to production'
# An unresolved name is production for the aggregate (the loud side) but is
# not obliged to carry a marker: no file the judge read could carry one.
expect_no_output 'untriaged' 'report-root: an unresolved name is not obliged'
if [[ "${out}" == *'test 10 lines'* ]]; then
    fail "report-root: prefixed names resolved without REPORT_ROOT being set: ${out}"
fi

# ---------------------------------------------------------------------------
# The ceiling must be a finite, non-negative number. Python's float() accepts
# "nan" and "inf" like any other numeric text; a NaN ceiling makes the
# over-ceiling comparison false for every measured percentage, and an
# infinite one has no practical bound either — both would silently turn the
# ceiling off in a run that otherwise looks like it enforced one.
# ---------------------------------------------------------------------------
for bad_ceiling in NaN Infinity -Infinity -1 -0.5; do
    run_judge "${simple_report}" "${tmp_dir}/absent-baseline.json" "${bad_ceiling}" "${simple}"
    expect_status 1 "ceiling ${bad_ceiling}"
    expect_output 'finite' "ceiling ${bad_ceiling} says why"
done

run_judge "${simple_report}" "${tmp_dir}/absent-baseline.json" 'not-a-number' "${simple}"
expect_status 1 'ceiling not a number'
expect_output 'is not a number' 'ceiling not a number says why'

# ===========================================================================
# The clone-accepted marker obligation. Every production clone occurrence must
# be covered by a marker's scope range (marker line through `scope_end` of the
# first `{` at or after it); coverage is span-intersects-range. Everything in
# this block is HAND-AUTHORED: the report's line numbers come from the planted
# labels, and no scanner runs.
# ===========================================================================

# Runs the judge over `tree` with a report of one record, spans given as
# `<file> <label-or-line> <label-or-line>` for each side, where a label is
# resolved against that file's planted positions and an optional `+N`/`-N`
# offset is applied. Ceiling 100, no baseline: only the triage can fail.
span() {
    local file="$1" spec="$2" base offset
    if [[ "${spec}" =~ ^[0-9]+$ ]]; then
        printf '%s' "${spec}"
    elif [[ "${spec}" =~ ^([A-Za-z_.0-9]+)([+-][0-9]+)?$ ]]; then
        base="$(at "${file}" "${BASH_REMATCH[1]}")"
        offset="${BASH_REMATCH[2]:-+0}"
        printf '%s' $(( base + offset ))
    else
        echo "span: unreadable spec '${spec}'" >&2
        return 1
    fi
}

# judge_one <tree> <a> <a_start> <a_end> <b> <b_start> <b_end> [extra lines...]
judge_one() {
    local tree="$1" a="$2" a_s="$3" a_e="$4" b="$5" b_s="$6" b_e="$7"
    shift 7
    local report="${tmp_dir}/one-report.json"
    {
        printf '%s %s %s %s %s %s\n' "${a}" "$(span "${tree}/${a}" "${a_s}")" \
            "$(span "${tree}/${a}" "${a_e}")" "${b}" "$(span "${tree}/${b}" "${b_s}")" \
            "$(span "${tree}/${b}" "${b_e}")"
        for extra in "$@"; do printf '%s\n' "${extra}"; done
    } | write_report "${report}"
    run_judge "${report}" "${tmp_dir}/absent-baseline.json" 100 "${tree}"
}

# ---------------------------------------------------------------------------
# Coverage.
# ---------------------------------------------------------------------------
cov="${tmp_dir}/coverage"

# Marker in the doc block above a fn; the occurrence starts at the fn's `)`
# line (the signature's last line), which is where a span begins when the
# last differing token was the fn name.
plant "${cov}/doc_block/doc_block.rs" <<'SPEC'
doc 2
marker m the parser arms mirror the wire order; a table would hide it
doc 1
attr
fn parse 12 4
consts 10
SPEC
plant "${cov}/doc_block/doc_block_twin.rs" <<'SPEC'
doc 2
marker m the parser arms mirror the wire order; a table would hide it
doc 1
attr
fn parse_twin 12 4
consts 10
SPEC
judge_one "${cov}/doc_block" doc_block.rs parse.open parse.end doc_block_twin.rs parse_twin.open parse_twin.end
expect_status 0 'coverage: marker in the doc block, occurrence from the `)` line'
expect_output '2 production clone occurrences, all marked' 'coverage: doc-block marker covers'

# Marker 28 lines above, inside a long doc block of the same item.
plant "${cov}/long_doc/long_doc.rs" <<'SPEC'
marker m a long-documented item; the reason names the body below
doc 28
fn documented 12
SPEC
plant "${cov}/long_doc/long_doc_twin.rs" <<'SPEC'
marker m a long-documented item; the reason names the body below
doc 28
fn documented_twin 12
SPEC
judge_one "${cov}/long_doc" long_doc.rs documented.open documented.end long_doc_twin.rs documented_twin.open documented_twin.end
expect_status 0 'coverage: marker 28 lines above inside the doc block'

# Two overlapping occurrences in one fn, one marker: both covered.
plant "${cov}/overlap/overlap.rs" <<'SPEC'
marker m three adjacent const fns; the arms are the same shape on purpose
fn wide 20
SPEC
plant "${cov}/overlap/overlap_other.rs" <<'SPEC'
marker m1 the same shape, seen from the other file
fn other_a 20
marker m2 the same shape, seen from the other file
fn other_b 20
SPEC
judge_one "${cov}/overlap" overlap.rs wide.body wide.body+17 overlap_other.rs other_a.body other_a.body+17 \
    "overlap.rs $(span "${cov}/overlap/overlap.rs" wide.body+5) $(span "${cov}/overlap/overlap.rs" wide.end) overlap_other.rs $(span "${cov}/overlap/overlap_other.rs" other_b.body+5) $(span "${cov}/overlap/overlap_other.rs" other_b.end)"
expect_status 0 'coverage: two overlapping occurrences in one fn, one marker'
expect_output '4 production clone occurrences, all marked' 'coverage: overlapping occurrences are both covered'

# Marker above item A, occurrence in item B: untriaged, and the marker stale.
plant "${cov}/wrong_item/wrong_item.rs" <<'SPEC'
marker m this reason is above the wrong item
fn item_a 5
fn item_b 12
SPEC
plant "${cov}/wrong_item/wrong_item_twin.rs" <<'SPEC'
marker m the twin is marked correctly
fn item_b_twin 12
SPEC
judge_one "${cov}/wrong_item" wrong_item.rs item_b.body item_b.end wrong_item_twin.rs item_b_twin.body item_b_twin.end
expect_untriaged 'coverage: marker above the wrong item'
expect_output 'wrong_item.rs:' 'coverage: the uncovered occurrence is named'
expect_output 'stale' 'coverage: the marker above the wrong item is stale'
expect_output "wrong_item.rs:$(at "${cov}/wrong_item/wrong_item.rs" m)" 'coverage: the stale marker is located'
expect_output 'wrong_item_twin.rs:' 'coverage: the other side is named'
expect_output '(marked)' 'coverage: the other side is reported as marked'

# Marker inside a body before an `if` block: an occurrence inside that block is
# covered; one after the block is not.
plant "${cov}/inner_block/inner_block.rs" <<'SPEC'
open outer pub fn outer() -> Result<(), Error>
lines 3 before
marker m the branch body mirrors the sibling's; a closure would obscure the early return
open branch     if condition
lines 12 inside
close branch
lines 12 after
close outer
SPEC
plant "${cov}/inner_block/inner_block_twin.rs" <<'SPEC'
marker m mirrors inner_block's branch
open outer pub fn outer_twin() -> Result<(), Error>
lines 3 before
open branch     if condition
lines 12 inside
close branch
lines 12 after
close outer
SPEC
judge_one "${cov}/inner_block" inner_block.rs branch.open branch.end inner_block_twin.rs branch.open branch.end
expect_status 0 'coverage: marker inside a body before an if block covers the block'
judge_one "${cov}/inner_block" inner_block.rs branch.end+1 outer.end inner_block_twin.rs branch.end+1 outer.end
expect_untriaged 'coverage: an occurrence after the block the marker heads'
expect_output 'stale' 'coverage: the marker heading the block is stale when nothing inside it is a clone'

# Marker above a brace-less const with no later scope in the file: stale.
plant "${cov}/braceless/braceless.rs" <<'SPEC'
marker m nothing with a brace follows this
consts 12
SPEC
plant "${cov}/braceless/braceless_twin.rs" <<'SPEC'
consts 12
SPEC
judge_one "${cov}/braceless" braceless.rs 2 12 braceless_twin.rs 1 11
expect_untriaged 'coverage: brace-less const with no later scope'
expect_output 'stale' 'coverage: a marker with no `{` after it is stale'
expect_output 'braceless.rs:1' 'coverage: the stale brace-less marker is located'

# Marker above a const followed by a fn: occurrences in that fn are covered
# (the range runs through the next brace scope's close).
plant "${cov}/const_then_fn/const_then_fn.rs" <<'SPEC'
marker m the fn below mirrors const_then_fn_twin
consts 3 C
fn after_consts 12
SPEC
plant "${cov}/const_then_fn/const_then_fn_twin.rs" <<'SPEC'
marker m the fn below mirrors const_then_fn
fn after_consts_twin 12
SPEC
judge_one "${cov}/const_then_fn" const_then_fn.rs after_consts.body after_consts.end const_then_fn_twin.rs after_consts_twin.body after_consts_twin.end
expect_status 0 'coverage: marker above a const followed by a fn'

# The capture.rs shape: a multi-line signature whose `{` is 11 lines down, the
# occurrence starting inside the signature.
plant "${cov}/long_signature/long_signature.rs" <<'SPEC'
marker m the Capture and Publish signatures are parallel by design
fn capture 12 11
SPEC
plant "${cov}/long_signature/long_signature_twin.rs" <<'SPEC'
marker m the Capture and Publish signatures are parallel by design
fn publish 12 11
SPEC
judge_one "${cov}/long_signature" long_signature.rs capture.start+3 capture.end long_signature_twin.rs publish.start+3 publish.end
expect_status 0 'coverage: multi-line signature whose brace is 11 lines down'

# Whole-line rounding: the occurrence's span starts one line ABOVE the marker.
plant "${cov}/rounded/rounded.rs" <<'SPEC'
consts 1 ABOVE
marker m the span starts on the line above this marker
fn rounded 12
SPEC
plant "${cov}/rounded/rounded_twin.rs" <<'SPEC'
consts 1 ABOVE
marker m the span starts on the line above this marker
fn rounded_twin 12
SPEC
judge_one "${cov}/rounded" rounded.rs m-1 rounded.end rounded_twin.rs m-1 rounded_twin.end
expect_status 0 'coverage: a span starting one line above the marker is covered by intersection'

# A marker in an ignored path is neither counted nor stale, and an occurrence
# the report names inside a judge-only IGNORE path (the wrapper passes the same
# list to the scanner, so the scan never reports one) is not obliged: no file
# the judge read could carry its marker.
ignored="${tmp_dir}/ignored"
plant "${ignored}/kept.rs" <<'SPEC'
marker m mirrors the conformance harness
fn kept 12
SPEC
plant "${ignored}/harness/conformance.rs" <<'SPEC'
marker m a marker in an ignored file, covering nothing
fn conformance 12
SPEC
ignored_report="${tmp_dir}/ignored-report.json"
printf 'kept.rs %s %s harness/conformance.rs %s %s\n' "$(at "${ignored}/kept.rs" kept.open)" \
    "$(at "${ignored}/kept.rs" kept.end)" "$(at "${ignored}/harness/conformance.rs" conformance.open)" \
    "$(at "${ignored}/harness/conformance.rs" conformance.end)" | write_report "${ignored_report}"
set +e
out="$(REPORT="${ignored_report}" BASELINE="${tmp_dir}/absent-baseline.json" CEILING=100 \
    SOURCE_ROOT="${ignored}" IGNORE='harness/*' python3 "${judge}" 2>&1)"
status=$?
set -e
expect_status 0 'ignored path: a marker in an ignored file is not stale'
expect_no_output 'stale' 'ignored path: a marker in an ignored file is not stale'
expect_output '1 production clone occurrence, all marked' 'ignored path: the ignored occurrence is not obliged; the kept one is'

# ---------------------------------------------------------------------------
# Stability: the owner's requirement, as fixtures. A marker is stable under a
# third copy, a partial third copy, an edit to a sibling, a move, a rename.
# ---------------------------------------------------------------------------
stable="${tmp_dir}/stable"
for name in first second; do
    plant "${stable}/${name}.rs" <<'SPEC'
consts 5 HEAD
marker m one adapter per transport reads straighter than a generic one
fn adapter 14
consts 5 TAIL
SPEC
done
plant "${stable}/third.rs" <<'SPEC'
consts 5 HEAD
fn adapter 14
consts 5 TAIL
SPEC
first_body="$(at "${stable}/first.rs" adapter.body)"
first_end="$(at "${stable}/first.rs" adapter.end)"
third_body="$(at "${stable}/third.rs" adapter.body)"
third_end="$(at "${stable}/third.rs" adapter.end)"

# Two marked copies plus an unmarked third (chained to the first, as jscpd
# emits N-1 records): only the third is untriaged.
judge_one "${stable}" first.rs adapter.body adapter.end second.rs adapter.body adapter.end \
    "first.rs ${first_body} ${first_end} third.rs ${third_body} ${third_end}"
expect_untriaged 'stability: unmarked third copy'
expect_output "third.rs:${third_body}-${third_end}" 'stability: the third copy is the untriaged one'
if [[ "${out}" == *"    "*"lines  first.rs"* || "${out}" == *"    "*"lines  second.rs"* ]]; then
    fail "stability: a marked copy was reported as untriaged beside the third: ${out}"
fi
expect_output '1 production clone occurrence has no clone-accepted marker' 'stability: exactly one untriaged occurrence'

# An unmarked PARTIAL third copy: only it is untriaged.
judge_one "${stable}" first.rs adapter.body adapter.end second.rs adapter.body adapter.end \
    "first.rs $(( first_body + 4 )) ${first_end} third.rs $(( third_body + 4 )) ${third_end}"
expect_untriaged 'stability: unmarked partial third copy'
expect_output "third.rs:$(( third_body + 4 ))-${third_end}" 'stability: the partial third copy is the untriaged one'
expect_output '1 production clone occurrence has no clone-accepted marker' 'stability: only the partial copy is untriaged'

# One copy edited so its span start moves within the item: the sibling's
# marker still covers the sibling.
judge_one "${stable}" first.rs adapter.body+6 adapter.end second.rs adapter.body+6 adapter.end
expect_status 0 'stability: a span start moved within the item is still covered'

# The item moved 30 lines with its marker: still covered.
moved="${tmp_dir}/stable-moved"
plant "${moved}/moved.rs" <<'SPEC'
consts 35 HEAD
marker m one adapter per transport reads straighter than a generic one
fn adapter 14
SPEC
cp "${stable}/second.rs" "${stable}/second.rs.lines" "${moved}/"
judge_one "${moved}" moved.rs adapter.body adapter.end second.rs adapter.body adapter.end
expect_status 0 'stability: an item moved 30 lines with its marker'

# The file renamed: still covered.
renamed="${tmp_dir}/stable-renamed"
mkdir -p "${renamed}"
cp "${stable}/first.rs" "${renamed}/renamed.rs"
cp "${stable}/first.rs.lines" "${renamed}/renamed.rs.lines"
cp "${stable}/second.rs" "${stable}/second.rs.lines" "${renamed}/"
judge_one "${renamed}" renamed.rs adapter.body adapter.end second.rs adapter.body adapter.end
expect_status 0 'stability: a renamed file'

# ---------------------------------------------------------------------------
# Verdict `untriaged`: the text, in the order the plan gives it.
# ---------------------------------------------------------------------------
unmarked="${tmp_dir}/unmarked"
plant "${unmarked}/left.rs" <<'SPEC'
fn left 14
SPEC
plant "${unmarked}/right.rs" <<'SPEC'
marker m mirrors left; kept literal so each transport reads on its own
fn right 14
SPEC
judge_one "${unmarked}" left.rs left.open left.end right.rs right.open right.end
expect_untriaged 'untriaged: one unmarked production clone'
expect_output "left.rs:$(at "${unmarked}/left.rs" left.open)-$(at "${unmarked}/left.rs" left.end)" 'untriaged: the occurrence is named file:start-end'
expect_output "clone of right.rs:$(at "${unmarked}/right.rs" right.open)-$(at "${unmarked}/right.rs" right.end) (marked)" 'untriaged: the other side is named and its coverage stated'
expect_output 'pub fn left() -> Result<(), Error> {' 'untriaged: the first code line of the span is shown'
expect_output 'A clone is not a defect' 'untriaged: the tone paragraph'
expect_output 'extract the shared part' 'untriaged: the extraction move'
expect_output '// clone-accepted: <why this copy is the better design>' 'untriaged: the marker move'
expect_output 'ignore' 'untriaged: the ignore-path move'
expect_output 'A reason is required' 'untriaged: a reason is required'
expect_output 'FAIL: 1 production clone occurrence has no clone-accepted marker' 'untriaged: the headline'

# ---------------------------------------------------------------------------
# Verdict `empty`: a marker with no reason is reported and covers nothing.
# `///`, `//!`, a trailing marker, and a `"// clone-accepted:"` on one line
# inside a string are not markers at all.
# ---------------------------------------------------------------------------
empty="${tmp_dir}/empty"
plant "${empty}/bare.rs" <<'SPEC'
marker m
fn bare 14
SPEC
plant "${empty}/bare_twin.rs" <<'SPEC'
marker m the twin's reason
fn bare_twin 14
SPEC
judge_one "${empty}" bare.rs bare.open bare.end bare_twin.rs bare_twin.open bare_twin.end
expect_untriaged 'empty: a marker with no reason covers nothing'
expect_output 'empty' 'empty: the marker is reported as empty'
expect_output "bare.rs:$(at "${empty}/bare.rs" m)" 'empty: the empty marker is located'
expect_output 'FAIL: 1 production clone occurrence has no clone-accepted marker; 1 marker is empty' 'empty: the headline counts both'

not_markers="${tmp_dir}/not-markers"
plant "${not_markers}/doc.rs" <<'SPEC'
raw /// clone-accepted: documentation is not a marker
fn doc_fn 14
SPEC
plant "${not_markers}/inner.rs" <<'SPEC'
raw //! clone-accepted: an inner doc line is not a marker
fn inner_fn 14
SPEC
plant "${not_markers}/trailing.rs" <<'SPEC'
raw pub const TRAILING: usize = 1; // clone-accepted: a trailing marker is not one
fn trailing_fn 14
SPEC
plant "${not_markers}/quoted.rs" <<'SPEC'
raw pub const QUOTED: &str = "// clone-accepted: inside a string on one line";
fn quoted_fn 14
SPEC
plant "${not_markers}/marked.rs" <<'SPEC'
marker m the one real marker in this tree
fn marked_fn 14
SPEC
for name in doc inner trailing quoted; do
    judge_one "${not_markers}" "${name}.rs" "${name}_fn.open" "${name}_fn.end" marked.rs marked_fn.open marked_fn.end
    expect_untriaged "not a marker: ${name}"
    expect_output "${name}.rs:" "not a marker: ${name} leaves its occurrence untriaged"
    expect_no_output 'stale' "not a marker: ${name} is not read as a marker at all"
    expect_no_output 'empty' "not a marker: ${name} is not read as an empty marker"
done

# ---------------------------------------------------------------------------
# Verdict `stale`: a marker covering no occurrence fails with its location and
# text. A marker covering only a test-only record's occurrence is neither
# stale nor required.
# ---------------------------------------------------------------------------
stale="${tmp_dir}/stale"
plant "${stale}/orphan.rs" <<'SPEC'
marker m mirrors capture's arm order
fn orphan 14
SPEC
plant "${stale}/clean_a.rs" <<'SPEC'
marker m the one live clone
fn clean_a 14
SPEC
plant "${stale}/clean_b.rs" <<'SPEC'
marker m the one live clone
fn clean_b 14
SPEC
judge_one "${stale}" clean_a.rs clean_a.open clean_a.end clean_b.rs clean_b.open clean_b.end
expect_status 1 'stale: a marker covering no occurrence'
expect_output 'stale' 'stale: reported as stale'
expect_output "orphan.rs:$(at "${stale}/orphan.rs" m)" 'stale: located'
expect_output "// clone-accepted: mirrors capture's arm order" 'stale: the marker text is printed'
expect_output 'remove the marker' 'stale: the fix is named'
expect_output 'FAIL: 1 marker is stale' 'stale: the headline'
expect_no_output 'untriaged' 'stale: nothing is untriaged in this tree'

test_only="${tmp_dir}/test-only"
plant "${test_only}/gated.rs" <<'SPEC'
consts 3
marker m a marker on test code, covering a test-only record
mod tests 14 test
SPEC
plant "${test_only}/gated_twin.rs" <<'SPEC'
consts 3
mod tests 14 test
SPEC
judge_one "${test_only}" gated.rs tests.body tests.end gated_twin.rs tests.body tests.end
expect_status 0 'test-only: a marker covering a test-only record is not stale'
expect_no_output 'stale' 'test-only: a marker covering a test-only record is not stale'
expect_output '0 production clone occurrences' 'test-only: a test-only record is never obliged'

# ---------------------------------------------------------------------------
# A mixed record obliges its test-gated side; unmarked, that side is untriaged
# and named as test-gated. Marked in the `mirrors ...` shape, it is covered.
# ---------------------------------------------------------------------------
mixed_marker="${tmp_dir}/mixed-marker"
plant "${mixed_marker}/production.rs" <<'SPEC'
marker m the fixture mirrors this; see production.rs
fn production_shape 14
SPEC
plant "${mixed_marker}/with_fixture.rs" <<'SPEC'
consts 3
open tests #[cfg(test)]
raw mod tests {
fn fixture_shape 14
close tests
SPEC
judge_one "${mixed_marker}" production.rs production_shape.open production_shape.end with_fixture.rs fixture_shape.open fixture_shape.end
expect_untriaged 'mixed: the unmarked test-gated side'
expect_output "with_fixture.rs:$(at "${mixed_marker}/with_fixture.rs" fixture_shape.open)-$(at "${mixed_marker}/with_fixture.rs" fixture_shape.end) (test-gated)" 'mixed: the test-gated side is named as such'
expect_output '(marked)' 'mixed: the production side is marked'
plant "${mixed_marker}/with_fixture.rs" <<'SPEC'
consts 3
open tests #[cfg(test)]
raw mod tests {
marker m mirrors production.rs::production_shape; the fixture must read as the production shape it exercises
fn fixture_shape 14
close tests
SPEC
judge_one "${mixed_marker}" production.rs production_shape.open production_shape.end with_fixture.rs fixture_shape.open fixture_shape.end
expect_status 0 'mixed: the marked test-gated side is covered'
expect_output '2 production clone occurrences, all marked' 'mixed: both sides counted'

# ---------------------------------------------------------------------------
# Covered: a fully marked tree passes with the one summary line and no
# per-occurrence output.
# ---------------------------------------------------------------------------
run_judge "${simple_report}" "${tmp_dir}/absent-baseline.json" 1.5 "${simple}"
expect_status 0 'covered: a fully marked tree passes'
expect_output '2 production clone occurrences, all marked' 'covered: the one summary line'
expect_no_output 'untriaged' 'covered: no per-occurrence output'
expect_no_output 'alpha.rs:' 'covered: no per-occurrence output'
expect_no_output 'A clone is not a defect' 'covered: no triage instructions'

# ---------------------------------------------------------------------------
# Precedence and --update. The ceiling still fails first and still refuses
# --update; --update also refuses while any untriaged/empty/stale finding is
# present, and re-records the aggregates when none is.
# ---------------------------------------------------------------------------
judge_one "${unmarked}" left.rs left.open left.end right.rs right.open right.end
untriaged_report="${tmp_dir}/one-report.json"
run_judge "${untriaged_report}" "${tmp_dir}/absent-baseline.json" 0.5 "${unmarked}"
expect_status 1 'precedence: over ceiling and untriaged'
expect_output 'over the 0.5% ceiling' 'precedence: the ceiling failure is still printed'
expect_output 'untriaged' 'precedence: the untriaged finding is still printed'

refuse_triage="${tmp_dir}/refuse-triage.json"
run_judge "${untriaged_report}" "${refuse_triage}" 100 "${unmarked}" --update
expect_status 1 '--update: refused while an occurrence is untriaged'
expect_output 'NOT re-recorded' '--update: says the baseline was left alone'
expect_output 'untriaged' '--update: names the finding that refused it'
if [[ -f "${refuse_triage}" ]]; then
    fail '--update: a baseline was written over an undecided clone'
fi
judge_one "${stale}" clean_a.rs clean_a.open clean_a.end clean_b.rs clean_b.open clean_b.end
run_judge "${tmp_dir}/one-report.json" "${refuse_triage}" 100 "${stale}" --update
expect_status 1 '--update: refused while a marker is stale'
if [[ -f "${refuse_triage}" ]]; then
    fail '--update: a baseline was written over a stale marker'
fi
judge_one "${empty}" bare.rs bare.open bare.end bare_twin.rs bare_twin.open bare_twin.end
run_judge "${tmp_dir}/one-report.json" "${refuse_triage}" 100 "${empty}" --update
expect_status 1 '--update: refused while a marker is empty'
if [[ -f "${refuse_triage}" ]]; then
    fail '--update: a baseline was written over an empty marker'
fi
run_judge "${untriaged_report}" "${refuse_triage}" 0.5 "${unmarked}" --update
expect_status 1 '--update: over ceiling and untriaged'
expect_output 'ceiling' '--update: the ceiling refusal takes precedence'

# ---------------------------------------------------------------------------
# Concurrent branches. Two trees each marking a disjoint clone merge by
# copying, no shared file touched. The coupled case: branch A extracted copy 1
# and deleted copy 2's now-stale marker; branch B kept copy 2 — the merge has
# copy 2 unmarked beside the extracted shape, and that is untriaged and named.
# ---------------------------------------------------------------------------
branch_a="${tmp_dir}/branch-a"
branch_b="${tmp_dir}/branch-b"
merged="${tmp_dir}/merged"
for side in one two; do
    plant "${branch_a}/a_${side}.rs" <<'SPEC'
marker m branch A's clone, decided on branch A
fn a_shape 14
SPEC
    plant "${branch_b}/b_${side}.rs" <<'SPEC'
marker m branch B's clone, decided on branch B
fn b_shape 14
SPEC
done
mkdir -p "${merged}"
cp "${branch_a}"/* "${branch_b}"/* "${merged}/"
judge_one "${merged}" a_one.rs a_shape.open a_shape.end a_two.rs a_shape.open a_shape.end \
    "b_one.rs $(at "${merged}/b_one.rs" b_shape.open) $(at "${merged}/b_one.rs" b_shape.end) b_two.rs $(at "${merged}/b_two.rs" b_shape.open) $(at "${merged}/b_two.rs" b_shape.end)"
expect_status 0 'concurrent: two branches marking disjoint clones merge clean'
expect_output '4 production clone occurrences, all marked' 'concurrent: every occurrence covered after the merge'

coupled="${tmp_dir}/coupled"
plant "${coupled}/shared.rs" <<'SPEC'
fn extracted 14
SPEC
plant "${coupled}/copy_two.rs" <<'SPEC'
fn copy_two 14
SPEC
judge_one "${coupled}" shared.rs extracted.open extracted.end copy_two.rs copy_two.open copy_two.end
expect_untriaged 'concurrent: the coupled case leaves copy 2 untriaged'
expect_output "copy_two.rs:$(at "${coupled}/copy_two.rs" copy_two.open)-$(at "${coupled}/copy_two.rs" copy_two.end)" 'concurrent: copy 2 is named'

# ===========================================================================
# THE ONE REAL SCAN. Pinned jscpd, the wrapper's own flags from
# scripts/lib/duplication-scan.sh, --ignore-pattern included. Everything here
# is only meaningful against a real report; a wrong pattern fails SILENTLY
# (the scan runs with the marker tokens in), so the assertions are on TOKEN
# COUNTS, not on the presence of a record. This section is the scanner-
# upgrade canary: a jscpd whose --ignore-pattern semantics move breaks it.
# ===========================================================================
# shellcheck source=lib/duplication-scan.sh
source "${script_dir}/lib/duplication-scan.sh"
jscpd="$(giwri_jscpd_ensure "${repo_root}")"
pattern="$(giwri_clone_marker_pattern "${repo_root}")"

# scan_records <tree> <pattern-or-empty> → one line per record:
#   <first>:<start>-<end> <second>:<start>-<end> <lines> <tokens>
scan_records() {
    local tree="$1" ignore_pattern="$2" out_dir
    out_dir="$(mktemp -d -p "${tmp_dir}")"
    giwri_jscpd_scan "${jscpd}" "${tree}" "${out_dir}" "${ignore_pattern}" >/dev/null 2>&1 || true
    python3 - "${out_dir}/jscpd-report.json" <<'INNER'
import json, os, sys
report = json.load(open(sys.argv[1]))
for clone in report["duplicates"]:
    first, second = clone["firstFile"], clone["secondFile"]
    print(f"{os.path.basename(first['name'])}:{first['start']}-{first['end']} "
          f"{os.path.basename(second['name'])}:{second['start']}-{second['end']} "
          f"{clone['lines']} {clone['tokens']}")
INNER
}

# A twelve-line fn between per-file-unique head and tail comments, in four
# spellings: no marker, an identical marker line above the fn, a `///` line
# carrying the token, and the token trailing a code line.
real="${tmp_dir}/real"
real_fn() {
    local tree="$1" side="$2" above="$3" trailing="$4"
    {
        printf '// unique head %s 77%s\n' "${side}" "${side}"
        [[ -n "${above}" ]] && printf '%s\n' "${above}"
        printf 'pub fn shared() {\n'
        for i in $(seq 1 12); do
            if [[ "${i}" == 1 && -n "${trailing}" ]]; then
                printf '    let value_%d = compute(first, second, %d)?; %s\n' "${i}" "${i}" "${trailing}"
            else
                printf '    let value_%d = compute(first, second, %d)?;\n' "${i}" "${i}"
            fi
        done
        printf '}\n// unique tail %s 88%s\n' "${side}" "${side}"
    } > "${tree}/${side}.rs"
}
for tree in none marked doc trailing; do mkdir -p "${real}/${tree}"; done
for side in a b; do
    real_fn "${real}/none" "${side}" '' ''
    real_fn "${real}/marked" "${side}" '// clone-accepted: protocol boilerplate reads straighter per transport' ''
    real_fn "${real}/doc" "${side}" '/// clone-accepted: documentation, not a marker' ''
    real_fn "${real}/trailing" "${side}" '' '// clone-accepted: trailing, not a marker'
done

none_plain="$(scan_records "${real}/none" '')"
marked_plain="$(scan_records "${real}/marked" '')"
marked_ip="$(scan_records "${real}/marked" "${pattern}")"
none_tokens="${none_plain##* }"
marked_plain_tokens="${marked_plain##* }"
marked_ip_tokens="${marked_ip##* }"

# The unmarked tree is the reference geometry. Without the pattern an
# adjacent identical marker is one more matched token (mild mode matches
# comment lines, one token each) and one more line; with it the marker token
# is dropped and the record starts below the marker: geometry identical to the
# unmarked tree.
if [[ "$(wc -l <<< "${none_plain}")" != 1 || "$(wc -l <<< "${marked_ip}")" != 1 ]]; then
    fail "real scan: expected one record in the unmarked and the marked tree. none: ${none_plain}; marked: ${marked_ip}"
fi
if (( marked_plain_tokens != none_tokens + 1 )); then
    fail "real scan: without the pattern an identical marker should add exactly one token (${none_tokens} -> ${marked_plain_tokens}): ${marked_plain}"
fi
if (( marked_ip_tokens != none_tokens )); then
    fail "real scan: with the pattern the marker token must be dropped (${none_tokens} expected, got ${marked_ip_tokens}): ${marked_ip}"
fi
none_geometry="$(cut -d' ' -f3 <<< "${none_plain}")"
marked_geometry="$(cut -d' ' -f3 <<< "${marked_ip}")"
if [[ "${none_geometry}" != "${marked_geometry}" ]]; then
    fail "real scan: an adjacent identical marker changed the line count under the pattern (${none_plain} vs ${marked_ip})"
fi
if [[ "${marked_ip%% *}" != *":3-"* ]]; then
    fail "real scan: the record should start below the marker line: ${marked_ip}"
fi

# `/// clone-accepted:` and a trailing marker are not markers under the lexeme
# and are KEPT by the scan: token counts unchanged with the pattern.
for tree in doc trailing; do
    plain="$(scan_records "${real}/${tree}" '')"
    with="$(scan_records "${real}/${tree}" "${pattern}")"
    if [[ "${plain##* }" != "${with##* }" ]]; then
        fail "real scan: the ${tree} spelling is not a marker and must be kept by the scan (${plain} vs ${with})"
    fi
    if (( ${plain##* } != none_tokens + 1 )); then
        fail "real scan: the ${tree} spelling should cost exactly one matched token (${plain})"
    fi
done

# Negative controls: three patterns that fail silently, measured on jscpd
# 5.1.1 — a bare `^` anchors to the file start; lookaround is unsupported; the
# option is comma-separated, so a `{0,8}` quantifier is split into two
# patterns. Each leaves the marker token in: the count equals the unpatterned
# scan's, not the correct one.
for bad in '^\s*//\s*clone-accepted:.*' '(?m)^\s*//(?![/!])\s*clone-accepted:.*' '(?m)^\s{0,8}//\s*clone-accepted:.*'; do
    control="$(scan_records "${real}/marked" "${bad}")"
    if [[ "${control##* }" != "${marked_plain_tokens}" ]]; then
        fail "real scan negative control: pattern '${bad}' was expected to drop nothing (${marked_plain_tokens} tokens), got: ${control}"
    fi
done

# A marker mid-span in ONE copy: without the pattern the record splits in two;
# with it, one record.
mkdir -p "${real}/split"
for side in a b; do
    {
        printf 'pub fn shared() {\n'
        for i in $(seq 1 20); do
            if [[ "${side}" == a && "${i}" == 11 ]]; then
                printf '// clone-accepted: a marker inside one copy of the span\n'
            fi
            printf '    let value_%d = compute(first, second, %d)?;\n' "${i}" "${i}"
        done
        printf '}\n'
    } > "${real}/split/${side}.rs"
done
split_plain="$(scan_records "${real}/split" '')"
split_ip="$(scan_records "${real}/split" "${pattern}")"
if [[ "$(wc -l <<< "${split_plain}")" != 2 ]]; then
    fail "real scan: a mid-span marker should split the record without the pattern: ${split_plain}"
fi
if [[ "$(wc -l <<< "${split_ip}")" != 1 ]]; then
    fail "real scan: a mid-span marker must not split the record under the pattern: ${split_ip}"
fi

# A six-line sub-threshold pair with identical markers between per-file-unique
# one-line fns: the shared shape around it carries it into the report as one
# record whose span starts ABOVE the marker (line 1), and intersection covers
# it — the judge over this real report passes.
mkdir -p "${real}/floor"
for side in a b; do
    {
        printf 'pub fn %s_head_unique_%s() { let %sq = 1; }\n' "${side}" "${side}" "${side}"
        printf '// clone-accepted: identical reason on both copies\n'
        for i in $(seq 1 6); do printf '    let v%d = compute_%d(a, b, c) + %d;\n' "${i}" "${i}" "${i}"; done
        printf 'pub fn %s_tail_unique_%s() { let %sz = 2; }\n' "${side}" "${side}" "${side}"
    } > "${real}/floor/${side}.rs"
done
floor_ip="$(scan_records "${real}/floor" "${pattern}")"
if [[ "$(wc -l <<< "${floor_ip}")" != 1 || "${floor_ip%% *}" != *":1-"* ]]; then
    fail "real scan: the sub-threshold pair should report one record starting above the marker: ${floor_ip}"
fi
floor_out="$(mktemp -d -p "${tmp_dir}")"
giwri_jscpd_scan "${jscpd}" "${real}/floor" "${floor_out}" "${pattern}" >/dev/null 2>&1 || true
set +e
out="$(REPORT="${floor_out}/jscpd-report.json" BASELINE="${tmp_dir}/absent-baseline.json" CEILING=100 \
    SOURCE_ROOT="${real}/floor" python3 "${judge}" 2>&1)"
status=$?
set -e
expect_status 0 'real scan: a record starting above its marker is covered by intersection'
expect_output '2 production clone occurrences, all marked' 'real scan: the floor record is covered'

# A three-copy clone: two records, both chained to the first copy.
mkdir -p "${real}/three"
for side in a b c; do
    real_fn "${real}/three" "${side}" '// clone-accepted: identical on all three' ''
done
three_ip="$(scan_records "${real}/three" "${pattern}")"
if [[ "$(wc -l <<< "${three_ip}")" != 2 ]]; then
    fail "real scan: three copies should report two records: ${three_ip}"
fi
if [[ "$(cut -d' ' -f1 <<< "${three_ip}" | sort -u | wc -l)" != 1 ]]; then
    fail "real scan: both records should chain to the first copy: ${three_ip}"
fi

# ===========================================================================
# giwri_jscpd_ensure: where the scanner's version comes from, and how the tree
# is put in place. The pin lives in the root package.json and the tree is
# installed with pnpm from the lock; an inexact pin is refused, because a range
# would let a routine install change the scanner — and therefore the
# duplication numbers — silently. Driven against scratch roots with `pnpm`
# shadowed on PATH, so nothing here installs anything.
# ===========================================================================
ensure_bin="${tmp_dir}/ensure-bin"
mkdir -p "${ensure_bin}"
pnpm_log="${tmp_dir}/pnpm-invocations"
# The shim records how it was called and then does what the real install would
# do for this fixture: put the pinned jscpd in place.
cat > "${ensure_bin}/pnpm" <<'SHIM'
#!/usr/bin/env bash
printf '%s\n' "$* (cwd=$PWD)" >> "${GIWRI_TEST_PNPM_LOG}"
mkdir -p node_modules/jscpd node_modules/.bin
printf '{"version": "%s"}\n' "${GIWRI_TEST_PNPM_INSTALLS}" > node_modules/jscpd/package.json
printf '#!/usr/bin/env bash\nexit 0\n' > node_modules/.bin/jscpd
chmod +x node_modules/.bin/jscpd
SHIM
chmod +x "${ensure_bin}/pnpm"

# ensure_root <pin> [installed-version] — a scratch root whose package.json
# carries <pin>, optionally with a jscpd already in place at another version.
ensure_root() {
    local root="${tmp_dir}/ensure-${2:-none}-${RANDOM}"
    mkdir -p "${root}"
    printf '{\n  "devDependencies": {\n    "jscpd": %s\n  }\n}\n' "$1" > "${root}/package.json"
    if [[ -n "${2:-}" ]]; then
        mkdir -p "${root}/node_modules/jscpd" "${root}/node_modules/.bin"
        printf '{"version": "%s"}\n' "$2" > "${root}/node_modules/jscpd/package.json"
        printf '#!/usr/bin/env bash\nexit 0\n' > "${root}/node_modules/.bin/jscpd"
        chmod +x "${root}/node_modules/.bin/jscpd"
    fi
    printf '%s\n' "${root}"
}

ensure_out=''
ensure_status=0
ensure_run() {
    : > "${pnpm_log}"
    set +e
    ensure_out="$(PATH="${ensure_bin}:${PATH}" GIWRI_TEST_PNPM_LOG="${pnpm_log}" \
        GIWRI_TEST_PNPM_INSTALLS="$2" giwri_jscpd_ensure "$1" 2>&1)"
    ensure_status=$?
    set -e
}

# The pin is read from package.json, and a tree already at that version is
# accepted without installing anything.
matching_root="$(ensure_root '"9.9.9"' 9.9.9)"
ensure_run "${matching_root}" 9.9.9
if (( ensure_status != 0 )); then
    fail "ensure: a tree already at the pinned version was not accepted: ${ensure_out}"
fi
if [[ "${ensure_out}" != "${matching_root}/node_modules/.bin/jscpd" ]]; then
    fail "ensure: the scanner path was not printed: ${ensure_out}"
fi
if [[ -s "${pnpm_log}" ]]; then
    fail "ensure: an up-to-date tree was reinstalled anyway: $(cat "${pnpm_log}")"
fi

# A tree at another version diverges from the pin and is replaced, with the
# frozen lock and no install scripts. This is the assertion that pins the
# install command itself: --frozen-lockfile is what makes the lock the
# integrity boundary, and --ignore-scripts is what keeps a package's install
# script from running on a developer host or a runner.
stale_root="$(ensure_root '"9.9.9"' 1.0.0)"
ensure_run "${stale_root}" 9.9.9
if (( ensure_status != 0 )); then
    fail "ensure: a diverging tree was not repaired: ${ensure_out}"
fi
if ! grep -q -- 'install --frozen-lockfile --ignore-scripts' "${pnpm_log}"; then
    fail "ensure: the install was not 'pnpm install --frozen-lockfile --ignore-scripts': $(cat "${pnpm_log}")"
fi
if ! grep -q -- "cwd=${stale_root}" "${pnpm_log}"; then
    fail "ensure: the install did not run from the root it was given: $(cat "${pnpm_log}")"
fi

# No tree at all: same install.
absent_root="$(ensure_root '"9.9.9"')"
ensure_run "${absent_root}" 9.9.9
if (( ensure_status != 0 )); then
    fail "ensure: an absent tree was not installed: ${ensure_out}"
fi
if ! grep -q -- 'install --frozen-lockfile --ignore-scripts' "${pnpm_log}"; then
    fail "ensure: an absent tree was not installed from the lock: $(cat "${pnpm_log}")"
fi

# An inexact pin is refused, and the refusal names the value it read.
range_root="$(ensure_root '"^5.1.1"' 5.1.1)"
ensure_run "${range_root}" 5.1.1
if (( ensure_status == 0 )); then
    fail "ensure: a range pin was accepted: ${ensure_out}"
fi
if [[ "${ensure_out}" != *"'^5.1.1'"* ]]; then
    fail "ensure: the refusal did not name the inexact pin: ${ensure_out}"
fi
if [[ -s "${pnpm_log}" ]]; then
    fail "ensure: a range pin still installed something: $(cat "${pnpm_log}")"
fi

# So is a pre-release or partial version: exact means major.minor.patch, the
# same shape scripts/node-supply-chain.sh demands of the packageManager pin.
for inexact in '"5.1.1-beta.1"' '"5.1"'; do
    inexact_root="$(ensure_root "${inexact}" 5.1.1)"
    ensure_run "${inexact_root}" 5.1.1
    if (( ensure_status == 0 )); then
        fail "ensure: the inexact pin ${inexact} was accepted: ${ensure_out}"
    fi
    if [[ "${ensure_out}" != *"not an exact major.minor.patch version"* ]]; then
        fail "ensure: the refusal of ${inexact} did not name the required shape: ${ensure_out}"
    fi
done

# So is a manifest that names no jscpd at all: an empty read must refuse rather
# than compare against nothing.
printf '{\n  "devDependencies": {}\n}\n' > "${range_root}/package.json"
ensure_run "${range_root}" 5.1.1
if (( ensure_status == 0 )); then
    fail "ensure: a manifest with no jscpd pin was accepted: ${ensure_out}"
fi

# The host preflight names pnpm, not npm: pnpm owns the whole node graph now,
# and an npm-installed tree beside it would not be the tree the lock describes.
minimal_bin="${tmp_dir}/minimal-bin"
mkdir -p "${minimal_bin}"
for tool in node python3; do
    ln -sf "$(command -v "${tool}")" "${minimal_bin}/${tool}"
done
set +e
ensure_out="$(PATH="${minimal_bin}" giwri_jscpd_ensure "${matching_root}" 2>&1)"
ensure_status=$?
set -e
if (( ensure_status == 0 )); then
    fail 'ensure: a host without pnpm was accepted'
fi
if [[ "${ensure_out}" != *"pnpm"* ]]; then
    fail "ensure: the host refusal did not name pnpm: ${ensure_out}"
fi

# ===========================================================================
# The hook's blocking stage over a fixture repository. scripts/duplication.sh
# judges the repository named by GIWRI_DUPLICATION_ROOT with this checkout's
# tooling: an unmarked clone is a non-zero exit, and the same tree with the
# marker added is zero. The hook itself (`.githooks/pre-commit` exec'ing
# scripts/pre-commit.sh) is asserted structurally: running the whole hook from
# inside its own witness would recurse through this harness.
# ===========================================================================
fixture_repo="${tmp_dir}/fixture-repo"
for side in a b; do
    mkdir -p "${fixture_repo}/crates/fixture/src"
    real_fn "${fixture_repo}/crates/fixture/src" "${side}" '' ''
done
set +e
out="$(GIWRI_DUPLICATION_ROOT="${fixture_repo}" GIWRI_DUPLICATION_CEILING=100 bash "${wrapper}" 2>&1)"
status=$?
set -e
expect_untriaged 'hook: the blocking stage over an unmarked clone'
for side in a b; do
    real_fn "${fixture_repo}/crates/fixture/src" "${side}" '// clone-accepted: the fixture pair is parallel by design' ''
done
set +e
out="$(GIWRI_DUPLICATION_ROOT="${fixture_repo}" GIWRI_DUPLICATION_CEILING=100 bash "${wrapper}" 2>&1)"
status=$?
set -e
expect_status 0 'hook: the blocking stage over the same clone, marked'
expect_output '2 production clone occurrences, all marked' 'hook: the marked fixture passes'

if ! grep -q 'exec ./scripts/pre-commit.sh' "${repo_root}/.githooks/pre-commit"; then
    fail 'hook: .githooks/pre-commit does not exec scripts/pre-commit.sh'
fi
# The first stage check.sh runs (a `bash ./scripts/...`, `./scripts/...`, or
# `cargo ...` line, past the preflight) must be the hook script itself. The
# gate passes it --all, which forces every witness harness rather than the
# subset the change's own paths oblige; the stage is still the hook.
if [[ ! "$(grep -E -m1 '^(bash |\./|cargo )' "${repo_root}/scripts/check.sh")" =~ ^bash\ \./scripts/pre-commit\.sh(\ --all)?$ ]]; then
    fail 'hook: scripts/check.sh does not begin with scripts/pre-commit.sh (the hook must be a prefix of the gate)'
fi
if ! grep -q 'scripts/duplication.sh' "${repo_root}/scripts/pre-commit.sh"; then
    fail 'hook: scripts/pre-commit.sh does not run scripts/duplication.sh'
fi

if (( failures > 0 )); then
    printf '\n%d duplication judge test(s) failed.\n' "${failures}" >&2
    exit 1
fi

printf 'GIWRI duplication judge tests passed.\n'
