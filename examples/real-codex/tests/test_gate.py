"""Exercise the test gate with a controllable cargo process."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

GATE = Path(__file__).resolve().parents[1] / "test-gate.sh"
TEST_ROOT = Path(__file__).resolve().parents[3] / "target" / "real-codex-tests"


class TestGate(unittest.TestCase):
    def run_gate(self, status, build_status=0):
        TEST_ROOT.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=TEST_ROOT) as directory:
            root = Path(directory)
            (root / "bin").mkdir()
            cargo = root / "bin" / "cargo"
            cargo.write_text('#!/bin/sh\nprintf "%s\\n" "$*"\n[ "$1" = build ] && exit "$BUILD_STATUS"\nexit "$CARGO_STATUS"\n')
            cargo.chmod(0o755)
            work = root / "work"
            work.mkdir()
            report = root / "report.txt"
            env = dict(os.environ, PATH=f'{root / "bin"}:{os.environ["PATH"]}', CARGO_STATUS=str(status), BUILD_STATUS=str(build_status))
            result = subprocess.run(["sh", str(GATE), str(work), str(report)], env=env, capture_output=True)
            return result.returncode, report.read_text() if report.exists() else None

    def test_success_requires_workspace_suite(self):
        status, report = self.run_gate(0)
        self.assertEqual(status, 0)
        self.assertIn("build --workspace --all-features", report)
        self.assertIn("test --workspace --all-features", report)

    def test_failing_suite_is_not_success_and_keeps_feedback(self):
        status, report = self.run_gate(101)
        self.assertEqual(status, 1)
        self.assertIn("build --workspace --all-features", report)
        self.assertIn("test --workspace --all-features", report)

    def test_build_failure_stops_before_tests(self):
        status, report = self.run_gate(0, build_status=101)
        self.assertEqual(status, 1)
        self.assertIn("build --workspace --all-features", report)
        self.assertNotIn("test --workspace --all-features", report)

    def test_tool_failure_is_not_an_ordinary_test_failure(self):
        status, report = self.run_gate(127)
        self.assertNotIn(status, (0, 1))
        self.assertIn("build --workspace --all-features", report)
        self.assertIn("test --workspace --all-features", report)


if __name__ == "__main__":
    unittest.main()
