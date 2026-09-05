#!/usr/bin/env bash
set -euo pipefail

# Witness tests for scripts/duplication-judge.py — the verdict stage of the
# duplication check. The judge is driven here with hand-written jscpd reports
# over a scratch source tree of synthetic .rs files, so every verdict, the
# ratchet's refusal, and each classifier edge is exercised without running a
# scan. A repository-rule guard that silently stops recognizing its target is
# worse than no guard (docs/engineering-rules.md); these are that evidence.

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
judge="${script_dir}/duplication-judge.py"
tmp_dir="$(mktemp -d)"
trap 'chmod -R u+rwX "${tmp_dir}" 2>/dev/null || true; rm -rf "${tmp_dir}"' EXIT

failures=0

fail() {
    printf 'duplication judge test failed: %s\n' "$1" >&2
    failures=$((failures + 1))
}

# A source file of `lines` lines whose body is production Rust.
filler() {
    local path="$1" lines="$2"
    mkdir -p "$(dirname "${path}")"
    python3 -c 'import sys; n=int(sys.argv[2]); open(sys.argv[1],"w").write("".join(f"pub const K{i}: usize = {i};\n" for i in range(n)))' "${path}" "${lines}"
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

# ---------------------------------------------------------------------------
# A two-file production tree: 1000 + 1000 production lines, a 20-line clone,
# so the production percentage is exactly 1.0%.
# ---------------------------------------------------------------------------
simple="${tmp_dir}/simple"
filler "${simple}/alpha.rs" 1000
filler "${simple}/beta.rs" 1000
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

# Rose, under the ceiling: exit 0 with a warning naming the largest pairs.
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
# production lines are a second ratchet and must still name that rise.
absolute_baseline="${tmp_dir}/absolute.json"
write_baseline "${absolute_baseline}" 2.0 19
run_judge "${simple_report}" "${absolute_baseline}" 1.5 "${simple}"
expect_status 0 'absolute production rise under ceiling'
expect_output 'absolute production duplicate lines rose' 'absolute production rise warns'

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

# The production region after an early test-gated item is still production.
printf 'gated_helper.rs 10 20 plain.rs 10 20\n' | write_report "${classify_report}"
run_judge "${classify_report}" "${tmp_dir}/absent-baseline.json" 100 "${classify}"
expect_status 0 'classify: early test-gated item'
expect_output 'test 0 lines' 'classify: an early test-gated item does not reclassify what follows'

# A file declared behind a parent test gate is test code throughout.
printf 'fixture_one.rs 1 11 fixture_two.rs 1 11\n' | write_report "${classify_report}"
run_judge "${classify_report}" "${tmp_dir}/absent-baseline.json" 1.5 "${classify}"
expect_status 0 'classify: parent-gated files'
expect_output 'test 10 lines' 'classify: a parent-gated file is test code throughout'

# One production side makes the whole clone a production clone.
printf 'plain.rs 50 60 gated_helper.rs 10 20\n' | write_report "${classify_report}"
run_judge "${classify_report}" "${tmp_dir}/absent-baseline.json" 100 "${classify}"
expect_status 0 'classify: one production side'
expect_output 'test 0 lines' 'classify: one production side makes a production clone'

# A file the judge cannot read fails the run. Its lines cannot enter the
# production denominator and its regions cannot be classified, so every number
# the check would print is measured over a tree it did not see — and a guard
# that reports a smaller percentage because it could not look is worse than no
# guard at all.
sealed="${tmp_dir}/sealed"
filler "${sealed}/alpha.rs" 100
printf 'pub const UNREADABLE: usize = 0;\n' > "${sealed}/sealed.rs"
chmod 000 "${sealed}/sealed.rs"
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
expect_status 0 'classify: cfg(not(test))'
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
expect_status 0 'classify: mixed predicates'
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
expect_status 0 'classify: gated fixtures module'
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
expect_status 0 'absolute-only rise'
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
    expect_status 0 "lexical: ${name} after the module"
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
for i in $(seq 1 30); do printf 'pub const F%d: usize = %d;\n' "$i" "$i"; done \
    > "${multiline_cfg}/fixture_mod.rs"

multiline_cfg_report="${tmp_dir}/multiline-cfg-report.json"

printf 'inline.rs 6 16 inline.rs 6 16\n' | write_report "${multiline_cfg_report}"
run_judge "${multiline_cfg_report}" "${tmp_dir}/absent-baseline.json" 100 "${multiline_cfg}"
expect_status 0 'multiline cfg: inline module body is test code'
expect_output 'test 10 lines' 'multiline cfg: inline module body is test code'

printf 'inline.rs 27 37 inline.rs 27 37\n' | write_report "${multiline_cfg_report}"
run_judge "${multiline_cfg_report}" "${tmp_dir}/absent-baseline.json" 100 "${multiline_cfg}"
expect_status 0 'multiline cfg: production after the inline module'
expect_output 'test 0 lines' 'multiline cfg: production after the inline module'

printf 'fixture_mod.rs 1 11 fixture_mod.rs 1 11\n' | write_report "${multiline_cfg_report}"
run_judge "${multiline_cfg_report}" "${tmp_dir}/absent-baseline.json" 100 "${multiline_cfg}"
expect_status 0 'multiline cfg: separately-declared module is test code throughout'
expect_output 'test 10 lines' 'multiline cfg: separately-declared module is test code throughout'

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
expect_status 0 'nested cfg(test): does not refuse to judge'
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

if (( failures > 0 )); then
    printf '\n%d duplication judge test(s) failed.\n' "${failures}" >&2
    exit 1
fi

printf 'GIWRI duplication judge tests passed.\n'
