#!/usr/bin/env python3
"""Validate that each chartered crate names only the GIWRI crates its charter allows.

Four crates carry a stated charter that a manifest line could quietly spend,
and this script is what refuses the line. The set is deliberately four rather
than the whole workspace: these are the crates whose responsibility is written
down — three by `docs/technical-spec.md`, one by `docs/engineering-rules.md` —
and a layering rule over a crate whose charter nobody has written yet would be
a guess enforced as a law. Whether `giwri-store`, `giwri-history` or
`giwri-engine` should carry a row is a later plan's question.

`giwri-threshold` is the crate that owns the operating-system boundary, and
its whole position depends on sitting *beside* `giwri-domain`, not beneath it:
the crate sits underneath every consumer, so a GIWRI type is always within one
manifest line of it, and it is exactly the property its position invites an
author to spend — the crate becomes the dumping ground its own documentation
says it must not be. A `dev-dependencies` edge is no weaker: a test that needs
GIWRI vocabulary is a test whose subject belongs in the crate that owns the
vocabulary. See `docs/engineering-rules.md`, "The operating-system boundary
has one home".

`giwri-domain`, `giwri-grammar` and `giwri-ritual` are the three crates the
2026-09-17 split chartered: recorded nouns and the canonical bytes that
identify them; the authored files as text; what a parsed Ritual means. Their
order is the whole content of that split, and it cannot be caught by
`scripts/portable-check.sh` the way `giwri-domain`'s purity is: that check
compiles for a foreign target, which refuses a pure crate depending on an
impure one, and all three of these are pure — no `std::fs`, `std::io`,
`std::process` or `std::net` anywhere in them. `giwri-domain` depending on
`giwri-grammar` would cross-compile perfectly cleanly. Only a manifest check
can refuse it.

Deliberately a real TOML parser (stdlib `tomllib`) for `alias-check.py`'s
reason: the manifests this reads name GIWRI crates in their own prose, and a
line-oriented scan would either fail on the comments or be written narrowly
enough to miss the declaration it exists to catch.

A dependency declared `{ workspace = true }` carries no package name of its
own — the name, and any `package =` redirection, live in the workspace root
manifest's `[workspace.dependencies]` table instead. This script resolves
that indirection: a member-level `package` key (unusual alongside
`workspace = true`, but not something Cargo's grammar forbids this script
from reading) overrides the workspace-level one, exactly as Cargo's own
inheritance precedence does.

Usage:
    crate-dependency-check.py <crates-directory> <workspace-manifest>

Prints one violation per line to stdout and always exits 0 — the invariant is
diagnostic, not a pass/fail signal encoded in the exit status, so that
`rules-check.sh` collecting this script's stdout can never mistake "nothing
printed" for "the manifest was evaluated and found clean" when in fact a
manifest could not be read or parsed at all: that case prints its own
violation line naming the parse failure instead of staying silent. A crate in
the table whose manifest does not exist is skipped silently — an absent crate
is not this script's finding to raise. A non-zero exit means this script
itself failed unexpectedly (a bug, not a violation), and the caller must treat
that as a hard failure rather than swallow it.
"""

from __future__ import annotations

import os
import sys
import tomllib

TABLES = ("dependencies", "dev-dependencies", "build-dependencies")

# The table: for each chartered crate, the GIWRI crates its manifest may name
# in any dependency table, and the sentence a contributor who trips the row
# reads. Each row carries its own label — the manifest path as named in the
# diagnostic — rather than deriving it from the path argument, which may be
# absolute or repo-relative depending on the caller's working directory. The
# threshold row's sentence is unchanged from when the rule was that crate's
# alone, so a contributor who already knows it sees the rule they know.
CHARTERED_CRATES = (
    (
        "giwri-domain",
        frozenset(),
        "the recorded nouns and the canonical bytes that identify them sit "
        "beneath the whole workspace and depend on no GIWRI crate, in any "
        "dependency table",
    ),
    (
        "giwri-grammar",
        frozenset({"giwri-domain"}),
        "the authored surface is parsed before any Ritual is elaborated, so "
        "this crate names giwri-domain and no other GIWRI crate",
    ),
    (
        "giwri-ritual",
        frozenset({"giwri-domain", "giwri-grammar"}),
        "what a parsed Ritual means is derived from the authored surface and "
        "the recorded nouns, so this crate names giwri-grammar and "
        "giwri-domain and no other GIWRI crate",
    ),
    (
        "giwri-threshold",
        frozenset(),
        "the operating-system boundary crate depends on no GIWRI crate, "
        "in any dependency table",
    ),
)


