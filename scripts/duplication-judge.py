#!/usr/bin/env python3
"""Judge a jscpd report against two lines: a ceiling and a recorded baseline.

This is the verdict stage of the duplication check. It runs no scan of its own,
so every outcome is exercisable from a hand-written report over a scratch source
tree (see ``scripts/duplication.test.sh``). ``scripts/duplication.sh`` is the
wrapper that produces the report and calls this.

Python, deliberately: the scanner is where the work is and it is already
compiled (jscpd 5's Rust engine); this stage is file classification and
arithmetic over a few hundred clones, finished in milliseconds. Python is the
repository's accepted shape for dev tooling that is not performance-bottlenecked
— ``scripts/complexity.sh`` set the precedent — and a Rust judge would be a
whole crate (build, deny policy, compile time inside the check) for ~200 lines
of decisions. If the check ever earns blocking authority, that is the moment to
revisit the trade.

Two lines rather than one. The **ceiling** fails the check. The **baseline**
recorded in ``scripts/duplication-baseline.json`` is the second line: any rise
is warned about even far under the ceiling, so copy-paste creep is a sequence of
deliberate decisions rather than something nobody ever said yes to. A rise warns
rather than fails, because two sites that read alike today may diverge tomorrow
and a check that forces premature abstraction is worse than the duplication. A
fall asks to be locked in. The ratchet turns one way: ``--update`` refuses to
record a number the check does not accept.

The ceiling binds the **production** percentage. Most of this workspace's
duplicated mass is test-gated fixture prose, where parallel spellings are what
make each test readable on its own; the total, the clone count, and the
test-clone mass are always reported, but only production clones are gated.

Interface (environment, so tests can point it at a scratch tree):

    REPORT       a jscpd JSON report
    BASELINE     the baseline path, which need not exist yet
    CEILING      the production ceiling, in percent
    SOURCE_ROOT  the directory the report's file names resolve against
    IGNORE       optional newline-separated globs excluded from the scan, which
                 must therefore also leave the production denominator

    --update     re-record the baseline from this run
"""

from __future__ import annotations

import fnmatch
import json
import os
import re
import sys
from datetime import date, timezone, datetime

# Below this, a difference between two percentages is rounding, not a move.
NOISE_FLOOR = 0.05

# `#[cfg(...)]` opens a gate; `#[cfg_attr(...)]` decorates an item that exists
# either way, so it is not one.
CFG_ATTRIBUTE = re.compile(r"#\[\s*cfg\s*\(")
STRING_LITERAL = re.compile(r'"[^"]*"')
BARE_TEST_TOKEN = re.compile(r"\btest\b")
INLINE_MODULE = re.compile(r"\bmod\s+[A-Za-z_][A-Za-z0-9_]*\s*\{")
MODULE_DECLARATION = re.compile(r"\bmod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;")
SKIPPABLE_BEFORE_ITEM = re.compile(r"^\s*(//|#\[|#!\[|$)")


def is_test_gate(line: str) -> bool:
    """A `#[cfg(...)]` whose predicate carries a bare `test` token.

    String literals leave the predicate first, so `#[cfg(feature = "test-x")]`
    is not a gate while `#[cfg(all(test, target_os = "linux"))]` is.
    """
    if not CFG_ATTRIBUTE.search(line):
        return False
    predicate = STRING_LITERAL.sub('""', line)
    return bool(BARE_TEST_TOKEN.search(predicate))


def test_extent(lines: list[str]) -> int | None:
    """The line at which a file's test extent opens, or None if it has none.

    The extent opens at the gate attached to the file's test module — the
    attribute line, not the module line. A test-gated *item* earlier in the file
    (a fixture constructor, a `#[cfg(test)] impl` block) does not reclassify the
    production code that follows it, which is the distinction a
    first-`#[cfg(test)]`-in-the-file rule gets wrong in both directions.
    """
    for index, line in enumerate(lines):
        if not is_test_gate(line):
            continue
        if INLINE_MODULE.search(line):
            return index + 1
        for following in lines[index + 1:]:
            if SKIPPABLE_BEFORE_ITEM.match(following):
                continue
            return index + 1 if INLINE_MODULE.search(following) else None
    return None


