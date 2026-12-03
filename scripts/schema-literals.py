#!/usr/bin/env python3
"""Keep the authored schema version written once in Rust test fixtures.

A Ritual or `giwri.toml` fixture declares `giwri_schema = "<version>"`. Spelled
as a literal in hundreds of tests, every version bump becomes a hand edit of
every one of them, although almost none of those tests is about the version.
The version is written once, as `giwri_grammar::schema_version!()`; fixtures
use it, or the whole line `giwri_grammar::schema_line!()`.

    convert [--root DIR] [PATH...]   rewrite literal document lines to the macros
    check   [--root DIR]             list literal document lines that remain

`convert` changes no fixture's value: every rewrite is evaluated and compared
with the literal it replaces before anything is written, and a second run
changes nothing. It refuses, for a hand edit, what it cannot rewrite safely.

`check` exits 1 when a tracked `*.rs` file still spells the current version in
a document literal outside the keep list (scripts/schema-literals.keep), 0 when
none does, and 2 when it cannot run. A root without the version macro has
nothing to check against and passes, which is the shape of the scratch
repositories scripts/rules-check.test.sh builds.

Only the Python standard library is used; run it with `python3 -I`.
"""

from __future__ import annotations

import argparse
import dataclasses
import pathlib
import re
import subprocess
import sys

VERSION_SOURCE = "crates/giwri-grammar/src/vocabulary/documents.rs"
KEEP_FILE = pathlib.Path(__file__).resolve().parent / "schema-literals.keep"
GRAMMAR_SRC = "crates/giwri-grammar/src/"
PREFIX = "giwri_grammar::"
NAMED = "giwri_schema_version"

# Format-family macros and the argument index of their format string.
FORMAT_INDEX = {
    "format": 0, "print": 0, "println": 0, "eprint": 0, "eprintln": 0,
    "panic": 0, "format_args": 0, "unreachable": 0, "todo": 0, "unimplemented": 0,
    "write": 1, "writeln": 1, "assert": 1, "debug_assert": 1,
    "assert_eq": 2, "assert_ne": 2, "debug_assert_eq": 2, "debug_assert_ne": 2,
}
# Macros whose arguments are ordinary expressions everywhere.
EXPRESSION_MACROS = {"vec", "dbg"}
# Macros with an expression only in their first argument.
FIRST_ARGUMENT_MACROS = {"matches", "assert_matches"}


class ValueMismatch(Exception):
    """A rewrite would change a literal's value."""


@dataclasses.dataclass
class Piece:
    """One string literal of a rewrite: kind is plain or raw; body is source text."""
    kind: str
    hashes: int
    body: str

    def render(self) -> str:
        if self.kind == "raw":
            fence = "#" * self.hashes
            return f'r{fence}"{self.body}"{fence}'
        return f'"{self.body}"'

    def value(self, version: str) -> str:
        return self.body if self.kind == "raw" else unescape(self.body)


@dataclasses.dataclass
class Macro:
    """`schema_line` or `schema_version`."""
    name: str

    def render(self) -> str:
        return f"{PREFIX}{self.name}!()"

    def value(self, version: str) -> str:
        if self.name == "schema_line":
            return f'giwri_schema = "{version}"\n'
        return version


@dataclasses.dataclass
class Result:
    text: str
    converted: int
    refusals: list
    kept: int = 0


class Keep:
    """Entries are `path`, `dir/`, or `path::item`, each optionally followed by `# reason`."""

    def __init__(self, entries):
        self.entries = list(entries)

    @classmethod
    def parse(cls, text: str) -> "Keep":
        entries = []
        for line in text.splitlines():
            line = line.split("#", 1)[0].strip()
            if line:
                entries.append(line)
        return cls(entries)

    @classmethod
    def load(cls) -> "Keep":
        return cls.parse(KEEP_FILE.read_text()) if KEEP_FILE.exists() else cls([])

    def keeps(self, path: str, items) -> bool:
        for entry in self.entries:
            if "::" in entry:
                entry_path, item = entry.split("::", 1)
                if entry_path == path and item in items:
                    return True
            elif entry.endswith("/"):
                if path.startswith(entry):
                    return True
            elif entry == path:
                return True
        return False


