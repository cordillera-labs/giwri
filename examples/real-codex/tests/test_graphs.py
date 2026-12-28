"""Execute the production graphs with deterministic payloads in real sandboxes.

Set GIWRI_GRAPH_TESTS=1 to run; this realizes a small Nix runtime and requires
GIWRI's installed kernel sandbox helper. No model credential is needed.
"""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import threading
import time
import unittest

ROOT = Path(__file__).resolve().parents[1]
TEST_ROOT = ROOT.parents[1] / "target" / "real-codex-tests"
PIN = "9166c1c574e359658c018c4a8a852ded7e553a18"


def payload(doc, name, script):
    pattern = r'(\[ritual\.summon\.' + name + r'\]\n(?:(?!\[ritual\.).)*?command = )\["bash", "-c", \'\'\'.*?\'\'\'\]'
    result, count = re.subn(pattern, lambda m: m.group(1) + '["bash", "-c", ' + json.dumps(script) + ']', doc, count=1, flags=re.S)
    if count != 1:
        raise AssertionError(f"missing payload {name}")
    return result


def small_runtime(doc):
    """Give every Runtime a small userspace, keeping the secrets it declares."""
    start = doc.index('[ritual.runtime.')
    end = doc.index('[ritual.argument.', start)
    names = re.findall(r'^\[ritual\.runtime\.(\w+)\]$', doc[start:end], flags=re.M)
    runtime = ''
    for name in names:
        table = doc[start:end].split(f'[ritual.runtime.{name}]\n', 1)[1].split('\n[', 1)[0]
        secrets = "".join(line + "\n" for line in table.splitlines() if line.startswith("secrets = "))
        runtime += f'[ritual.runtime.{name}]\n{secrets}[ritual.runtime.{name}.source.nix]\nnixpkgs = "{PIN}"\npackages = ["bash", "coreutils"]\n\n'
    return doc[:start] + runtime + doc[end:]


SECRETS = {"codex": "codex-auth", "claude": "claude-token"}


