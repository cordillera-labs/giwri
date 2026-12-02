#!/usr/bin/env python3
"""Judge a jscpd report: the marker obligation, a ceiling, and a recorded baseline.

This is the verdict stage of the duplication check. It runs no scan of its own,
so every outcome is exercisable from a hand-written report over a scratch source
tree (see ``scripts/duplication.test.sh``). ``scripts/duplication.sh`` is the
wrapper that produces the report and calls this.

**The obligation.** Every occurrence of a production clone — both sides of every
record with at least one non-test side — must be covered by a
``// clone-accepted: <reason>`` marker in its file (``CLONE_MARKER``, the one
home of the spelling). A marker covers the scope it heads: from its own line
through the closing brace of the first ``{`` at or after it, at any distance,
so a marker anywhere in the doc/attribute block above a function, impl, or
block covers every occurrence touching that item. Coverage is intersection of
the reported span with that range, because the scanner rounds spans outward to
whole lines and a record can start above the marker. Three findings fail the
run: an **untriaged** occurrence (no marker covers it), an **empty** marker
(nothing after the colon), and a **stale** marker (its range touches no
occurrence of any record — the copy it explained is gone; remove the line).
Test-only records never oblige a marker, but their occurrences do keep a marker
from being stale. A clone is not a defect; the check asks that the reason stand
beside the code.

**Two aggregate lines besides.** The **ceiling** fails the check. The
**baseline** recorded in ``scripts/duplication-baseline.json`` is the second
line: any rise in absolute production duplicate lines fails even far under the
ceiling, so copy-paste creep is a sequence of deliberate decisions (each
recorded with ``--update``) rather than something nobody ever said yes to. A
rise of the percentage alone, with no new duplicate line, is only warned about.
A fall asks to be locked in. The ratchet turns one way: ``--update`` refuses
to record a number the check does not accept, and refuses while any occurrence
is untriaged or any marker is stale or empty — nothing is locked in over an
undecided clone.

The ceiling binds the **production** percentage. Most of this workspace's
duplicated mass is test-gated fixture prose, where parallel spellings are what
make each test readable on its own; the total, the clone count, and the
test-clone mass are always reported, but only production clones are gated.

**Python, decided (2026-09-07).** This judge holds blocking authority in the
pre-commit hook and in CI, and the trade was revisited at that moment as the
earlier docstring said it would be. The marker obligation added a line regex
and a ``scope_end`` range pass over files the judge already opens — no
tokenizer, no clone identity — so the report analysis stays Python, the
repository's accepted shape for dev tooling that is not the bottleneck
(``scripts/complexity.sh`` set the precedent). It is not "milliseconds":
measured on the workspace at ``7247f20`` (2026-09-07), the jscpd scan is
~0.5 s and this judge ~3.5 s of ``duplication.sh``'s ~4.2 s, down from ~6.9 s
before each file's stripped projection was computed once and cached on
``SourceTree`` (it was recomputed three times). The remaining cost is
``strip_non_code`` over ~80 000 lines; a Rust judge would be a whole crate
(build, deny policy, compile time inside the check) to save three seconds of a
hook whose harness costs more.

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
                 must therefore also leave the production denominator; markers
                 in ignored files are neither counted nor stale, and a reported
                 occurrence in one is not obliged

    --update           re-record the baseline from this run
    --marker-pattern   print the scanner's --ignore-pattern for marker lines
                       and exit; the wrapper asks this rather than spelling
                       the lexeme a second time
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

# The clone-accepted marker: the ONE home of its spelling. A marker is a raw
# source line — a whole line, read before comments are blanked — that is a
# line comment carrying the token; group 1 is the reason, which must be
# non-empty once trimmed. `\s*` cannot consume a third `/` or a `!`, so `///`
# and `//!` lines are not markers by construction, and neither is the token
# trailing code on a line. The scanner is told to look through exactly these
# lines: `scripts/duplication.sh` obtains its `--ignore-pattern` from this
# expression via `--marker-pattern` (below), so scanner and judge cannot drift
# apart on which lines are markers.
CLONE_MARKER = re.compile(r"^\s*//\s*clone-accepted:(.*)$")


def scanner_marker_pattern() -> str:
    """The marker lexeme as jscpd's `--ignore-pattern` wants it.

    jscpd applies the pattern to the whole file text, so it needs the multiline
    flag for `^` and `$` to mean line boundaries; a bare `^` anchors to the
    file start and drops nothing, silently. Measured on jscpd 5.1.1 and pinned
    by the real-scan test in `scripts/duplication.test.sh`.
    """
    return "(?m)" + CLONE_MARKER.pattern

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


def test_regions(code_lines: list[str]) -> list[tuple[int, int]]:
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

    `code_lines` is the file's lexically stripped projection ([`strip_non_code`]),
    computed once per file by `SourceTree` and shared with every other reader.
    """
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


