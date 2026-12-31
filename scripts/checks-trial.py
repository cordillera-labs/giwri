#!/usr/bin/env python3
"""Run `scripts/checks.ritual.toml` and say what ran, what was reused and why
anything failed.

The arguments are the `giwri` command to use, `giwri` by default. The summary
also goes to `$GITHUB_STEP_SUMMARY` when it is set. The exit status is the
run's own. Part of the trial in
`agent-plans/2026-12-31-giwri-checks-its-own-repository.md`.
"""

import json
import os
import subprocess
import sys
import time

GIWRI = sys.argv[1:] or ["giwri"]
RITUAL = "scripts/checks.ritual.toml"
ENTRIES = ["sources", "rules", "rust-tools", "node-tools", "dependencies"]
STEPS = ENTRIES + ["crates", "format", "clippy", "duplication"]


def ask(*arguments: str) -> dict:
    answer = subprocess.run([*GIWRI, *arguments, "--json"], capture_output=True, text=True, check=False)
    try:
        return json.loads(answer.stdout).get("payload") or {}
    except json.JSONDecodeError:
        return {}


def outcome(step: dict | None) -> str:
    if step is None:
        return "did not start"
    if step.get("reused_from"):
        return "reused, nothing it reads changed"
    return "passed" if step.get("disposition") == "resolved" else "failed"


def main() -> int:
    selected = [word for entry in ENTRIES for word in ("--entry", entry)]
    extra = os.environ.get("GIWRI_CHECKS_ARGUMENTS", "").split()
    started = time.monotonic()
    status = subprocess.run([*GIWRI, "invoke", RITUAL, "--unlinked", "--max-in-flight", "4",
                             *selected, *extra], check=False).returncode
    seconds = round(time.monotonic() - started)

    shown = {step["node"]: step for step in ask("show", "--latest").get("steps") or []}
    outcomes = {step: outcome(shown.get(step)) for step in STEPS}
    for step, result in outcomes.items():
        if result == "failed":
            print(f"\n=== {step}", flush=True)
            subprocess.run([*GIWRI, "show", "--latest", step], check=False)

    reused = sum(result.startswith("reused") for result in outcomes.values())
    summary = "\n".join([f"The checks took {seconds}s; {reused} of {len(STEPS)} steps were reused.",
                         "", "| Step | Result |", "|---|---|",
                         *(f"| {step} | {result} |" for step, result in outcomes.items())]) + "\n"
    print("\n" + summary)
    if path := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(path, "a", encoding="utf-8") as file:
            file.write(summary)
    # A run that settled without every step passing is a failure even if the
    # command said otherwise.
    unfinished = [step for step, result in outcomes.items() if result in ("failed", "did not start")]
    return status or (1 if unfinished else 0)


if __name__ == "__main__":
    sys.exit(main())
