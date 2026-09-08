#!/usr/bin/env python3
"""Validate the workspace's canonical/alias platform-crate dependency pair.

The platform crate is declared twice in the root workspace manifest on purpose:
`giwri-engine` is the generic executor and its vocabulary rule keeps its sources
clear of every provider ecosystem's physical model, which the platform crate's
own name collides with, so that one crate names it `posix` instead. Cargo cannot
inherit a workspace dependency under a second key, so the alias has to be a
second declaration — and two declarations of one package can drift apart in
version, or resolve from a different source entirely, without Cargo noticing
either. This script holds the two declarations to one package, at one version,
from crates.io only, which is exactly the invariant Cargo does not enforce on
its own (it unions features across the two edges, because it is one package).

Deliberately a real TOML parser (stdlib `tomllib`) rather than a line-oriented
scan: a scanner anchored to specific formatting either rejects a validly
reformatted manifest or, worse, can be walked past by an unrelated same-named
key in another table, braces inside a comment or string, or leading
indentation. None of those are meaningful to TOML, so none of them should be
meaningful here either.

Usage:
    alias-check.py <path-to-Cargo.toml>

Prints one violation per line to stdout and exits 1 when any are found. Exits 0
(silently) when the manifest is sound, and also when the manifest does not
exist — an absent manifest is not this script's finding to raise.
"""

from __future__ import annotations

import sys
import tomllib

CANONICAL_KEY = "nix"
ALIAS_KEY = "posix"
REQUIRED_PACKAGE = "nix"

# Cargo source selectors. Any of these on either declaration means the
# dependency does not resolve purely from its name and version on crates.io,
# which is the one resolution this check can compare between the two edges.
SOURCE_KEYS = ("git", "path", "branch", "tag", "rev", "registry")


def resolved_package(name: str, entry: object) -> str:
    """The package name a workspace dependency entry resolves to."""
    if isinstance(entry, dict):
        package = entry.get("package")
        if package is not None:
            return str(package)
    return name


def resolved_version(entry: object) -> str | None:
    """The version string a workspace dependency entry declares, if any."""
    if isinstance(entry, dict):
        version = entry.get("version")
        return str(version) if version is not None else None
    if isinstance(entry, str):
        return entry
    return None


def pinned_source_keys(entry: object) -> list[str]:
    """Which Cargo source selectors, if any, this entry sets."""
    if not isinstance(entry, dict):
        return []
    return [key for key in SOURCE_KEYS if key in entry]


def check(manifest: dict) -> list[str]:
    """The violations in one parsed Cargo.toml, in a stable, readable order."""
    violations: list[str] = []

    workspace = manifest.get("workspace")
    dependencies = workspace.get("dependencies") if isinstance(workspace, dict) else None
    if not isinstance(dependencies, dict):
        violations.append("Cargo.toml: the [workspace.dependencies] table is missing")
        return violations

    canonical = dependencies.get(CANONICAL_KEY)
    alias = dependencies.get(ALIAS_KEY)

    if canonical is None:
        violations.append(
            f"Cargo.toml: the canonical '{CANONICAL_KEY}' workspace dependency is missing its declaration"
        )
    if alias is None:
        violations.append(
            f"Cargo.toml: the '{ALIAS_KEY}' workspace dependency alias is missing its declaration"
        )
    if canonical is None or alias is None:
        return violations

    # The canonical key has no reason to redirect its own package, but nothing
    # in TOML stops it from spelling one: `package =` is valid on any
    # workspace dependency, including one whose key already names the
    # package. Left unchecked, that redirection changes what the `nix` key
    # resolves to while the alias's own package/version comparison still
    # lines up against it, so the drift this check exists to catch would slip
    # through on the canonical side instead.
    canonical_package = resolved_package(CANONICAL_KEY, canonical)
    if canonical_package != REQUIRED_PACKAGE:
        violations.append(
            f"Cargo.toml: the canonical '{CANONICAL_KEY}' workspace dependency must resolve to "
            f"package '{REQUIRED_PACKAGE}', not '{canonical_package}'"
        )

    alias_package = resolved_package(ALIAS_KEY, alias)
    if alias_package != REQUIRED_PACKAGE:
        violations.append(
            f"Cargo.toml: the '{ALIAS_KEY}' workspace dependency must stay an alias of the "
            f"'{REQUIRED_PACKAGE}' package, not '{alias_package}'"
        )

    canonical_version = resolved_version(canonical)
    alias_version = resolved_version(alias)
    if not canonical_version or canonical_version != alias_version:
        violations.append(
            f"Cargo.toml: '{CANONICAL_KEY}' ({canonical_version or 'absent'}) and its "
            f"'{ALIAS_KEY}' alias ({alias_version or 'absent'}) must name one version"
        )

    # A same-version, same-package declaration can still resolve a different
    # package into the workspace if either side pins a source: crates.io is
    # not the only place a crate named `nix` at version `0.31` could come
    # from. Reject any source selector on either edge, so the pair can only
    # ever mean "the same crates.io release, twice."
    for key, entry in ((CANONICAL_KEY, canonical), (ALIAS_KEY, alias)):
        for field in pinned_source_keys(entry):
            violations.append(
                f"Cargo.toml: the '{key}' workspace dependency must not pin a source "
                f"('{field}' is set) — only a crates.io version is allowed"
            )

    return violations


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print("usage: alias-check.py <path-to-Cargo.toml>", file=sys.stderr)
        return 2

    try:
        with open(argv[1], "rb") as manifest_file:
            manifest = tomllib.load(manifest_file)
    except FileNotFoundError:
        return 0
    except tomllib.TOMLDecodeError as error:
        print(f"Cargo.toml: could not be parsed as TOML: {error}")
        return 1

    violations = check(manifest)
    for violation in violations:
        print(violation)
    return 1 if violations else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
