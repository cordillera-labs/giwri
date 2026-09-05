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
    CEILING      the production ceiling, in percent (must be finite, >= 0)
    SOURCE_ROOT  the directory the report's file names resolve against
    REPORT_ROOT  optional: the directory the scan was actually invoked from,
                 when that differs from SOURCE_ROOT. A jscpd report names each
                 clone's file relative to the scan's invocation directory, not
                 necessarily SOURCE_ROOT; a name that does not resolve under
                 SOURCE_ROOT directly is retried against this root. Defaults to
                 SOURCE_ROOT.
    IGNORE       optional newline-separated globs excluded from the scan, which
                 must therefore also leave the production denominator

    --update     re-record the baseline from this run
"""

from __future__ import annotations

import fnmatch
import json
import math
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
INLINE_MODULE = re.compile(r"\bmod\s+[A-Za-z_][A-Za-z0-9_]*\s*\{")
MODULE_DECLARATION = re.compile(r"\bmod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;")
SKIPPABLE_BEFORE_ITEM = re.compile(r"^\s*(//|#\[|#!\[|$)")

# A raw string opener: an optional byte prefix, `r`, zero or more `#`, then the
# opening quote. The same run of `#` closes it, so the count is captured.
RAW_STRING_START = re.compile(r'b?r(#*)"')
# A char literal: one escape sequence or one ordinary character between quotes.
# `'a` (a lifetime) never matches this — nothing closes it with a second `'`.
CHAR_LITERAL = re.compile(r"'(?:\\u\{[0-9a-fA-F]+\}|\\x[0-9a-fA-F]{2}|\\.|[^'\\\n])'")


def split_arguments(predicate: str) -> list[str]:
    """The comma-separated arguments of one `any`/`all` list, respecting nesting."""
    arguments: list[str] = []
    depth = 0
    current = ""
    for character in predicate:
        if character == "," and depth == 0:
            arguments.append(current)
            current = ""
            continue
        if character == "(":
            depth += 1
        elif character == ")":
            depth -= 1
        current += character
    if current.strip():
        arguments.append(current)
    return arguments


def evaluate_cfg(predicate: str) -> bool | None:
    """What the predicate is worth in a build where `test` is false.

    Three-valued on purpose. `True` and `False` are answers about every build
    that is not a test build; `None` is "this depends on something the judge
    cannot see" — a feature, a target, an arbitrary `cfg` flag — and that is not
    the same as either. Only a predicate that evaluates to `False` is proof that
    the item it gates cannot exist in a production build, and only proof
    reclassifies production code as test code.

    So `any(test, feature = "x")` is `None`, not `False`: the feature build
    compiles it, and calling it test-only would take real duplicated production
    code out of both the numerator and the denominator. `all(test, feature =
    "x")` *is* `False`, because no production build reaches it whatever the
    feature says. `any(test, not(test))` is `True`, which is the tautology it
    looks like.
    """
    predicate = STRING_LITERAL.sub('""', predicate).strip()
    if not predicate:
        return None
    for name, combine in (("all", _all_of), ("any", _any_of)):
        if predicate.startswith(name) and predicate[len(name):].lstrip().startswith("("):
            inner = predicate[predicate.index("(") + 1: predicate.rindex(")")]
            return combine([evaluate_cfg(part) for part in split_arguments(inner)])
    if predicate.startswith("not") and predicate[3:].lstrip().startswith("("):
        inner = predicate[predicate.index("(") + 1: predicate.rindex(")")]
        answer = evaluate_cfg(inner)
        return None if answer is None else not answer
    # A bare atom. `test` is the one this judge knows the value of; every other
    # name — a feature, a target predicate, a `key = "value"` pair — is a
    # condition it cannot evaluate and must not guess at.
    return False if predicate == "test" else None


def _all_of(answers: list[bool | None]) -> bool | None:
    if any(answer is False for answer in answers):
        return False
    return None if any(answer is None for answer in answers) else True


def _any_of(answers: list[bool | None]) -> bool | None:
    if any(answer is True for answer in answers):
        return True
    return None if any(answer is None for answer in answers) else False


def _blank(segment: str) -> str:
    """`segment` with every character replaced by a space, newlines excepted.

    Newlines survive so a blanked multi-line comment or string still leaves the
    same number of lines behind it — every downstream index is a line number,
    and re-numbering the file out from under them would be its own bug.
    """
    return "".join("\n" if character == "\n" else " " for character in segment)


def strip_non_code(text: str) -> str:
    """`text` with every comment, string, char literal, and raw string blanked.

    Brace and paren counting downstream (`scope_end`, `find_cfg_attributes`) has
    to see only Rust syntax that is actually code: a `}` inside a string ends a
    scanned test region early, a `{` inside a comment or string extends it past
    the module's real close, and a `#[cfg(` spelled out only inside either is not
    a gate at all. Blanking here — once, before any of that counting starts —
    means every consumer reads the file the way `rustc`'s lexer would, without
    each one growing its own ad hoc awareness of Rust's quoting rules.

    Block comments nest, because Rust's do. An unterminated string, raw string,
    or block comment blanks through the end of the file rather than raising:
    this judge already treats an unbalanced file as one to read conservatively,
    not one to guess about or crash on.
    """
    out: list[str] = []
    index = 0
    length = len(text)
    while index < length:
        two = text[index : index + 2]
        if two == "//":
            end = text.find("\n", index)
            end = length if end == -1 else end
            out.append(_blank(text[index:end]))
            index = end
            continue
        if two == "/*":
            depth = 1
            cursor = index + 2
            while cursor < length and depth > 0:
                if text[cursor : cursor + 2] == "/*":
                    depth += 1
                    cursor += 2
                elif text[cursor : cursor + 2] == "*/":
                    depth -= 1
                    cursor += 2
                else:
                    cursor += 1
            out.append(_blank(text[index:cursor]))
            index = cursor
            continue
        raw_start = RAW_STRING_START.match(text, index)
        if raw_start:
            closer = '"' + raw_start.group(1)
            cursor = raw_start.end()
            while cursor < length and text[cursor : cursor + len(closer)] != closer:
                cursor += 1
            cursor = min(cursor + len(closer), length)
            out.append(_blank(text[index:cursor]))
            index = cursor
            continue
        if text[index] == '"':
            cursor = index + 1
            while cursor < length and text[cursor] != '"':
                cursor += 2 if text[cursor] == "\\" and cursor + 1 < length else 1
            cursor = min(cursor + 1, length)
            out.append(_blank(text[index:cursor]))
            index = cursor
            continue
        char_literal = CHAR_LITERAL.match(text, index)
        if char_literal:
            out.append(_blank(char_literal.group(0)))
            index = char_literal.end()
            continue
        out.append(text[index])
        index += 1
    return "".join(out)


def find_cfg_attributes(code_lines: list[str]) -> dict[int, tuple[str, int]]:
    """Every `#[cfg(...)]` in lexically-stripped `code_lines`.

    Maps the 0-based index of the line a gate *opens* on to its predicate text
    and the 0-based index of the line its `)` *closes* on — the same line for
    the ordinary single-line gate, and a later one for a `#[cfg(\n test \n)]`
    spread across several. Balanced by counting parens across line boundaries
    rather than assuming one line holds the whole attribute, so a predicate
    split onto several lines is read exactly like the one-line form: neither
    invisible to `evaluate_cfg` nor mistaken for production code.

    `code_lines` must already be lexically stripped ([`strip_non_code`]): this
    function's own paren counting would otherwise be exactly as foolable by a
    `)` in a string or comment as the brace counting it exists to feed.

    An attribute that never closes gets no entry — that unreadable a gate is
    not proof of anything, and only proof reclassifies production code as test.
    """
    attributes: dict[int, tuple[str, int]] = {}
    for start in range(len(code_lines)):
        found = CFG_ATTRIBUTE.search(code_lines[start])
        if not found:
            continue
        depth = 0
        parts: list[str] = []
        cursor_line = start
        cursor = found.end() - 1  # the opening '(' itself
        segment_start = cursor
        closed_at: int | None = None
        while cursor_line < len(code_lines):
            line = code_lines[cursor_line]
            closed_here = False
            while cursor < len(line):
                character = line[cursor]
                if character == "(":
                    if depth == 0:
                        segment_start = cursor + 1
                    depth += 1
                elif character == ")":
                    depth -= 1
                    if depth == 0:
                        parts.append(line[segment_start:cursor])
                        closed_at = cursor_line
                        closed_here = True
                        break
                cursor += 1
            if closed_here:
                break
            parts.append(line[segment_start:])
            parts.append("\n")
            segment_start = 0
            cursor = 0
            cursor_line += 1
        if closed_at is not None:
            attributes[start] = ("".join(parts), closed_at)
    return attributes


def scope_end(lines: list[str], opens_at: int) -> int:
    """The index of the line closing the brace opened at or after `opens_at`.

    Counted over braces rather than assumed, and `len(lines) - 1` when the file
    ends before the scope does — an unbalanced file is one this judge reads
    conservatively rather than one it guesses about.

    `lines` must already be lexically stripped ([`strip_non_code`]): otherwise a
    `}` inside a string or comment closes the region early, and an unmatched `{`
    in one extends it past the module's real close.
    """
    depth = 0
    seen = False
    for index in range(opens_at, len(lines)):
        for character in lines[index]:
            if character == "{":
                depth += 1
                seen = True
            elif character == "}":
                depth -= 1
                if seen and depth == 0:
                    return index
    return len(lines) - 1


def merge_spans(spans: list[tuple[int, int]]) -> list[tuple[int, int]]:
    """`spans` (1-based, inclusive) with overlapping and adjacent runs merged.

    A nested `#[cfg(test)] mod outer { ... #[cfg(test)] mod inner { ... } ... }`
    produces one span for each module, and the inner one is wholly contained in
    the outer one. Summing raw span lengths would subtract those lines from the
    production denominator twice for one line each actually occupies; merging
    first makes the subtracted total the size of the union, which is what a line
    count of "how much of this file is test code" has to mean.
    """
    if not spans:
        return []
    ordered = sorted(spans)
    merged = [ordered[0]]
    for start, end in ordered[1:]:
        last_start, last_end = merged[-1]
        if start <= last_end + 1:
            merged[-1] = (last_start, max(last_end, end))
        else:
            merged.append((start, end))
    return merged


def test_regions(lines: list[str]) -> list[tuple[int, int]]:
    """The 1-based, inclusive line spans of a file that are test code.

    A test-gated inline module is test code for the length of its own braces and
    no further. That bound is the whole of the fix: a file whose `#[cfg(test)]
    mod fixtures { ... }` sits above production items is not a file that stops
    being production at `fixtures`, and treating it as one takes every clone
    below out of the ceiling and the ratchet both.

    The conventional trailing `mod tests` is the same rule arriving at the same
    place it always did — its braces close at the end of the file — so nothing
    about the ordinary shape changes.

    A test-gated *item* that is not a module (a fixture constructor, an `impl`
    block) contributes no region: its extent is one item, this judge does not
    parse items, and over-counting production is the safe direction.

    Overlapping and nested regions are merged before being returned, so a
    caller summing span lengths never double-counts a line two gated modules
    both claim.
    """
    code_lines = strip_non_code("\n".join(lines)).split("\n")
    attributes = find_cfg_attributes(code_lines)
    regions: list[tuple[int, int]] = []
    for start, (predicate, end_line) in attributes.items():
        if evaluate_cfg(predicate) is not False:
            continue
        opens = end_line if INLINE_MODULE.search(code_lines[end_line]) else None
        if opens is None:
            for offset, following in enumerate(code_lines[end_line + 1 :], start=end_line + 1):
                if SKIPPABLE_BEFORE_ITEM.match(following):
                    continue
                if INLINE_MODULE.search(following):
                    opens = offset
                break
        if opens is None:
            continue
        regions.append((start + 1, scope_end(code_lines, opens) + 1))
    return merge_spans(regions)


def gated_module_declarations(lines: list[str], gated_only: bool) -> list[str]:
    """Module names this file declares as separate files.

    With `gated_only`, only those a test gate stands over — the shape that makes
    a whole other file test code (`#[cfg(test)] mod runtime_fixture;`). Inside a
    file that is already test code, every module it declares is test code too,
    gate or no gate, so the caller asks for all of them.
    """
    code_lines = strip_non_code("\n".join(lines)).split("\n")
    attributes = find_cfg_attributes(code_lines)
    names: list[str] = []
    gate_open = False
    index = 0
    while index < len(code_lines):
        attribute = attributes.get(index)
        if attribute is not None:
            predicate, end_line = attribute
            is_gate = evaluate_cfg(predicate) is False
            end_text = code_lines[end_line]
            declared = MODULE_DECLARATION.search(end_text)
            if declared:
                if not gated_only or gate_open or is_gate:
                    names.append(declared.group(1))
                gate_open = False
            elif is_gate:
                gate_open = True
            elif not SKIPPABLE_BEFORE_ITEM.match(end_text):
                gate_open = False
            index = end_line + 1
            continue
        line = code_lines[index]
        declared = MODULE_DECLARATION.search(line)
        if declared:
            if not gated_only or gate_open:
                names.append(declared.group(1))
            gate_open = False
            index += 1
            continue
        if not SKIPPABLE_BEFORE_ITEM.match(line):
            gate_open = False
        index += 1
    return names


class SourceTree:
    """Every `.rs` file under the scanned root, classified and line-counted."""

    def __init__(self, root: str, ignore: list[str], invocation_root: str | None = None):
        self.root = root
        # jscpd's report names a clone's file relative to wherever the scan was
        # invoked from, not necessarily SOURCE_ROOT: the wrapper runs it against
        # a `crates` argument relative to the repository root, not against an
        # absolute SOURCE_ROOT path, so a reported name can arrive prefixed with
        # `crates/...` while every key this tree builds is relative to
        # SOURCE_ROOT directly. `side_is_test` tries both roots before treating
        # a name as unseen.
        self.invocation_root = invocation_root or root
        self.ignore = ignore
        self.lines: dict[str, list[str]] = {}
        self.unreadable: set[str] = set()
        for name in self._walk():
            try:
                with open(os.path.join(root, name), encoding="utf-8", errors="replace") as fh:
                    self.lines[name] = fh.read().splitlines()
            except OSError:
                # Recorded rather than classified. A file that cannot be opened
                # has no lines to put in the production denominator and no
                # regions to classify, so every number this check reports would
                # be measured over a tree it did not actually see. The judge
                # refuses to judge instead — see `main` — because the one thing
                # a guard may never do is report a smaller percentage because it
                # could not look.
                self.unreadable.add(name)
        self.whole_file_test = self._whole_file_test()
        self.regions = {
            name: test_regions(content)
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

    def _resolve_report_name(self, name: str) -> str | None:
        """The tree key `name` refers to, or `None` if it names nothing scanned.

        Tried two ways, resolved to one absolute path each time so only a name
        that actually lands inside `SOURCE_ROOT` is accepted: first as already
        relative to `SOURCE_ROOT` (the ordinary case, and the only shape the
        hand-written test fixtures use), then as relative to
        `invocation_root` — the directory jscpd was actually run from, which a
        report name is relative to when that differs from `SOURCE_ROOT`. A name
        that resolves outside `SOURCE_ROOT` under either reading, or matches
        neither, names nothing this tree saw.
        """
        normalized = os.path.normpath(name)
        if normalized in self.lines:
            return normalized
        if os.path.isabs(name):
            return None
        absolute = os.path.normpath(os.path.join(self.invocation_root, name))
        root = os.path.normpath(self.root)
        if os.path.commonpath([absolute, root]) != root:
            return None
        relative = os.path.relpath(absolute, root)
        return relative if relative in self.lines else None

    def side_is_test(self, name: str, start: int) -> bool:
        # A clone side the walk never saw — outside the scanned root, ignored,
        # or named relative to neither known root — is production: a name is
        # not evidence of test code. An unreadable one never reaches here,
        # because the run fails before it can.
        resolved = self._resolve_report_name(name)
        if resolved is None:
            return False
        if resolved in self.whole_file_test:
            return True
        return any(
            opens <= start <= closes for opens, closes in self.regions.get(resolved, [])
        )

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
            gated = sum(
                min(closes, len(content)) - opens + 1
                for opens, closes in self.regions.get(name, [])
            )
            total += len(content) - gated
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


def visible(text: str) -> str:
    """`text` as one printable line, whatever bytes a path name carries.

    Repository paths are contributor-controlled, and this output goes straight
    into a CI log and into a Markdown fence in the job summary. A name holding a
    newline, a carriage return, a terminal escape, or a fence delimiter would
    otherwise reshape output it merely appears in. JSON's escaping is the
    familiar one and is total over control characters; the backtick is escaped
    beyond it so no name can close the fence it is printed inside.
    """
    return json.dumps(text)[1:-1].replace("`", "\\u0060")


def largest_pairs(pairs: dict[str, int], limit: int = 5) -> list[tuple[str, int]]:
    return sorted(pairs.items(), key=lambda entry: -entry[1])[:limit]


def report_pairs(pairs: dict[str, int], stream) -> None:
    for pair, lines in largest_pairs(pairs):
        print(f"  {lines:4d} lines  {visible(pair)}", file=stream)


def read_baseline(path: str) -> tuple[dict | None, str | None]:
    """The recorded baseline, or why there isn't one.

    Missing and unreadable are different answers and must not be given the same
    one. No baseline yet is an ordinary state — a fresh checkout, a new scanned
    tree — and the check reports the number and carries on. A baseline that is
    *there* and cannot be read is not: it silently disabled both ratchets, in a
    run that otherwise looked entirely successful, and the next ``--update``
    would have written over the record nobody noticed was broken. That includes
    the baseline shape recorded before absolute production lines were tracked,
    which is a migration rather than a corruption and says so.
    """
    if not os.path.exists(path):
        return None, None
    try:
        with open(path, encoding="utf-8") as fh:
            baseline = json.load(fh)
    except (OSError, json.JSONDecodeError) as error:
        return None, f"the baseline at {visible(path)} could not be read: {error}"
    try:
        percentage = float(baseline["production_percentage"])
        lines = int(baseline["production_lines"])
        # Python's JSON parser accepts NaN and Infinity, and a NaN baseline is
        # the quietest possible way to turn this ratchet off: every comparison
        # against it is false, so the verdict is "steady" whatever the
        # percentage did, in a run that reports success. A baseline that cannot
        # be compared against is not a baseline, and it goes down the same
        # present-but-unreadable path as a truncated one.
        if not math.isfinite(percentage) or percentage < 0 or lines < 0:
            raise ValueError(
                f"production_percentage {percentage} and production_lines {lines} must be "
                "finite and not negative"
            )
        return {"production_percentage": percentage, "production_lines": lines}, None
    except (KeyError, TypeError, ValueError) as error:
        return None, (
            f"the baseline at {visible(path)} is not one this check can read ({error}). "
            "A baseline recorded before absolute production lines were tracked carries no "
            "production_lines, and half a ratchet is worse than none: re-record it with "
            "scripts/duplication.sh --update and include the file in the change."
        )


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
    ceiling_text = os.environ["CEILING"]
    try:
        ceiling = float(ceiling_text)
    except ValueError as error:
        print(f"CEILING '{ceiling_text}' is not a number: {error}", file=sys.stderr)
        return 1
    # Python's float() accepts "nan" and "inf" (case-insensitively, with an
    # optional sign) as well as ordinary numbers. A NaN ceiling makes
    # `raw_percentage > ceiling` false for every measured percentage, and an
    # infinite one has no practical upper bound either — both silently turn
    # the ceiling off in a run that otherwise looks like it enforced one.
    if not math.isfinite(ceiling) or ceiling < 0:
        print(
            f"CEILING '{ceiling_text}' must be a finite, non-negative percentage",
            file=sys.stderr,
        )
        return 1
    baseline_path = os.environ["BASELINE"]
    tree = SourceTree(
        os.environ["SOURCE_ROOT"],
        [pattern for pattern in os.environ.get("IGNORE", "").splitlines() if pattern.strip()],
        os.environ.get("REPORT_ROOT") or None,
    )
    if tree.unreadable:
        listed = ", ".join(visible(name) for name in sorted(tree.unreadable))
        print(
            "these source files under "
            f"{visible(tree.root)} could not be read, so the production denominator and "
            f"the classification would both be measured over a tree this run never saw: {listed}",
            file=sys.stderr,
        )
        return 1
    report = load_report(os.environ["REPORT"])
    current, pairs = measure(report, tree)

    raw = current["raw_percentage"]
    shown = round(raw, 2)
    baseline, unreadable_baseline = read_baseline(baseline_path)
    # `--update` is the migration route out of an unreadable baseline, so it is
    # deliberately still allowed to run and re-record one.
    if unreadable_baseline is not None and not update:
        print(f"\nFAIL: {unreadable_baseline}", file=sys.stderr)
        return 1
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
    # Two ratchets, two causes, stated separately. Either can trip on its own —
    # the percentage can fall while the absolute count rises, because production
    # grew — and folding them into one sentence made the warning claim the
    # percentage rose whenever the line count had, printing the fall back as
    # `(+-1.0)`.
    causes = []
    if verdict == "rose":
        causes.append(f"production duplication rose {previous}% -> {shown}% (+{delta})")
    if absolute_rose:
        causes.append(
            "absolute production duplicate lines rose "
            f"{baseline['production_lines']} -> {current['production_lines']}"
        )
    if causes:
        print(
            f"\nWARNING: {'; '.join(causes)}. "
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
