#!/usr/bin/env python3
"""Validate that the boundary crate names no GIWRI crate in any dependency table.

`giwri-threshold` is the crate that owns the operating-system boundary, and
its whole position depends on sitting *beside* `giwri-domain`, not beneath it:
the crate sits underneath every consumer, so a GIWRI type is always within one
manifest line of it, and it is exactly the property its position invites an
author to spend — the crate becomes the dumping ground its own documentation
says it must not be. A `dev-dependencies` edge is no weaker: a test that needs
GIWRI vocabulary is a test whose subject belongs in the crate that owns the
vocabulary. See `docs/engineering-rules.md`, "The operating-system boundary
has one home".

Scoped to `giwri-threshold` alone, deliberately. `giwri-domain` has a
comparable property — no I/O at all — but that one is already enforced, by
`scripts/portable-check.sh` compiling for a foreign target. Whether any other
crate should carry a dependency ban is a later question and not this script's.

Deliberately a real TOML parser (stdlib `tomllib`) for `alias-check.py`'s
reason: the manifest this reads names `giwri-sandbox` and `giwri-domain` in
its own prose, and a line-oriented scan would either fail on the comments or
be written narrowly enough to miss the declaration it exists to catch.

A dependency declared `{ workspace = true }` carries no package name of its
own — the name, and any `package =` redirection, live in the workspace root
manifest's `[workspace.dependencies]` table instead. This script resolves
that indirection: a member-level `package` key (unusual alongside
`workspace = true`, but not something Cargo's grammar forbids this script
from reading) overrides the workspace-level one, exactly as Cargo's own
inheritance precedence does.

Usage:
    threshold-dependency-check.py <threshold-manifest> <workspace-manifest>

Prints one violation per line to stdout and always exits 0 — the invariant is
diagnostic, not a pass/fail signal encoded in the exit status, so that
`rules-check.sh` collecting this script's stdout can never mistake "nothing
printed" for "the manifest was evaluated and found clean" when in fact the
manifest could not be read or parsed at all: that case prints its own
violation line naming the parse failure instead of staying silent. Exits 0
(silently) when the crate manifest does not exist — an absent boundary crate
is not this script's finding to raise. A non-zero exit means this script
itself failed unexpectedly (a bug, not a violation), and the caller must treat
that as a hard failure rather than swallow it.
"""

from __future__ import annotations

import sys
import tomllib

TABLES = ("dependencies", "dev-dependencies", "build-dependencies")

# The boundary crate's manifest path, as named in the diagnostic. This script
# is invoked only against that one crate — the rule is deliberately not
# general-purpose across crates (see the module docstring) — so the label is
# fixed rather than derived from the path argument, which may be an absolute
# or repo-relative path depending on the caller's working directory.
THRESHOLD_LABEL = "crates/giwri-threshold/Cargo.toml"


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
            "usage: threshold-dependency-check.py <threshold-manifest> <workspace-manifest>",
            file=sys.stderr,
        )
        return 2

    threshold_manifest_path, workspace_manifest_path = argv[1], argv[2]

    try:
        manifest = load_toml(threshold_manifest_path)
    except FileNotFoundError:
        return 0
    except tomllib.TOMLDecodeError as error:
        print(f"{THRESHOLD_LABEL}: could not be parsed as TOML: {error}")
        return 0

    workspace_dependencies, workspace_violations = workspace_dependencies_of(
        workspace_manifest_path
    )
    for violation in workspace_violations:
        print(violation)

    for table, _name, package in declarations(manifest, workspace_dependencies):
        if package.startswith("giwri-") or package.startswith("giwri_"):
            print(
                f"{THRESHOLD_LABEL}: [{table}] names {package}; "
                "the operating-system boundary crate depends on no GIWRI crate, "
                "in any dependency table"
            )

    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