def gated_module_declarations(lines: list[str], gated_only: bool) -> list[str]:
    """Module names this file declares as separate files.

    With `gated_only`, only those a test gate stands over — the shape that makes
    a whole other file test code (`#[cfg(test)] mod runtime_fixture;`). Inside a
    file that is already test code, every module it declares is test code too,
    gate or no gate, so the caller asks for all of them.
    """
    names: list[str] = []
    gate_open = False
    for line in lines:
        declared = MODULE_DECLARATION.search(line)
        if declared:
            if not gated_only or gate_open or is_test_gate(line):
                names.append(declared.group(1))
            gate_open = False
            continue
        if is_test_gate(line):
            gate_open = True
        elif not SKIPPABLE_BEFORE_ITEM.match(line):
            gate_open = False
    return names


class SourceTree:
    """Every `.rs` file under the scanned root, classified and line-counted."""

    def __init__(self, root: str, ignore: list[str]):
        self.root = root
        self.ignore = ignore
        self.lines: dict[str, list[str]] = {}
        self.unreadable: set[str] = set()
        for name in self._walk():
            try:
                with open(os.path.join(root, name), encoding="utf-8", errors="replace") as fh:
                    self.lines[name] = fh.read().splitlines()
            except OSError:
                # A file the classifier cannot read counts as production: the
                # failure mode is loud, never a quiet exemption.
                self.unreadable.add(name)
        self.whole_file_test = self._whole_file_test()
        self.extent = {
            name: test_extent(content)
            for name, content in self.lines.items()
            if name not in self.whole_file_test
        }

    def _walk(self) -> list[str]:
        found = []
        for directory, _subdirs, files in os.walk(self.root):
            for file_name in files:
                if not file_name.endswith(".rs"):
                    continue
                name = os.path.relpath(os.path.join(directory, file_name), self.root)
                if any(fnmatch.fnmatch(name, pattern) for pattern in self.ignore):
                    continue
                found.append(name)
        return found

    def _whole_file_test(self) -> set[str]:
        """Files that are test code in their entirety.

        Two shapes: a file under a `tests/` tree, and a file a parent module
        declares behind a test gate. The second is derived from the parent
        declarations rather than a hand-kept path list, and it closes
        transitively — a module tree hung off a test-gated declaration is test
        code all the way down.
        """
        found = {
            name for name in self.lines
            if "tests" in name.replace(os.sep, "/").split("/")[:-1]
        }
        pending = list(found)
        for name in self.lines:
            for child in self._resolve(name, gated_module_declarations(self.lines[name], True)):
                if child not in found:
                    found.add(child)
                    pending.append(child)
        while pending:
            name = pending.pop()
            content = self.lines.get(name)
            if content is None:
                continue
            for child in self._resolve(name, gated_module_declarations(content, False)):
                if child not in found:
                    found.add(child)
                    pending.append(child)
        return found

    def _resolve(self, parent: str, module_names: list[str]) -> list[str]:
        """Where a `mod name;` declaration's file actually lives."""
        directory = os.path.dirname(parent)
        stem = os.path.basename(parent)[: -len(".rs")]
        # `foo.rs` declares siblings; `foo/mod.rs` and `lib.rs`/`main.rs`
        # declare children of their own directory.
        bases = [directory] if stem in ("mod", "lib", "main") else [
            directory, os.path.join(directory, stem)
        ]
        resolved = []
        for name in module_names:
            for base in bases:
                for candidate in (
                    os.path.join(base, f"{name}.rs"),
                    os.path.join(base, name, "mod.rs"),
                ):
                    candidate = os.path.normpath(candidate)
                    if candidate in self.lines:
                        resolved.append(candidate)
        return resolved

    def side_is_test(self, name: str, start: int) -> bool:
        name = os.path.normpath(name)
        if name in self.unreadable or name not in self.lines:
            return False
        if name in self.whole_file_test:
            return True
        opens_at = self.extent.get(name)
        return opens_at is not None and start >= opens_at

    def production_denominator(self) -> int:
        """Production (non-test) lines across the scanned tree.

        The denominator is production lines rather than every scanned line: a
        whole-tree denominator would let fixture growth quietly dilute the
        production number and loosen the ratchet.

        Counted by walking ``SOURCE_ROOT``, because the report cannot answer
        this. jscpd 5's base JSON is aggregate-only by design — its default
        schema stayed lean and v4-compatible, and ``statistics.total.sources``
        is a bare file count. Per-file statistics do exist behind the opt-in
        ``--summary`` flag (an additive ``summary`` key), but that listing is
        capped at ``--summary-top`` entries rather than guaranteed complete,
        and it cannot tell test lines from production lines anyway — the
        classification above needs the files open regardless. An exact walk
        over sources already in hand costs milliseconds and depends on nothing.
        """
        total = 0
        for name, content in self.lines.items():
            if name in self.whole_file_test:
                continue
            opens_at = self.extent.get(name)
            total += len(content) if opens_at is None else opens_at - 1
        return total