def resolve_package(name: str, spec: object, workspace_dependencies: dict) -> str:
    """The package name one dependency declaration resolves to."""
    if isinstance(spec, dict) and spec.get("workspace") is True:
        # `package =` on the member's own inheritance entry overrides the
        # workspace-level one, matching Cargo's own precedence.
        member_package = spec.get("package")
        if member_package is not None:
            return str(member_package)
        workspace_entry = workspace_dependencies.get(name)
        if isinstance(workspace_entry, dict):
            return str(workspace_entry.get("package", name))
        return name
    if isinstance(spec, dict):
        return str(spec.get("package", name))
    return name


def declarations(node: object, workspace_dependencies: dict, trail: tuple[str, ...] = ()):
    """Every (table path, dependency name, resolved package) the document declares."""
    if not isinstance(node, dict):
        return
    for key, value in node.items():
        if key in TABLES and isinstance(value, dict):
            for name, spec in value.items():
                package = resolve_package(name, spec, workspace_dependencies)
                yield (".".join(trail + (key,)), name, package)
        elif isinstance(value, dict):
            yield from declarations(value, workspace_dependencies, trail + (key,))


def load_toml(path: str) -> dict:
    with open(path, "rb") as handle:
        return tomllib.load(handle)


def workspace_dependencies_of(workspace_manifest_path: str) -> tuple[dict, list[str]]:
    """The `[workspace.dependencies]` table, and any violation lines from reading it."""
    try:
        workspace_manifest = load_toml(workspace_manifest_path)
    except FileNotFoundError:
        # An absent workspace manifest is not this script's finding to raise
        # — alias-check.py takes the same stance on its own manifest
        # argument. Without it, a `workspace = true` entry simply cannot be
        # resolved further than its own key name, which is the pre-existing
        # (unresolved) behavior for a manifest that predates this indirection.
        return {}, []
    except tomllib.TOMLDecodeError as error:
        return {}, [f"{workspace_manifest_path}: could not be parsed as TOML: {error}"]

    workspace_table = workspace_manifest.get("workspace")
    dependencies = (
        workspace_table.get("dependencies") if isinstance(workspace_table, dict) else None
    )
    if isinstance(dependencies, dict):
        return dependencies, []
    return {}, []


def main(argv: list[str]) -> int:
    if len(argv) != 3:
        print(
            "usage: crate-dependency-check.py <crates-directory> <workspace-manifest>",
            file=sys.stderr,
        )
        return 2

    crates_directory, workspace_manifest_path = argv[1], argv[2]

    workspace_dependencies, workspace_violations = workspace_dependencies_of(
        workspace_manifest_path
    )
    for violation in workspace_violations:
        print(violation)

    for crate, permitted, sentence in CHARTERED_CRATES:
        label = f"crates/{crate}/Cargo.toml"
        try:
            manifest = load_toml(os.path.join(crates_directory, crate, "Cargo.toml"))
        except FileNotFoundError:
            continue
        except tomllib.TOMLDecodeError as error:
            print(f"{label}: could not be parsed as TOML: {error}")
            continue

        for table, _name, package in declarations(manifest, workspace_dependencies):
            if not (package.startswith("giwri-") or package.startswith("giwri_")):
                continue
            if package in permitted:
                continue
            print(f"{label}: [{table}] names {package}; {sentence}")

    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
