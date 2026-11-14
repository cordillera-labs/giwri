#!/usr/bin/env python3
"""Extract precisely identified crates needing remediation from cargo-audit JSON.

Only vulnerabilities, yanked releases, and unsound releases are actionable.
Unmaintained/notice reports are handled by cargo-deny's existing policy, not
silently rewritten into an unsafe dependency-version migration.
"""

import json
import re
import sys
from pathlib import Path

NAME = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_-]*\Z")
VERSION = re.compile(r"[0-9]+\.[0-9]+\.[0-9]+(?:[-+][0-9A-Za-z.+-]+)?\Z")


def refusal(message: str) -> None:
    raise ValueError(f"cargo audit report rejected: {message}")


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


def extract(report: object) -> list[str]:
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
        targets.append(target(entry))
    for kind, items in warnings.items():
        if not isinstance(items, list):
            refusal(f"{kind} warnings is not a list")
        for item in items:
            package = target(item)
            if kind in ("unsound", "yanked"):
                targets.append(package)
    return sorted(set(targets))


def main() -> int:
    if len(sys.argv) != 2:
        print("usage: security-bump-cargo-report.py AUDIT_JSON", file=sys.stderr)
        return 2
    try:
        report = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
        for package in extract(report):
            print(package)
    except (OSError, UnicodeError, json.JSONDecodeError, ValueError) as error:
        print(f"security bump: {error}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
