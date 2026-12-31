#!/usr/bin/env python3
"""Witness CI's preflight-before-expensive-gates and hosted-runner contracts.

Read this repository's intentionally small YAML job structure without pulling
a YAML package into quality-preflight. The checks below cover only the job
headers, needs, guards, and smoke commands that this file owns.
"""

from pathlib import Path
import re
import sys

WORKFLOW = Path(__file__).resolve().parent.parent / ".github/workflows/ci.yml"
TRIAL = WORKFLOW.with_name("giwri-trial.yml")
HOSTED = "ubuntu-24.04"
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


def foreign_runners(name: str, source: str) -> list[str]:
    """Every job runs on GitHub's own disposable machines.

    The repository is public: a pull request from anyone runs its own code, so
    a persistent machine must never pick one up. Naming one image also keeps
    the package on its declared build baseline, and the sandbox suites on a
    host whose user-namespace policy the workflow knows how to open.
    """
    declared = re.findall(r"(?m)^\s+runs-on:[ \t]*(.*?)[ \t]*$", source)
    if not declared:
        return [f"{name} declares no runner"]
    return [f"{name} runs on '{runner}', not {HOSTED}"
            for runner in declared if runner != HOSTED]


def trial_violations(trial: str, ci: str) -> list[str]:
    """GIWRI's trial on its own checks may report, and may decide nothing."""
    errors = []
    if "giwri-trial" in ci or "workflow_run" in ci:
        errors.append("ci.yml must not depend on the GIWRI trial")
    if "sha256sum -c" not in trial or "/releases/download/v" not in trial:
        errors.append("the GIWRI trial must install a published release by checksum")
    if re.search(r"(?m)^\s+[a-z-]+: write\s*$", trial):
        errors.append("the GIWRI trial must hold no write permission")
    return errors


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
    if "run: bash ./scripts/smoke.sh" not in smoke:
        errors.append("smoke must execute the real, fail-closed smoke script")
    if 'GIWRI_REQUIRE_SANDBOX: "1"' not in smoke:
        errors.append("smoke must enforce the full test job's sandbox expectation")
    if "bash ./scripts/require-git-floor.sh" not in smoke:
        errors.append("smoke must refuse hosts below the Git provenance floor")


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

    # The hosted image denies unprivileged user namespaces until told otherwise.
    for name in ("smoke", "test"):
        if "kernel.apparmor_restrict_unprivileged_userns=0" not in found[name]:
            errors.append(f"{name} must allow the sandbox its user namespaces")
    if "run: bash ./scripts/coverage.sh\n" not in found["coverage"]:
        errors.append("coverage must run the coverage gate")

    # Exactly one full workspace test runner, in the dedicated test job.
    suite = "cargo test --workspace --all-features"
    if suite not in found["test"] or source.count(suite) != 1:
        errors.append("workspace tests must run exactly once, in the test job")

    # Beside smoke, not after it: `quality` above is what requires smoke.
    for name in ("quality_checks", "test", "desktop", "coverage"):
        job = found[name]
        if needs(job) != ["classify", "preflight"]:
            errors.append(f"{name} must wait for exactly classify and preflight")
        condition = guard(job)
        if ("needs.preflight.result == 'success'" not in condition
                or "needs.classify.outputs.docs_only != 'true'" not in condition):
            errors.append(f"{name} must skip docs-only and require a successful preflight")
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
        ("quality_checks", "needs: [classify, preflight]", "needs: [classify]"),
        ("quality_checks", "needs: [classify, preflight]",
         "needs: [classify, preflight, smoke]"),
        ("quality_checks", "needs.preflight.result == 'success'", "true"),
        ("quality", "needs: [classify, preflight, smoke, quality_checks, test, desktop, coverage]",
         "needs: [classify, preflight, smoke, test, desktop, coverage]"),
        ("quality", "needs: [classify, preflight, smoke, quality_checks, test, desktop, coverage]",
         "needs: [classify, preflight, quality_checks, test, desktop, coverage]"),
        ("quality", "GIWRI_CI_SMOKE: ${{ needs.smoke.result }}", "GIWRI_CI_SMOKE: success"),
        ("quality", "run: bash ./scripts/ci-quality-gate.sh", "run: true"),
        ("quality", "GIWRI_CI_TEST: ${{ needs.test.result }}", "GIWRI_CI_TEST: success"),
        ("test", "needs: [classify, preflight]", "needs: [classify]"),
        ("test", "cargo test --workspace --all-features", "echo no full suite"),
        ("desktop", "needs.preflight.result == 'success'", "true"),
        ("coverage", "needs.preflight.result == 'success'", "true"),
        ("coverage", "run: bash ./scripts/coverage.sh", "run: true"),
        ("smoke", "kernel.apparmor_restrict_unprivileged_userns=0", "nothing"),
        ("test", "kernel.apparmor_restrict_unprivileged_userns=0", "nothing"),
    )
    for job, old, new in mutations:
        broken = mutate_job(source, job, old, new)
        if not violations(broken):
            print(f"CI smoke graph witness failed to reject {job} mutation", file=sys.stderr)
            return 1

    trial = TRIAL.read_text(encoding="utf-8")
    errors = trial_violations(trial, source)
    if errors:
        print("The GIWRI trial is not only a trial:\n  " + "\n  ".join(errors), file=sys.stderr)
        return 1
    for broken_trial, broken_ci in (
            (trial, source.replace("needs: [quality, test", "needs: [giwri-trial, quality, test")),
            (trial.replace("sha256sum -c", "cat"), source),
            (trial.replace("/releases/download/v0", "/releases/download/continuous"), source),
            (trial.replace("contents: read", "contents: write"), source)):
        if not trial_violations(broken_trial, broken_ci):
            print("the GIWRI trial witness failed to reject a mutation", file=sys.stderr)
            return 1

    workflows = sorted(WORKFLOW.parent.glob("*.y*ml"))
    foreign = [error for path in workflows
               for error in foreign_runners(path.name, path.read_text(encoding="utf-8"))]
    if foreign:
        print("CI runner contract is broken:\n  " + "\n  ".join(foreign), file=sys.stderr)
        return 1
    for runner in ("[self-hosted, linux]", "self-hosted", "ubuntu-latest", ""):
        if not foreign_runners("fixture", f"jobs:\n  a:\n    runs-on: {runner}\n"):
            print(f"CI runner witness failed to reject '{runner}'", file=sys.stderr)
            return 1
    print("GIWRI smoke CI dependency-graph witnesses passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