_ESCAPES = {"n": "\n", "t": "\t", "r": "\r", "0": "\0", "\\": "\\", '"': '"', "'": "'"}


def unescape(body: str) -> str:
    """The value of a Rust plain string literal's body, continuations included."""
    out, i = [], 0
    while i < len(body):
        c = body[i]
        if c != "\\":
            out.append(c)
            i += 1
            continue
        nxt = body[i + 1]
        if nxt == "\n":
            i += 2
            while i < len(body) and body[i] in " \t\n\r":
                i += 1
        elif nxt == "x":
            out.append(chr(int(body[i + 2:i + 4], 16)))
            i += 4
        elif nxt == "u":
            close = body.index("}", i)
            out.append(chr(int(body[i + 3:close], 16)))
            i = close + 1
        else:
            out.append(_ESCAPES[nxt])
            i += 2
    return "".join(out)


@dataclasses.dataclass
class Literal:
    start: int
    end: int
    kind: str  # plain, raw, byte
    hashes: int
    body_start: int
    body_end: int
    frame: list  # copy of the bracket stack at the literal
    items: tuple
    attribute: bool
    followed_by: str


@dataclasses.dataclass
class Frame:
    opener: str
    callee: str | None
    is_macro: bool
    argument: int = 0
    open_at: int = 0
    attribute: bool = False


def lex(text: str):
    """Yield every string literal with the context the rewrite rules need."""
    i, n = 0, len(text)
    stack: list[Frame] = []
    recent: list[tuple[str, str]] = []  # (kind, value) of the last few tokens
    items: list[tuple[str, int]] = []   # (name, depth) of enclosing fn bodies
    pending_fn: str | None = None
    const_item: tuple[str, int] | None = None
    pending_const = False

    def ident_before() -> tuple[str | None, bool]:
        if len(recent) >= 2 and recent[-1] == ("punct", "!") and recent[-2][0] == "ident":
            return recent[-2][1], True
        if recent and recent[-1][0] == "ident":
            return recent[-1][1], False
        return None, False

    while i < n:
        c = text[i]
        if text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j
            continue
        if text.startswith("/*", i):
            depth, j = 1, i + 2
            while j < n and depth:
                if text.startswith("/*", j):
                    depth, j = depth + 1, j + 2
                elif text.startswith("*/", j):
                    depth, j = depth - 1, j + 2
                else:
                    j += 1
            i = j
            continue
        word_boundary = i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")
        raw = None
        if word_boundary:
            for prefix in ("br", "r"):
                if text.startswith(prefix, i):
                    k = i + len(prefix)
                    hashes = 0
                    while k < n and text[k] == "#":
                        hashes, k = hashes + 1, k + 1
                    if k < n and text[k] == '"':
                        raw = (prefix, hashes, k)
                    break
        if raw or c == '"' or (word_boundary and text.startswith('b"', i)):
            if raw:
                prefix, hashes, quote = raw
                close = text.find('"' + "#" * hashes, quote + 1)
                body_start, body_end, end = quote + 1, close, close + 1 + hashes
                kind = "byte" if prefix == "br" else "raw"
            else:
                hashes = 0
                quote = i + (1 if c == "b" else 0)
                j = quote + 1
                while text[j] != '"':
                    j += 2 if text[j] == "\\" else 1
                body_start, body_end, end = quote + 1, j, j + 1
                kind = "byte" if c == "b" else "plain"
            rest = text[end:].lstrip()
            names = tuple(name for name, _ in items) + ((const_item[0],) if const_item else ())
            yield Literal(i, end, kind, hashes, body_start, body_end,
                          [dataclasses.replace(f) for f in stack], names,
                          any(f.attribute for f in stack), rest[:2])
            recent.append(("literal", ""))
            i = end
            continue
        if c == "'":
            if i + 1 < n and text[i + 1] == "\\":
                i = text.index("'", i + 3) + 1
                recent.append(("literal", ""))
                continue
            if i + 2 < n and text[i + 2] == "'":
                i += 3
                recent.append(("literal", ""))
                continue
            i += 1
            continue
        if c.isalpha() or c == "_":
            j = i
            while j < n and (text[j].isalnum() or text[j] == "_"):
                j += 1
            word = text[i:j]
            if recent and recent[-1] == ("ident", "fn"):
                pending_fn = word
            if pending_const and const_item is None:
                const_item = (word, len(stack))
                pending_const = False
            if word in ("const", "static"):
                pending_const = True
            recent.append(("ident", word))
            i = j
            continue
        if c in "([{":
            callee, is_macro = ident_before()
            attribute = c == "[" and bool(recent) and recent[-1] == ("punct", "#")
            if c == "[" and len(recent) >= 2 and recent[-1] == ("punct", "!") and recent[-2] == ("punct", "#"):
                attribute = True
            stack.append(Frame(c, callee, is_macro, 0, i, attribute))
            if c == "{" and pending_fn is not None:
                items.append((pending_fn, len(stack)))
                pending_fn = None
            recent.append(("open", c))
            i += 1
            continue
        if c in ")]}":
            if stack:
                if c == "}" and items and items[-1][1] == len(stack):
                    items.pop()
                stack.pop()
            recent.append(("close", c))
            i += 1
            continue
        if c == ",":
            if stack:
                stack[-1].argument += 1
            recent.append(("punct", ","))
            i += 1
            continue
        if c == ";":
            if const_item is not None and const_item[1] == len(stack):
                const_item = None
            pending_const = False
            pending_fn = None
            recent.append(("punct", ";"))
            i += 1
            continue
        if not c.isspace():
            recent.append(("punct", c))
            if len(recent) > 8:
                del recent[:-8]
        i += 1