@unittest.skipUnless(os.environ.get("GIWRI_GRAPH_TESTS") == "1", "requires sandbox and Nix")
class GraphTests(unittest.TestCase):
    def run_graph(self, kind, commands, args, harness="codex", meanwhile=None):
        """The run's outcome and what it delivered. `meanwhile` edits the project
        once the run has captured it."""
        TEST_ROOT.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=TEST_ROOT) as directory:
            root = Path(directory)
            (root / "giwri.toml").write_text('giwri_schema = "0.6.0"\n[project]\nid = "0192b000-0000-7000-8000-000000000066"\nname = "graph-test"\n[capture]\ninclude = ["seed"]\n')
            (root / "seed").write_text("fixture\n")
            doc = small_runtime((ROOT / f'{kind}.ritual.toml').read_text())
            for name, command in commands.items():
                doc = payload(doc, name, command)
            ritual = root / "graph.toml"
            ritual.write_text(doc)
            cmd = ["giwri", "--project", str(root), "--json", "invoke", str(ritual), "--unlinked"]
            for arg in args:
                cmd.extend(["--argument", arg])
            # Only the chosen harness's credential is supplied.
            cmd.extend(["--secret", f"{SECRETS[harness]}=GIWRI_TEST_CREDENTIAL"])
            environment = {**os.environ, "GIWRI_TEST_CREDENTIAL": "not-a-credential"}
            def edit():
                while not (root / ".giwri/store/objects/activation").exists():
                    time.sleep(0.1)
                meanwhile(root)
            if meanwhile:
                threading.Thread(target=edit, daemon=True).start()
            result = subprocess.run(cmd, text=True, capture_output=True, timeout=600, env=environment)
            data = json.loads(result.stdout)
            if "error" in data:
                self.fail(str(data))
            if os.environ.get("GIWRI_GRAPH_DEBUG"):
                print(json.dumps(data, indent=2), flush=True)
                for leaf in data["payload"]["outcome"]["leaves"]:
                    detail = subprocess.run(["giwri", "--project", str(root), "why", "activation", leaf["fact"]], text=True, capture_output=True)
                    print(detail.stdout, detail.stderr, flush=True)
                    for waking in re.findall(r"waking:[0-9a-f-]+", detail.stdout):
                        wd = subprocess.run(["giwri", "--project", str(root), "why", "waking", waking], text=True, capture_output=True).stdout
                        print(wd, flush=True)
                        for digest in re.findall(r"head file-content:b3:([0-9a-f]+)", wd):
                            dest = root / ("diagnostic-" + digest)
                            subprocess.run(["giwri", "--project", str(root), "publish", digest, "--to", str(dest)], capture_output=True)
                            if dest.exists(): print(dest.read_text(errors="replace"), flush=True)
            # The implementation loop merges its change into the project itself.
            output = root if kind == "implement" else root / "giwri-results/reviewed"
            count = (output / "count").read_text() if (output / "count").exists() else None
            unfinished = root / "giwri-results/unfinished/one"
            self.saved = {f.name: f.read_text() for f in unfinished.iterdir()} if unfinished.exists() else None
            self.seed = (root / "seed").read_text()
            return data["payload"]["outcome"], count

    # Each visit adds a line saying what sent the last one back.
    AGENT = '''set -eu; mkdir -p "$GIWRI_SCOPE_OUT/work" "$GIWRI_SCOPE_OUT/session"; cp -a "$GIWRI_SCOPE_IN_WORK/." "$GIWRI_SCOPE_OUT/work/"; chmod -R u+w "$GIWRI_SCOPE_OUT/work"; w="$GIWRI_SCOPE_OUT/work/count"; got="${FEEDBACK:+ feedback:$FEEDBACK}"; [ ! -f "$w" ] || got=; for f in "${GIWRI_SCOPE_IN_CLIPPY:-}" "${GIWRI_SCOPE_IN_TESTS:-}" "${GIWRI_SCOPE_IN_REVIEW:-}"; do [ ! -f "$f" ] || got="$got ${f##*/}"; done; [ ! -f "$w" ] || test -f "${GIWRI_SCOPE_IN_SESSION:-/missing}/history"; echo x > "$GIWRI_SCOPE_OUT/session/history"; echo "visit$got" >> "$w"; echo summary > "$GIWRI_SCOPE_OUT/summary.txt"'''
    FORMAT = '''set -eu; mkdir -p "$GIWRI_SCOPE_OUT/work"; cp -a "${GIWRI_SCOPE_IN_CODEX:-${GIWRI_SCOPE_IN_CLAUDE:-/missing}}/." "$GIWRI_SCOPE_OUT/work/"'''
    # Saves the change and names the reports it was given.
    HANDOFF = '''set -eu; d="$GIWRI_SCOPE_OUT/unfinished/one"; mkdir -p "$d"; cp "$GIWRI_SCOPE_IN_WORK/count" "$d/change.patch"; : > "$d/feedback.txt"; for f in "${GIWRI_SCOPE_IN_CLIPPY:-}" "${GIWRI_SCOPE_IN_TESTS:-}" "${GIWRI_SCOPE_IN_REVIEW_CODEX:-}" "${GIWRI_SCOPE_IN_REVIEW_CLAUDE:-}"; do [ ! -f "$f" ] || echo "${f##*/}" >> "$d/feedback.txt"; done'''
    PASS = 'echo ok > "$GIWRI_SCOPE_OUT/log.txt"'

    @staticmethod
    def check(passes_from):
        """A check that fails until the given visit, reporting only a failure."""
        return f'''set -eu; n=0; while read -r _; do n=$((n+1)); done < "$GIWRI_SCOPE_IN_WORK/count"; echo log > "$GIWRI_SCOPE_OUT/log.txt"; [ "$n" -lt {passes_from} ] || exit 0; echo bad > "$GIWRI_SCOPE_OUT/report.txt"; exit 1'''

    @staticmethod
    def reviewer(accepts_from):
        return f'''set -eu; n=0; while read -r _; do n=$((n+1)); done < "$GIWRI_SCOPE_IN_WORK/count"; d=changes; [ "$n" -lt {accepts_from} ] || d=done; printf '{{"decision":"%s","notes":"n"}}' "$d" > "$GIWRI_SCOPE_OUT/review.json"; echo answer > "$GIWRI_SCOPE_OUT/answer.json"'''

    def implement(self, harness, attempts, **commands):
        """Run the loop with one harness; the other would fail it if started."""
        other = {"codex": "claude", "claude": "codex"}[harness]
        reviewer = commands.pop("review", self.reviewer(1))
        meanwhile, feedback = commands.pop("meanwhile", None), commands.pop("feedback", None)
        payloads = {"candidate": self.FORMAT, "handoff": self.HANDOFF, "clippy": self.PASS, "build_test": self.PASS, **commands}
        payloads |= {harness: commands.get(harness, self.AGENT), other: "exit 42"}
        payloads |= {f"review_{harness}": reviewer, f"review_{other}": "exit 42"}
        args = ['task="fixture"', f'harness="{harness}"', f"attempts={attempts}"]
        if feedback is not None:
            args.append("feedback=" + json.dumps(feedback))
        return self.run_graph("implement", payloads, args, harness, meanwhile)

    def test_checks_and_review_each_send_the_change_back(self):
        for harness in ("codex", "claude"):
            with self.subTest(harness=harness):
                commands = {"build_test": self.check(2), "review": self.reviewer(3)}
                outcome, count = self.implement(harness, 3, **commands)
                self.assertEqual((outcome["successes"], outcome["failures"]), (1, 0))
                self.assertEqual(count, "visit\nvisit tests\nvisit review\n")
                self.assertIsNone(self.saved)
                # Asked for changes on the last attempt: saved with the review,
                # never delivered, and the run fails.
                outcome, count = self.implement(harness, 2, **commands)
                self.assertEqual((outcome["successes"], outcome["failures"]), (0, 1))
                self.assertIsNone(count)
                self.assertEqual(self.saved, {"change.patch": "visit\nvisit tests\n", "feedback.txt": f"review_{harness}\n"})

    def test_failing_checks_are_never_reviewed_or_delivered(self):
        outcome, count = self.implement("claude", 1, clippy=self.check(2), review="exit 42")
        self.assertEqual((outcome["successes"], outcome["failures"]), (0, 1))
        self.assertIsNone(count)
        self.assertEqual(self.saved, {"change.patch": "visit\n", "feedback.txt": "clippy\n"})

    def test_a_run_continues_from_the_feedback_of_an_earlier_one(self):
        outcome, count = self.implement("claude", 2, feedback="more", build_test=self.check(2))
        self.assertEqual((outcome["successes"], outcome["failures"]), (1, 0))
        self.assertEqual(count, "visit feedback:more\nvisit tests\n", "only the first attempt gets it")

    def test_a_project_edited_during_the_run_keeps_its_edits(self):
        # The agent changes `seed` too, so only the first edit conflicts.
        agent = self.AGENT + '; echo theirs > "$GIWRI_SCOPE_OUT/work/seed"; sleep 5'
        def edit(name):
            return lambda root: (root / name).write_text("mine\n")
        with self.subTest("the same file"):
            outcome, count = self.implement("claude", 1, meanwhile=edit("seed"), claude=agent)
            self.assertEqual((outcome["successes"], outcome["failures"]), (0, 1))
            self.assertIsNone(count, "a conflict delivers nothing")
            self.assertEqual(self.seed, "mine\n")
            self.assertEqual(self.saved, {"change.patch": "visit\n", "feedback.txt": "review_claude\n"})
        with self.subTest("another file"):
            outcome, count = self.implement("claude", 1, meanwhile=edit("note"), claude=agent)
            self.assertEqual((outcome["successes"], outcome["failures"]), (1, 0))
            self.assertEqual((count, self.seed), ("visit\n", "theirs\n"))
            self.assertIsNone(self.saved)

    def test_a_crashed_check_ends_the_run_as_a_failure(self):
        outcome, count = self.implement("claude", 2, build_test="exit 42", review="exit 42")
        self.assertEqual((outcome["successes"], outcome["exhausted"]), (0, 0))
        self.assertGreater(outcome["failures"], 0)
        self.assertIsNone(count)
        self.assertEqual(self.saved, {"change.patch": "visit\n", "feedback.txt": ""}, "one attempt, saved")

    def test_a_crashed_review_saves_the_change(self):
        for harness in ("codex", "claude"):
            with self.subTest(harness=harness):
                outcome, count = self.implement(harness, 2, review="exit 42")
                self.assertEqual((outcome["successes"], outcome["failures"]), (0, 1))
                self.assertIsNone(count)
                self.assertEqual(self.saved, {"change.patch": "visit\n", "feedback.txt": ""})

    def test_a_clippy_failure_stops_the_tests(self):
        # The tests would outlast the run if they were not stopped.
        slow = 'n=0; while read -r _; do n=$((n+1)); done < "$GIWRI_SCOPE_IN_WORK/count"; [ "$n" -ge 2 ] || sleep 900; ' + self.PASS
        clippy = "sleep 2; " + self.check(2)
        outcome, count = self.implement("claude", 2, clippy=clippy, build_test=slow)
        self.assertEqual((outcome["successes"], outcome["failures"]), (1, 0))
        self.assertEqual(count, "visit\nvisit clippy\n")

    def test_an_invalid_assessment_never_delivers(self):
        outcome, count = self.implement("claude", 2, review='echo answer > "$GIWRI_SCOPE_OUT/answer.json"; printf not-json > "$GIWRI_SCOPE_OUT/review.json"')
        self.assertEqual(outcome["successes"], 0)
        self.assertGreater(outcome["failures"], 0)
        self.assertIsNone(count)
        self.assertEqual(self.saved["change.patch"], "visit\n")

    def test_agent_failure_never_delivers(self):
        for harness in ("codex", "claude"):
            with self.subTest(harness=harness):
                outcome, count = self.run_graph("implement", {harness: "exit 42"}, ['task="fixture"', f'harness="{harness}"'], harness)
                self.assertEqual(outcome["successes"], 0)
                self.assertGreater(outcome["failures"], 0)
                self.assertIsNone(count)

    def test_invalid_review_contract_never_delivers(self):
        review = '''mkdir -p "$GIWRI_SCOPE_OUT/work"; printf not-json > "$GIWRI_SCOPE_OUT/review.json"'''
        outcome, count = self.run_graph("review", {"review": review}, ['brief="fixture"'])
        self.assertEqual(outcome["successes"], 0)
        self.assertGreater(outcome["failures"], 0)
        self.assertIsNone(count)

    def test_review_feedback_is_fixed_and_reviewed_again(self):
        review = '''set -eu; mkdir -p "$GIWRI_SCOPE_OUT/work"; cp -a "$GIWRI_SCOPE_IN_WORK/." "$GIWRI_SCOPE_OUT/work/"; if [ -f "$GIWRI_SCOPE_IN_WORK/count" ]; then d=done; else d=changes; fi; printf '{"decision":"%s","notes":"fix it"}' "$d" > "$GIWRI_SCOPE_OUT/review.json"'''
        fix = '''set -eu; test -f "$GIWRI_SCOPE_IN_REVIEW"; mkdir -p "$GIWRI_SCOPE_OUT/work"; cp -a "$GIWRI_SCOPE_IN_WORK/." "$GIWRI_SCOPE_OUT/work/"; chmod -R u+w "$GIWRI_SCOPE_OUT/work"; echo fixed > "$GIWRI_SCOPE_OUT/work/count"'''
        outcome, count = self.run_graph("review", {"review": review, "fix": fix}, ['brief="fixture"', 'rounds=2'])
        self.assertEqual(outcome["successes"], 1)
        self.assertEqual(count, "fixed\n")
        outcome, count = self.run_graph("review", {"review": review, "fix": fix}, ['brief="fixture"', 'rounds=1'])
        self.assertEqual(outcome["successes"], 0)
        self.assertIsNone(count)


if __name__ == "__main__":
    unittest.main()
