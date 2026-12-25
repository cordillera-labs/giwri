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
    required = {"classify", "preflight", "smoke", "quality_checks",
                "quality", "test", "desktop", "coverage", "package"}
    if not required.issubset(found):
        return ["missing CI jobs: " + ", ".join(sorted(required - found.keys()))]

    smoke = found["smoke"]
    if needs(smoke) != ["classify", "preflight"]:
        errors.append("smoke must depend on classify and preflight")
    if ("needs.classify.outputs.docs_only != 'true'" not in guard(smoke)
            or "needs.preflight.result == 'success'" not in guard(smoke)):
        errors.append("smoke must skip docs-only and require a successful preflight")
    if "run: bash ./scripts/ci-drop-root.sh bash ./scripts/smoke.sh" not in smoke:
        errors.append("smoke must execute the real, fail-closed smoke script as non-root")
    if 'GIWRI_REQUIRE_SANDBOX: "1"' not in smoke:
        errors.append("smoke must enforce the full test job's sandbox expectation")
    if "bash ./scripts/require-git-floor.sh" not in smoke:
        errors.append("smoke must refuse hosts below the Git provenance floor")

    quality_checks = found["quality_checks"]
    if needs(quality_checks) != ["classify", "preflight", "smoke"]:
        errors.append("quality-checks must wait for smoke")
    if ("needs.smoke.result == 'success'" not in guard(quality_checks)
            or "needs.preflight.result == 'success'" not in guard(quality_checks)
            or "needs.classify.outputs.docs_only != 'true'" not in guard(quality_checks)):
        errors.append("quality-checks must require successful smoke and preflight")

    quality = found["quality"]
    expected = ["classify", "preflight", "smoke", "quality_checks",
                "test", "desktop", "coverage"]
    if needs(quality) != expected:
        errors.append("required quality must aggregate every complete verification gate")
    if "!cancelled()" not in guard(quality):
        errors.append("required quality must still report failure when a prerequisite fails")
    if "run: bash ./scripts/ci-quality-gate.sh" not in quality:
        errors.append("required quality must inspect results through the fail-closed verdict script")
    for needed in ("preflight", "smoke", "quality_checks", "test", "desktop", "coverage"):
        binding = "GIWRI_CI_" + needed.upper() + ": ${{ needs." + needed + ".result }}"
        if binding not in quality:
            errors.append(f"required quality has no result binding for {needed}")
    if "GIWRI_CI_DOCS_ONLY: ${{ needs.classify.outputs.docs_only }}" not in quality:
        errors.append("required quality must preserve docs-only classification")
    if "cargo test --workspace --all-features" in quality:
        errors.append("required quality must not re-run workspace tests")

    # Each label means only what it says. `cpu-N`/`mem-Ng` are cumulative
    # capacity thresholds (a runner carries every rung it meets; a job names
    # its minimums), and these minimums keep the full workspace build off
    # truenas-dind (2 CPU / 3G), where it runs out of memory. `kernel-sandbox`:
    # the host grants the user namespaces, Landlock and seccomp that smoke and
    # tests refuse to skip. Desktop needs the WebKitGTK development libraries,
    # which runners labelled tauri-build provide. `fast-sync`: coverage took
    # forty minutes against seven on a runner whose disk syncs slowly. The minimums are spelled once
    # here so the owner can adjust them alongside ci.yml.
    capacity = "cpu-4, mem-8g"
    for name, labels in (
        ("smoke", f"{capacity}, kernel-sandbox"),
        ("test", f"{capacity}, kernel-sandbox"),
        ("coverage", f"{capacity}, fast-sync"),
        ("desktop", "tauri-build"),
    ):
        if f"runs-on: [self-hosted, linux, {labels}]\n" not in found[name]:
            errors.append(f"{name} requires a runner labelled {labels}")

    # Permission-sensitive Rust tests must never run as root. Non-root is not a
    # runner label any more: a root runner's job drops to a build user through
    # scripts/ci-drop-root.sh, which refuses rather than run as root. So every
    # command that builds or runs those tests must go through it.
    for name, command in (
        ("smoke", "bash ./scripts/ci-drop-root.sh bash ./scripts/smoke.sh"),
        ("test", "bash ./scripts/ci-drop-root.sh cargo test --workspace --all-features"),
        ("coverage", "bash ./scripts/ci-drop-root.sh bash ./scripts/coverage.sh"),
    ):
        if f"run: {command}\n" not in found[name]:
            errors.append(f"{name} must run its tests through ci-drop-root.sh")

    # Exactly one full workspace test runner, in the dedicated test job.
    suite = "cargo test --workspace --all-features"
    if suite not in found["test"] or source.count(suite) != 1:
        errors.append("workspace tests must run exactly once, in the test job")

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
        ("smoke", "run: bash ./scripts/ci-drop-root.sh bash ./scripts/smoke.sh", "run: true"),
        ("smoke", "needs.classify.outputs.docs_only != 'true'", "true"),
        ("quality_checks", "needs: [classify, preflight, smoke]",
         "needs: [classify, preflight]"),
        ("quality_checks", "needs.smoke.result == 'success'", "true"),
        ("quality", "needs: [classify, preflight, smoke, quality_checks, test, desktop, coverage]",
         "needs: [classify, preflight, smoke, test, desktop, coverage]"),
        ("quality", "run: bash ./scripts/ci-quality-gate.sh", "run: true"),
        ("quality", "GIWRI_CI_TEST: ${{ needs.test.result }}", "GIWRI_CI_TEST: success"),
        ("test", "needs: [classify, preflight, smoke]", "needs: [classify, preflight]"),
        ("test", "cargo test --workspace --all-features", "echo no full suite"),
        ("desktop", "needs.smoke.result == 'success'", "true"),
        ("coverage", "needs.smoke.result == 'success'", "true"),
        ("coverage", "runs-on: [self-hosted, linux, cpu-4, mem-8g, fast-sync]",
         "runs-on: [self-hosted, linux, mem-8g, fast-sync]"),
        ("coverage", "runs-on: [self-hosted, linux, cpu-4, mem-8g, fast-sync]",
         "runs-on: [self-hosted, linux, cpu-4, fast-sync]"),
        ("coverage", "runs-on: [self-hosted, linux, cpu-4, mem-8g, fast-sync]",
         "runs-on: [self-hosted, linux, cpu-4, mem-2g, fast-sync]"),
        ("coverage", "runs-on: [self-hosted, linux, cpu-4, mem-8g, fast-sync]",
         "runs-on: [self-hosted, linux, cpu-4, mem-8g]"),
        ("smoke", "runs-on: [self-hosted, linux, cpu-4, mem-8g, kernel-sandbox]",
         "runs-on: [self-hosted, linux, mem-8g, kernel-sandbox]"),
        ("smoke", "runs-on: [self-hosted, linux, cpu-4, mem-8g, kernel-sandbox]",
         "runs-on: [self-hosted, linux, cpu-4, kernel-sandbox]"),
        ("smoke", "runs-on: [self-hosted, linux, cpu-4, mem-8g, kernel-sandbox]",
         "runs-on: [self-hosted, linux, cpu-4, mem-8g]"),
        ("test", "runs-on: [self-hosted, linux, cpu-4, mem-8g, kernel-sandbox]",
         "runs-on: [self-hosted, linux, mem-8g, kernel-sandbox]"),
        ("test", "runs-on: [self-hosted, linux, cpu-4, mem-8g, kernel-sandbox]",
         "runs-on: [self-hosted, linux, cpu-4, kernel-sandbox]"),
        ("test", "runs-on: [self-hosted, linux, cpu-4, mem-8g, kernel-sandbox]",
         "runs-on: [self-hosted, linux, cpu-4, mem-8g]"),
        ("smoke", "run: bash ./scripts/ci-drop-root.sh bash ./scripts/smoke.sh",
         "run: bash ./scripts/smoke.sh"),
        ("test", "run: bash ./scripts/ci-drop-root.sh cargo test --workspace --all-features",
         "run: cargo test --workspace --all-features"),
        ("coverage", "run: bash ./scripts/ci-drop-root.sh bash ./scripts/coverage.sh",
         "run: ./scripts/coverage.sh"),
        ("desktop", "runs-on: [self-hosted, linux, tauri-build]",
         "runs-on: [self-hosted, linux]"),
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