def production_region_end(path: str, text: str) -> int:
    """The offset where test code begins, by rules-check.sh's rule."""
    name = path.rsplit("/", 1)[-1]
    if name == "tests.rs" or "/tests/" in f"/{path}":
        return 0
    match = re.search(r"(?m)^#\[cfg\(test\)\]", text)
    return match.start() if match else len(text)


def document_pattern(version: str, kind: str) -> str:
    quote = '\\"' if kind == "plain" else '"'
    return f"giwri_schema = {quote}{version}{quote}"


def closing_paren(text: str, frame: Frame) -> int:
    """The offset of the `)` closing a macro call opened at frame.open_at."""
    depth, i = 0, frame.open_at
    spans = [(lit.start, lit.end) for lit in lex(text)]
    span_index = 0
    while i < len(text):
        while span_index < len(spans) and spans[span_index][1] <= i:
            span_index += 1
        if span_index < len(spans) and spans[span_index][0] <= i < spans[span_index][1]:
            i = spans[span_index][1]
            continue
        ch = text[i]
        if ch in "([{":
            depth += 1
        elif ch in ")]}":
            depth -= 1
            if depth == 0:
                return i
        i += 1
    raise ValueError("unbalanced macro call")


def verify_rewrite(old_source: str, pieces, version: str, named: bool = False) -> None:
    """Raise ValueMismatch unless the pieces evaluate to the old literal's value."""
    old = list(_parse_literal_source(old_source))
    old_value = old[0].value(version)
    if named:
        new_value = pieces[0].value(version).replace("{" + NAMED + "}", version)
    else:
        new_value = "".join(piece.value(version) for piece in pieces)
    if new_value != old_value:
        raise ValueMismatch(f"rewrite changes {old_value!r} to {new_value!r}")


def _parse_literal_source(source: str):
    if source.startswith("r"):
        hashes = len(source) - len(source[1:].lstrip("#")) - 1
        yield Piece("raw", hashes, source[2 + hashes:len(source) - 1 - hashes])
    else:
        yield Piece("plain", 0, source[1:-1])