def load_report(path: str) -> dict:
    """The report this run produced, or a refusal to judge anything else.

    The wrapper deletes the previous report before scanning, so an absent or
    unreadable one here means this run produced nothing — which must fail rather
    than fall through to a stale snapshot of a tree that has since changed.
    """
    try:
        with open(path, encoding="utf-8") as fh:
            report = json.load(fh)
    except (OSError, json.JSONDecodeError) as error:
        print(
            f"the scan left no readable report at {path}, so there is nothing to judge: {error}",
            file=sys.stderr,
        )
        sys.exit(1)
    if not isinstance(report, dict) or "statistics" not in report:
        print(
            f"the report at {path} carries no statistics, so there is nothing to judge",
            file=sys.stderr,
        )
        sys.exit(1)
    return report


def measure(report: dict, tree: SourceTree) -> tuple[dict, dict[str, int]]:
    """Split the report's clones into production and test mass."""
    production_lines = 0
    test_lines = 0
    pairs: dict[str, int] = {}
    for clone in report.get("duplicates", []):
        first, second = clone["firstFile"], clone["secondFile"]
        lines = first["end"] - first["start"]
        both_sides_test = tree.side_is_test(first["name"], first["start"]) and tree.side_is_test(
            second["name"], second["start"]
        )
        if both_sides_test:
            test_lines += lines
            continue
        production_lines += lines
        pair = "  <->  ".join(sorted({first["name"], second["name"]}))
        pairs[pair] = pairs.get(pair, 0) + lines

    denominator = tree.production_denominator()
    if denominator <= 0:
        print(
            f"no production lines were found under {tree.root}, so there is nothing to judge",
            file=sys.stderr,
        )
        sys.exit(1)

    total = report["statistics"]["total"]
    return (
        {
            "raw_percentage": 100 * production_lines / denominator,
            "production_lines": production_lines,
            "production_denominator": denominator,
            "test_lines": test_lines,
            "total_percentage": round(total.get("percentage", 0.0), 2),
            "clones": total.get("clones", 0),
        },
        pairs,
    )


def decide(raw_percentage: float, shown: float, previous: float | None, ceiling: float) -> str:
    """One of five verdicts.

    The ceiling is judged on the raw percentage, before rounding: rounding first
    would give duplication a free band just under the line, where 1.504% presents
    as 1.5% and passes a 1.5% ceiling it is actually over. The displayed number
    and the baseline stay rounded, because a percentage carried to fifteen
    decimal places reads as noise.

    The over-ceiling test runs before the baseline branch, so an absent baseline
    disables the ratchet and never the ceiling.
    """
    if raw_percentage > ceiling:
        return "over-ceiling"
    if previous is None:
        return "no-baseline"
    delta = round(shown - previous, 2)
    if delta > NOISE_FLOOR:
        return "rose"
    if delta < -NOISE_FLOOR:
        return "fell"
    return "steady"


def largest_pairs(pairs: dict[str, int], limit: int = 5) -> list[tuple[str, int]]:
    return sorted(pairs.items(), key=lambda entry: -entry[1])[:limit]


def report_pairs(pairs: dict[str, int], stream) -> None:
    for pair, lines in largest_pairs(pairs):
        print(f"  {lines:4d} lines  {pair}", file=stream)


def read_baseline(path: str) -> dict | None:
    try:
        with open(path, encoding="utf-8") as fh:
            baseline = json.load(fh)
            return {
                "production_percentage": float(baseline["production_percentage"]),
                "production_lines": int(baseline["production_lines"]),
            }
    except (OSError, json.JSONDecodeError, KeyError, TypeError, ValueError):
        return None