def gated_module_declarations(code_lines: list[str], gated_only: bool) -> list[str]:
    """Module names this file declares as separate files.

    With `gated_only`, only those a test gate stands over — the shape that makes
    a whole other file test code (`#[cfg(test)] mod runtime_fixture;`). Inside a
    file that is already test code, every module it declares is test code too,
    gate or no gate, so the caller asks for all of them.

    `code_lines` is the file's stripped projection, as for `test_regions`.
    """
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


class Marker:
    """One `clone-accepted:` line and the scope range it covers.

    The range runs from the marker line through `scope_end` of the first `{`
    at or after it in the stripped projection — at any distance, because a
    reported span can start inside a multi-line signature whose body brace is
    a dozen lines below the doc block the marker sits in. A marker followed by
    no `{` anywhere in the file heads nothing (`range` is `None`) and is
    stale. Lines are 1-based and inclusive, as the report's are.
    """

    def __init__(self, line: int, text: str, reason: str, range_: tuple[int, int] | None):
        self.line = line
        self.text = text
        self.reason = reason
        self.range = range_

    def covers(self, start: int, end: int) -> bool:
        """Whether a reported span (1-based, inclusive) intersects this range.

        Intersection rather than containment: whole-line rounding puts the
        start of a record above the marker when the shared run begins on the
        marker's own line, and a marker that could not cover that record could
        cover nothing at the exact-floor case.
        """
        if self.range is None or not self.reason:
            return False
        return self.range[0] <= end and start <= self.range[1]


def read_markers(raw_lines: list[str], code_lines: list[str]) -> list[Marker]:
    """Every marker in a file, read from the RAW lines.

    `strip_non_code` blanks every comment to spaces, so the projection holds
    no marker ever; the lexeme reads the raw line, and only the anchor is
    computed over the projection, where a `{` inside a string or comment
    cannot open a scope.
    """
    markers: list[Marker] = []
    for index, raw in enumerate(raw_lines):
        found = CLONE_MARKER.match(raw)
        if not found:
            continue
        opens = next((at for at in range(index, len(code_lines)) if "{" in code_lines[at]), None)
        range_ = None if opens is None else (index + 1, scope_end(code_lines, opens) + 1)
        markers.append(Marker(index + 1, raw.strip(), found.group(1).strip(), range_))
    return markers