def split_pieces(literal: Literal, text: str, version: str):
    """Rules 3 and 4: the replacement pieces for a literal used as a value."""
    body = text[literal.body_start:literal.body_end]
    kind, hashes = literal.kind, literal.hashes
    pattern = document_pattern(version, kind)
    newline = "\\n" if kind == "plain" else "\n"
    lead = ""
    for candidate in ("\n", "\\n") if kind == "plain" else ("\n",):
        if body.startswith(candidate + pattern):
            lead = candidate
            break
    line = pattern + newline
    if body[len(lead):].startswith(line) or (kind == "plain" and body[len(lead):].startswith(pattern + "\n")):
        line_len = len(pattern) + (len(newline) if body[len(lead):].startswith(line) else 1)
        rest = body[len(lead) + line_len:]
        pieces = []
        if lead:
            pieces.append(Piece("plain", 0, "\\n"))
        pieces.append(Macro("schema_line"))
        if rest:
            pieces.append(Piece(kind, hashes, rest))
        return pieces
    at = body.index(pattern)
    version_at = at + len("giwri_schema = ") + (2 if kind == "plain" else 1)
    before, after = body[:version_at], body[version_at + len(version):]
    pieces = []
    if before:
        pieces.append(Piece(kind, hashes, before))
    pieces.append(Macro("schema_version"))
    if after:
        pieces.append(Piece(kind, hashes, after))
    return pieces


def render(pieces) -> str:
    return ", ".join(piece.render() for piece in pieces)


def classify(literal: Literal, path: str, text: str, production_end: int):
    """The rule for one literal, or a refusal reason."""
    if literal.kind == "byte":
        return "refuse", "a byte string"
    if literal.attribute:
        return "refuse", "a literal inside an attribute"
    if path.startswith(GRAMMAR_SRC) and literal.start < production_end:
        return "refuse", "grammar-crate production code, where giwri_grammar:: does not resolve"
    frame = literal.frame[-1] if literal.frame else None
    if frame and frame.is_macro:
        callee = frame.callee
        if callee in FORMAT_INDEX:
            if frame.argument == FORMAT_INDEX[callee]:
                return "format", frame
            return "value", None
        if callee == "concat":
            return "concat", frame
        if callee in EXPRESSION_MACROS:
            return "value", None
        if callee in FIRST_ARGUMENT_MACROS and frame.argument == 0:
            return "value", None
        return "refuse", f"an argument of {callee}! that may need a literal"
    if literal.followed_by.startswith("=>") or literal.followed_by.startswith("|"):
        return "refuse", "a match pattern"
    return "value", None


def convert_source(path: str, text: str, version: str, keep: Keep) -> Result:
    """Rewrite every unkept current-version document literal in one file."""
    production_end = production_region_end(path, text)
    edits = []  # (start, end, replacement)
    refusals = []
    kept = 0
    for literal in lex(text):
        body = text[literal.body_start:literal.body_end]
        kind = "plain" if literal.kind in ("plain", "byte") else "raw"
        if document_pattern(version, kind) not in body:
            continue
        if keep.keeps(path, literal.items):
            kept += 1
            continue
        line = text.count("\n", 0, literal.start) + 1
        rule, detail = classify(literal, path, text, production_end)
        source = text[literal.start:literal.end]
        if rule == "refuse":
            refusals.append((line, detail))
            continue
        if rule == "format":
            if re.search(r"\{\d", body) or NAMED in body:
                refusals.append((line, "a format string with positional indices or the name already used"))
                continue
            new_body = body.replace(document_pattern(version, kind),
                                    document_pattern("{" + NAMED + "}", kind))
            new_piece = Piece(kind, literal.hashes, new_body)
            verify_rewrite(source, [new_piece], version, named=True)
            close = closing_paren(text, detail)
            back = close
            while text[back - 1].isspace():
                back -= 1
            argument = f"{NAMED} = {PREFIX}SCHEMA_VERSION"
            if text[back - 1] == ",":
                insertion = (back, back, f" {argument},")
            else:
                insertion = (back, back, f", {argument}")
            edits.append((literal.start, literal.end, new_piece.render()))
            edits.append(insertion)
            continue
        pieces = split_pieces(literal, text, version)
        verify_rewrite(source, pieces, version)
        if rule == "concat" or (len(pieces) == 1):
            replacement = render(pieces)
        else:
            replacement = f"concat!({render(pieces)})"
        edits.append((literal.start, literal.end, replacement))
    converted = sum(1 for start, end, _ in edits if end > start)
    for start, end, replacement in sorted(edits, key=lambda edit: (edit[0], edit[1]), reverse=True):
        text = text[:start] + replacement + text[end:]
    return Result(text, converted, refusals, kept)


