#!/usr/bin/env python3
"""Witness CI's smoke-before-expensive-gates dependency contract.

Read this repository's intentionally small YAML job structure without pulling
a YAML package into quality-preflight. The checks below cover only the job
headers, needs, guards, and smoke commands that this file owns.
"""

from pathlib import Path
import re
import sys

WORKFLOW = Path(__file__).resolve().parent.parent / ".github/workflows/ci.yml"
HEADERS = re.compile(r"(?m)^  ([a-z][a-z0-9_-]*):[ \t]*$")


def sections(source: str) -> dict[str, str]:
    positions = list(HEADERS.finditer(source))
    return {
        match.group(1): source[match.end() : (positions[index + 1].start()
                                             if index + 1 < len(positions)
                                             else len(source))]
        for index, match in enumerate(positions)
    }


def needs(job: str) -> list[str]:
    match = re.search(r"(?m)^    needs: \[([^\]\n]+)\]\s*$", job)
    return [name.strip() for name in match.group(1).split(",")] if match else []


def guard(job: str) -> str:
    match = re.search(r"(?m)^    if: (.+)$", job)
    return match.group(1) if match else ""


def violations(source: str) -> list[str]:
    found = sections(source)
    errors: list[str] = []
    required = {"classify", "preflight", "smoke", "quality", "test",
                "desktop", "coverage", "package"}
    if not required.issubset(found):
        return ["missing CI jobs: " + ", ".join(sorted(required - found.keys()))]

    smoke = found["smoke"]
    if needs(smoke) != ["classify", "preflight"]:
        errors.append("smoke must depend on classify and preflight")
    if ("needs.classify.outputs.docs_only != 'true'" not in guard(smoke)
            or "needs.preflight.result == 'success'" not in guard(smoke)):
        errors.append("smoke must skip docs-only and require a successful preflight")
    if "run: bash ./scripts/smoke.sh" not in smoke:
        errors.append("smoke must execute the real, fail-closed smoke script")
    if 'GIWRI_REQUIRE_SANDBOX: "1"' not in smoke:
        errors.append("smoke must enforce the full test job's sandbox expectation")
    if "bash ./scripts/require-git-floor.sh" not in smoke:
        errors.append("smoke must refuse hosts below the Git provenance floor")

    quality = found["quality"]
    if needs(quality) != ["classify", "preflight", "smoke"]:
        errors.append("quality must wait for smoke")
    if "!cancelled()" not in guard(quality):
        errors.append("quality must still report failure when its prerequisite fails")
    if ("needs.smoke.result != 'success'" not in quality
            or "needs.classify.outputs.docs_only != 'true'" not in quality
            or "real smoke tests did not pass" not in quality):
        errors.append("quality must fail visibly on smoke failure, except docs-only")
    if "cargo +stable test --workspace --all-features" not in quality:
        errors.append("quality retains duplicate workspace tests until branch protection is verified")

    for name in ("test", "desktop", "coverage"):
        job = found[name]
        if needs(job) != ["classify", "preflight", "smoke"]:
            errors.append(f"{name} must wait for successful smoke")
        condition = guard(job)
        if ("needs.smoke.result == 'success'" not in condition
                or "needs.preflight.result == 'success'" not in condition
                or "needs.classify.outputs.docs_only != 'true'" not in condition):
            errors.append(f"{name} must require real smoke and preflight success")
    if needs(found["package"]) != ["quality", "test", "coverage"]:
        errors.append("release package must retain the full quality, tests and coverage dependencies")

    return errors


def mutate_job(source: str, name: str, old: str, new: str) -> str:
    header = re.search(rf"(?m)^  {re.escape(name)}:\s*$", source)
    if not header:
        raise AssertionError(f"missing fixture job {name}")
    next_job = HEADERS.search(source, header.end())
    end = next_job.start() if next_job else len(source)
    body = source[header.start() : end]
    if body.count(old) != 1:
        raise AssertionError(f"ambiguous fixture for {name}: {old!r}")
    return source[:header.start()] + body.replace(old, new) + source[end:]


def main() -> int:
    source = WORKFLOW.read_text(encoding="utf-8")
    errors = violations(source)
    if errors:
        print("CI smoke graph is broken:\n  " + "\n  ".join(errors), file=sys.stderr)
        return 1

    # Negative witnesses: every protected edge and the fail-closed required
    # quality status must be able to detect a representative regression.
    mutations = (
        ("smoke", "run: bash ./scripts/smoke.sh", "run: true"),
        ("smoke", "needs.classify.outputs.docs_only != 'true'", "true"),
        ("quality", "needs: [classify, preflight, smoke]", "needs: [classify, preflight]"),
        ("quality", "needs.smoke.result != 'success'", "needs.smoke.result == 'success'"),
        ("test", "needs: [classify, preflight, smoke]", "needs: [classify, preflight]"),
        ("desktop", "needs.smoke.result == 'success'", "true"),
        ("coverage", "needs.smoke.result == 'success'", "true"),
    )
    for job, old, new in mutations:
        broken = mutate_job(source, job, old, new)
        if not violations(broken):
            print(f"CI smoke graph witness failed to reject {job} mutation", file=sys.stderr)
            return 1
    print("GIWRI smoke CI dependency-graph witnesses passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