class SourceTree:
    """Every `.rs` file under the scanned root, classified and line-counted.

    Each file is read once and its stripped projection computed once, here;
    the test classifier, the module-declaration walk, and the marker anchors
    all read that one projection.
    """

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
        self.code: dict[str, list[str]] = {}
        self.markers: dict[str, list[Marker]] = {}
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
        for name, content in self.lines.items():
            self.code[name] = strip_non_code("\n".join(content)).split("\n")
            self.markers[name] = read_markers(content, self.code[name])
        self.whole_file_test = self._whole_file_test()
        self.regions = {
            name: test_regions(code)
            for name, code in self.code.items()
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
            for child in self._resolve(name, gated_module_declarations(self.code[name], True)):
                if child not in found:
                    found.add(child)
                    pending.append(child)
        while pending:
            name = pending.pop()
            code = self.code.get(name)
            if code is None:
                continue
            for child in self._resolve(name, gated_module_declarations(code, False)):
                if child not in found:
                    found.add(child)
                    pending.append(child)
        return found

    def _resolve(self, parent: str, module_names: list[str]) -> list[str]:
        """Where a `mod name;` declaration's file actually lives."""
        directory = os.path.dirname(parent)
        stem = os.path.basename(parent)[: -len(".rs")]
        # `foo/mod.rs` and `lib.rs`/`main.rs` declare children of their own
        # directory; any other `foo.rs` declares children in `foo/`, never
        # beside itself.
        bases = [directory] if stem in ("mod", "lib", "main") else [
            os.path.join(directory, stem)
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

    def covered(self, name: str, start: int, end: int) -> bool:
        """Whether some marker in `name` (a tree key) covers the span."""
        return any(marker.covers(start, end) for marker in self.markers.get(name, []))

    def first_code_line(self, name: str, start: int, end: int) -> str:
        """The first non-blank raw line of the span, for the reader."""
        for raw in self.lines[name][start - 1 : end]:
            if raw.strip():
                return raw.strip()
        return ""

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


class Triage:
    """Every production clone occurrence against every marker, both ways.

    An occurrence is one side of one record: `(file, start, end)`, distinct
    across records, so an occurrence two records share (three copies chain to
    the first) is obliged once. Obliged occurrences are both sides of every
    record with at least one production side — `measure()`'s classifier, read
    per side — that name a file this tree read. A side the walk never saw
    (ignored, or named relative to neither root) is not obliged: no file the
    judge read could carry its marker, and the wrapper hands the same ignore
    list to the scanner, so through the wrapper such a side never arrives. A
    test-only record's occurrences are never obliged, but they do keep a
    marker from being stale: the predicate is one predicate, read both ways.
    """

    def __init__(self, report: dict, tree: SourceTree):
        self.tree = tree
        # (file, start, end) -> {"test": bool, "siblings": [(name, start, end)]}
        self.obliged: dict[tuple[str, int, int], dict] = {}
        touched: dict[str, list[tuple[int, int]]] = {}
        for clone in report.get("duplicates", []):
            sides = []
            for side in (clone["firstFile"], clone["secondFile"]):
                resolved = tree._resolve_report_name(side["name"])
                is_test = tree.side_is_test(side["name"], side["start"])
                sides.append((side["name"], resolved, side["start"], side["end"], is_test))
                if resolved is not None:
                    touched.setdefault(resolved, []).append((side["start"], side["end"]))
            if all(is_test for _, _, _, _, is_test in sides):
                continue
            for name, resolved, start, end, is_test in sides:
                if resolved is None:
                    continue
                entry = self.obliged.setdefault((resolved, start, end), {"test": is_test, "siblings": []})
                for other_name, other_resolved, other_start, other_end, _ in sides:
                    if (other_name, other_start, other_end) != (name, start, end):
                        entry["siblings"].append((other_name, other_resolved, other_start, other_end))
        self.untriaged = sorted(
            key for key in self.obliged if not tree.covered(*key)
        )
        self.empty: list[tuple[str, Marker]] = []
        self.stale: list[tuple[str, Marker]] = []
        for name, markers in sorted(tree.markers.items()):
            spans = touched.get(name, [])
            for marker in markers:
                if not marker.reason:
                    self.empty.append((name, marker))
                elif not any(marker.covers(start, end) for start, end in spans):
                    self.stale.append((name, marker))

    def clean(self) -> bool:
        return not (self.untriaged or self.empty or self.stale)

    def headline(self) -> str:
        parts = []
        if self.untriaged:
            count = len(self.untriaged)
            parts.append(
                f"{count} production clone occurrence{'s have' if count != 1 else ' has'} "
                "no clone-accepted marker"
            )
        for label, found in (("stale", self.stale), ("empty", self.empty)):
            if found:
                count = len(found)
                parts.append(f"{count} marker{'s are' if count != 1 else ' is'} {label}")
        return "; ".join(parts) + "."

    def summary(self) -> str:
        count = len(self.obliged)
        if count == 0:
            return "0 production clone occurrences"
        return f"{count} production clone occurrence{'s' if count != 1 else ''}, all marked"

    def sibling_status(self, resolved: str | None, start: int, end: int, is_test: bool) -> str:
        if resolved is None:
            status = "not scanned"
        else:
            status = "marked" if self.tree.covered(resolved, start, end) else "untriaged"
        return f"({status}, test-gated)" if is_test else f"({status})"

    def report(self, stream) -> None:
        """The findings, in the order the reader needs them."""
        tree = self.tree
        if self.untriaged:
            print("\n  untriaged", file=stream)
            for name, start, end in self.untriaged:
                entry = self.obliged[(name, start, end)]
                gated = " (test-gated)" if entry["test"] else ""
                print(f"    {end - start:4d} lines  {visible(name)}:{start}-{end}{gated}", file=stream)
                siblings = []
                for other_name, other_resolved, other_start, other_end in entry["siblings"]:
                    other_test = tree.side_is_test(other_name, other_start)
                    siblings.append(
                        f"{visible(other_name)}:{other_start}-{other_end} "
                        f"{self.sibling_status(other_resolved, other_start, other_end, other_test)}"
                    )
                print(f"              clone of {(',' + chr(10) + ' ' * 23).join(siblings)}", file=stream)
                first = tree.first_code_line(name, start, end)
                if first:
                    print(f"              {visible(first)}", file=stream)
        if self.stale:
            print("\n  stale", file=stream)
            for name, marker in self.stale:
                print(f"    {visible(name)}:{marker.line}  {visible(marker.text)}", file=stream)
                print(
                    "              no clone touches the item this marker heads; remove the marker.",
                    file=stream,
                )
        if self.empty:
            print("\n  empty", file=stream)
            for name, marker in self.empty:
                print(f"    {visible(name)}:{marker.line}  {visible(marker.text)}", file=stream)
                print(
                    "              nothing follows the colon; a marker without a reason covers nothing.",
                    file=stream,
                )
        print(TRIAGE_GUIDANCE, file=stream)


# Owner direction on tone: a clone is not a defect. The moves are peers;
# extraction is first only because it needs no marker.
TRIAGE_GUIDANCE = """
A clone is not a defect. Two sites that read alike are often the clearer
design — interface and protocol boilerplate especially, where the shared
abstraction would be harder to reason about than the repetition. What this
check asks is that the reason stand beside the code, not that the clone go away.

For each occurrence, one of:
  extract the shared part, if an abstraction really is clearer;
  add, above the enclosing function or impl:  // clone-accepted: <why this copy is the better design>
  add an ignore path in scripts/duplication.sh when a whole file is parallel by design,
    as in a conformance harness.
Then re-run. A reason is required; "accepted" alone is not one."""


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
    if "--marker-pattern" in argv[1:]:
        print(scanner_marker_pattern())
        return 0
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
    triage = Triage(report, tree)
    if triage.clean():
        print(triage.summary())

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
        if not triage.clean():
            # Nothing is locked in over an undecided clone: a baseline names a
            # state the check accepts, and an untriaged occurrence, a stale
            # marker, or an empty one is not part of any such state.
            print(
                f"\nFAIL: {triage.headline()} The baseline is NOT re-recorded.",
                file=sys.stderr,
            )
            triage.report(sys.stderr)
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
        if not triage.clean():
            print(f"\nFAIL: {triage.headline()}", file=sys.stderr)
            triage.report(sys.stderr)
        return 1

    if not triage.clean():
        print(f"\nFAIL: {triage.headline()}", file=sys.stderr)
        triage.report(sys.stderr)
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
    # grew, and the percentage can rise with no new copy, because production
    # shrank. Any absolute rise fails, however far under the ceiling, so every
    # copied line is a deliberate, recorded decision; a percentage rise alone
    # adds no copy and is only warned about.
    if absolute_rose:
        print(
            "\nFAIL: absolute production duplicate lines rose "
            f"{baseline['production_lines']} -> {current['production_lines']}.\n"
            "The largest duplicated pairs:",
            file=sys.stderr,
        )
        report_pairs(pairs, sys.stderr)
        print(
            "\nIf the new copy wants extracting, extract it. If the two sites really will\n"
            "diverge, keep them and record the rise deliberately:\n"
            "  scripts/duplication.sh --update\n"
            "so the next rise is measured from here.",
            file=sys.stderr,
        )
        return 1
    if verdict == "rose":
        print(
            f"\nWARNING: production duplication rose {previous}% -> {shown}% (+{delta}). "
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
