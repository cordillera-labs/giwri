#!/usr/bin/env python3
"""Extract precisely identified crates needing remediation from cargo-audit JSON.

Only vulnerabilities, yanked releases, and unsound releases are actionable.
Unmaintained/notice reports are handled by cargo-deny's existing policy, not
silently rewritten into an unsafe dependency-version migration.

Given the workspace's deny.toml, findings whose advisory id its
`[advisories] ignore` list accepts are dropped too. That list is the one
record of accepted exceptions, so this script and the cargo-deny gate cannot
disagree about which advisories still need a human.
"""

import json
import re
import sys
import tomllib
from pathlib import Path

NAME = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_-]*\Z")
VERSION = re.compile(r"[0-9]+\.[0-9]+\.[0-9]+(?:[-+][0-9A-Za-z.+-]+)?\Z")


def refusal(message: str) -> None:
    raise ValueError(f"cargo audit report rejected: {message}")


def accepted_ids(policy: object) -> frozenset[str]:
    """Advisory ids a cargo-deny policy ignores, in either of its spellings."""
    if not isinstance(policy, dict):
        refusal("deny.toml root is not a table")
    advisories = policy.get("advisories", {})
    if not isinstance(advisories, dict):
        refusal("deny.toml [advisories] is not a table")
    entries = advisories.get("ignore", [])
    if not isinstance(entries, list):
        refusal("deny.toml advisories.ignore is not a list")
    ids = set()
    for entry in entries:
        ident = entry.get("id") if isinstance(entry, dict) else entry
        if not isinstance(ident, str) or not ident:
            refusal("deny.toml advisories.ignore entry has no advisory id")
        ids.add(ident)
    return frozenset(ids)


def advisory_id(record: dict) -> str | None:
    advisory = record.get("advisory")
    if isinstance(advisory, dict) and isinstance(advisory.get("id"), str):
        return advisory["id"]
    return None


def target(record: object) -> str:
    if not isinstance(record, dict):
        refusal("finding is not an object")
    package = record.get("package")
    if not isinstance(package, dict):
        refusal("finding has no package object")
    name, version = package.get("name"), package.get("version")
    if not isinstance(name, str) or not NAME.fullmatch(name):
        refusal("finding has an invalid crate name")
    if not isinstance(version, str) or not VERSION.fullmatch(version):
        refusal("finding has an invalid crate version")
    return f"{name}@{version}"


def extract(report: object, accepted: frozenset[str] = frozenset()) -> list[str]:
    if not isinstance(report, dict):
        refusal("root is not an object")
    vulnerabilities = report.get("vulnerabilities")
    if not isinstance(vulnerabilities, dict):
        refusal("missing vulnerabilities inventory")
    entries = vulnerabilities.get("list")
    count = vulnerabilities.get("count")
    found = vulnerabilities.get("found")
    if not isinstance(entries, list) or type(count) is not int or count < 0:
        refusal("invalid vulnerabilities list/count")
    if count != len(entries):
        refusal("vulnerability count does not match listing")
    if type(found) is not bool or found != (count > 0):
        refusal("vulnerability found flag disagrees with listing")
    warnings = report.get("warnings")
    if not isinstance(warnings, dict):
        refusal("missing warnings inventory")
    if set(warnings) - {"unmaintained", "notice", "yanked", "unsound"}:
        refusal("unknown warnings category")
    targets = []
    for entry in entries:
        if not isinstance(entry, dict) or not isinstance(entry.get("advisory"), dict):
            refusal("invalid vulnerability advisory")
        package = target(entry)
        if advisory_id(entry) not in accepted:
            targets.append(package)
    for kind, items in warnings.items():
        if not isinstance(items, list):
            refusal(f"{kind} warnings is not a list")
        for item in items:
            package = target(item)
            if kind in ("unsound", "yanked") and advisory_id(item) not in accepted:
                targets.append(package)
    return sorted(set(targets))


def main() -> int:
    if len(sys.argv) not in (2, 3):
        print("usage: security-bump-cargo-report.py AUDIT_JSON [DENY_TOML]", file=sys.stderr)
        return 2
    try:
        report = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
        accepted = frozenset()
        if len(sys.argv) == 3:
            with open(sys.argv[2], "rb") as policy:
                accepted = accepted_ids(tomllib.load(policy))
        for package in extract(report, accepted):
            print(package)
    except (OSError, UnicodeError, json.JSONDecodeError, tomllib.TOMLDecodeError, ValueError) as error:
        print(f"security bump: {error}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