def read_version(root: pathlib.Path) -> str | None:
    """The version `schema_version!` expands to under root, or None."""
    source = pathlib.Path(root) / VERSION_SOURCE
    if not source.is_file():
        return None
    match = re.search(r'macro_rules!\s*schema_version\s*\{\s*\(\)\s*=>\s*\{\s*"([^"]+)"',
                      source.read_text())
    return match.group(1) if match else None


def tracked_rust(root: pathlib.Path) -> list[str]:
    listing = subprocess.run(["git", "-C", str(root), "ls-files", "-z", "--", "*.rs"],
                             check=True, capture_output=True, text=True).stdout
    return sorted(path for path in listing.split("\0") if path)


def check(root: pathlib.Path, keep: Keep):
    """(version or None, violations) for every tracked Rust file under root."""
    version = read_version(root)
    if version is None:
        return None, []
    violations = []
    for path in tracked_rust(root):
        file = pathlib.Path(root) / path
        if not file.is_file():
            continue
        text = file.read_text()
        if version not in text:
            continue
        for literal in lex(text):
            body = text[literal.body_start:literal.body_end]
            kind = "plain" if literal.kind in ("plain", "byte") else "raw"
            if document_pattern(version, kind) in body and not keep.keeps(path, literal.items):
                line = text.count("\n", 0, literal.start) + 1
                violations.append(
                    f"{path}:{line}: hard-coded giwri_schema {version}; use "
                    "giwri_grammar::schema_line!() (scripts/schema-literals.py convert)")
    return version, violations


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("mode", choices=["convert", "check"])
    parser.add_argument("--root", default=None)
    parser.add_argument("paths", nargs="*")
    args = parser.parse_args(argv)
    root = pathlib.Path(args.root) if args.root else pathlib.Path(
        subprocess.run(["git", "rev-parse", "--show-toplevel"], check=True,
                       capture_output=True, text=True).stdout.strip())
    keep = Keep.load()
    if args.mode == "check":
        version, violations = check(root, keep)
        if version is None:
            print("schema-literals: no schema_version! macro under the root; nothing to check")
            return 0
        for violation in violations:
            print(violation)
        return 1 if violations else 0
    version = read_version(root)
    if version is None:
        print(f"schema-literals: no schema_version! macro in {VERSION_SOURCE}", file=sys.stderr)
        return 2
    results = {}
    try:
        for path in args.paths or tracked_rust(root):
            file = root / path
            text = file.read_text()
            if version not in text:
                continue
            results[path] = (file, convert_source(path, text, version, keep))
    except ValueMismatch as error:
        print(f"schema-literals: {path}: {error}; nothing was written", file=sys.stderr)
        return 2
    converted = 0
    refused = 0
    for path, (file, result) in results.items():
        if result.converted:
            file.write_text(result.text)
            converted += result.converted
        for line, reason in result.refusals:
            refused += 1
            print(f"{path}:{line}: refused ({reason}); convert by hand")
    print(f"schema-literals: converted {converted} literal(s) in "
          f"{sum(1 for _, r in results.values() if r.converted)} file(s); {refused} refused")
    return 1 if refused else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