def record_baseline(path: str, current: dict, shown: float) -> None:
    recorded = {
        "production_percentage": shown,
        "production_lines": current["production_lines"],
        "production_denominator": current["production_denominator"],
        "test_lines": current["test_lines"],
        "total_percentage": current["total_percentage"],
        "clones": current["clones"],
        "recorded": date.today().isoformat(),
    }
    with open(path, "w", encoding="utf-8") as fh:
        json.dump(recorded, fh, indent=2)
        fh.write("\n")


def main(argv: list[str]) -> int:
    update = "--update" in argv[1:]
    ceiling = float(os.environ["CEILING"])
    baseline_path = os.environ["BASELINE"]
    tree = SourceTree(
        os.environ["SOURCE_ROOT"],
        [pattern for pattern in os.environ.get("IGNORE", "").splitlines() if pattern.strip()],
    )
    report = load_report(os.environ["REPORT"])
    current, pairs = measure(report, tree)

    raw = current["raw_percentage"]
    shown = round(raw, 2)
    baseline = read_baseline(baseline_path)
    previous = None if baseline is None else baseline["production_percentage"]

    print(
        f"duplication: production {shown}% ({current['production_lines']} lines), "
        f"test {current['test_lines']} lines, total {current['total_percentage']}% "
        f"({current['clones']} clones)  ceiling {ceiling}% of "
        f"{current['production_denominator']} production lines"
    )

    # The verdict is settled before the update branch, because --update has to
    # answer it too.
    verdict = decide(raw, shown, previous, ceiling)

    if update:
        if verdict == "over-ceiling":
            print(
                f"\nFAIL: production duplication {shown}% is over the {ceiling}% ceiling, so "
                "the baseline is NOT re-recorded.\n\nA baseline names a state the check accepts. "
                "Bring the number under the ceiling first — or, if this duplication is parallel "
                "by design, add the path to the ignore list in scripts/duplication.sh with its "
                "justification.",
                file=sys.stderr,
            )
            return 1
        record_baseline(baseline_path, current, shown)
        print(
            f"baseline re-recorded at {shown}%. Include "
            f"{os.path.basename(baseline_path)} in the change."
        )
        return 0

    if verdict == "over-ceiling":
        print(
            f"\nFAIL: production duplication {shown}% is over the {ceiling}% ceiling.\n"
            "The largest duplicated pairs:",
            file=sys.stderr,
        )
        report_pairs(pairs, sys.stderr)
        print(
            "\nExtract the shared part, or — if these really are parallel by design\n"
            "(a conformance harness is the plausible case) — add the path to the ignore\n"
            "list in scripts/duplication.sh with its justification beside it.\n"
            "Raising the ceiling to make this pass defeats the point of having one.",
            file=sys.stderr,
        )
        return 1

    if verdict == "no-baseline":
        print(
            f"no baseline is on record yet. Run scripts/duplication.sh --update to record "
            f"{shown}% as the state the ratchet measures from."
        )
        return 0

    delta = round(shown - previous, 2)
    absolute_rose = current["production_lines"] > baseline["production_lines"]
    absolute_note = (
        f"absolute production duplicate lines rose {baseline['production_lines']} -> "
        f"{current['production_lines']}. "
        if absolute_rose
        else ""
    )
    if verdict == "rose" or absolute_rose:
        print(
            f"\nWARNING: {absolute_note}production duplication rose {previous}% -> {shown}% (+{delta}). "
            f"Under the {ceiling}% ceiling, so this does not fail.\n"
            "The largest duplicated pairs:"
        )
        report_pairs(pairs, sys.stdout)
        print(
            "\nIf the new copy wants extracting, extract it. If the two sites really will\n"
            "diverge, keep them and record the rise deliberately:\n"
            "  scripts/duplication.sh --update\n"
            "so the next rise is measured from here."
        )
    elif verdict == "fell":
        print(
            f"\nproduction duplication fell {previous}% -> {shown}% ({delta}). Lock it in so it\n"
            "cannot creep back:\n"
            "  scripts/duplication.sh --update"
        )
    else:
        print(f"steady against the {previous}% baseline.")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
