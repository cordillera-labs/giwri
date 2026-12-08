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
    start = doc.index('[ritual.runtime.agent]')
    end = doc.index('[ritual.argument.', start)
    runtime = ''
    for name in ("agent", "toolchain"):
        runtime += f'[ritual.runtime.{name}]\n[ritual.runtime.{name}.source.nix]\nnixpkgs = "{PIN}"\npackages = ["bash", "coreutils"]\n\n'
    return doc[:start] + runtime + doc[end:]


@unittest.skipUnless(os.environ.get("GIWRI_GRAPH_TESTS") == "1", "requires sandbox and Nix")
class GraphTests(unittest.TestCase):
    def run_graph(self, kind, commands, args):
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
            result = subprocess.run(cmd, text=True, capture_output=True, timeout=600)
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
            output = root / "giwri-results" / ("implemented" if kind == "implement" else "reviewed")
            count = (output / "count").read_text() if (output / "count").exists() else None
            return data["payload"]["outcome"], count

    def test_build_failure_retries_and_feedback_reaches_agent(self):
        implement = '''set -eu; mkdir -p "$GIWRI_SCOPE_OUT/work"; cp -a "$GIWRI_SCOPE_IN_WORK/." "$GIWRI_SCOPE_OUT/work/"; chmod -R u+w "$GIWRI_SCOPE_OUT/work"; n=0; [ ! -f "$GIWRI_SCOPE_OUT/work/count" ] || n=$(cat "$GIWRI_SCOPE_OUT/work/count"); if [ "$n" -gt 0 ]; then test -f "${GIWRI_SCOPE_IN_FEEDBACK:-/missing}"; test -f "${GIWRI_SCOPE_IN_SESSION:-/missing}/history"; fi; mkdir -p "$GIWRI_SCOPE_OUT/session"; echo transcript > "$GIWRI_SCOPE_OUT/session/history"; echo $((n+1)) > "$GIWRI_SCOPE_OUT/work/count"; echo summary > "$GIWRI_SCOPE_OUT/summary.txt"'''
        gate = '''n=$(cat "$GIWRI_SCOPE_IN_WORK/count"); echo "test feedback" > "$GIWRI_SCOPE_OUT/report.txt"; [ "$n" -ge 2 ]'''
        outcome, count = self.run_graph("implement", {"implement": implement, "build_test": gate}, ['task="fixture"', 'attempts=2'])
        self.assertEqual(outcome["successes"], 1)
        self.assertEqual(count, "2\n")
        outcome, count = self.run_graph("implement", {"implement": implement, "build_test": gate}, ['task="fixture"', 'attempts=1'])
        self.assertEqual(outcome["successes"], 0)
        self.assertEqual(outcome["exhausted"], 1)
        self.assertIsNone(count)

    def test_agent_failure_never_delivers(self):
        outcome, count = self.run_graph("implement", {"implement": "exit 42"}, ['task="fixture"'])
        self.assertEqual(outcome["successes"], 0)
        self.assertIsNone(count)

    def test_invalid_review_contract_never_delivers(self):
        review = '''mkdir -p "$GIWRI_SCOPE_OUT/work"; printf not-json > "$GIWRI_SCOPE_OUT/review.json"'''
        outcome, count = self.run_graph("review", {"review": review}, ['brief="fixture"'])
        self.assertEqual(outcome["successes"], 0)
        self.assertGreater(outcome["failures"], 0)
        self.assertIsNone(count)

    def test_review_feedback_is_fixed_and_reviewed_again(self):
        review = '''set -eu; mkdir -p "$GIWRI_SCOPE_OUT/work"; cp -a "$GIWRI_SCOPE_IN_WORK/." "$GIWRI_SCOPE_OUT/work/"; if [ -f "$GIWRI_SCOPE_IN_WORK/count" ]; then test -f "${GIWRI_SCOPE_IN_SESSION:-/missing}/history"; d=done; else d=changes; fi; mkdir -p "$GIWRI_SCOPE_OUT/session"; echo review > "$GIWRI_SCOPE_OUT/session/history"; printf '{"decision":"%s","notes":"fix it"}' "$d" > "$GIWRI_SCOPE_OUT/review.json"'''
        fix = '''set -eu; test -f "$GIWRI_SCOPE_IN_REVIEW"; mkdir -p "$GIWRI_SCOPE_OUT/work"; cp -a "$GIWRI_SCOPE_IN_WORK/." "$GIWRI_SCOPE_OUT/work/"; chmod -R u+w "$GIWRI_SCOPE_OUT/work"; mkdir -p "$GIWRI_SCOPE_OUT/session"; echo fix > "$GIWRI_SCOPE_OUT/session/history"; echo fixed > "$GIWRI_SCOPE_OUT/work/count"'''
        outcome, count = self.run_graph("review", {"review": review, "fix": fix}, ['brief="fixture"', 'rounds=2'])
        self.assertEqual(outcome["successes"], 1)
        self.assertEqual(count, "fixed\n")
        outcome, count = self.run_graph("review", {"review": review, "fix": fix}, ['brief="fixture"', 'rounds=1'])
        self.assertEqual(outcome["successes"], 0)
        self.assertIsNone(count)


if __name__ == "__main__":
    unittest.main()
