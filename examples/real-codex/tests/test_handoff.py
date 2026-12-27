"""Run the script that saves an undelivered change, on small trees."""
from pathlib import Path
import os
import subprocess
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / "handoff.sh"


class HandoffTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.original, self.work, self.out = (self.root / name for name in ("original", "work", "out"))
        for tree in (self.original, self.work):
            (tree / "src").mkdir(parents=True)
            (tree / ".gitignore").write_text("*.ignored\n")
            (tree / "same.txt").write_text("same\n")

    def handoff(self, *reports):
        subprocess.run(["bash", SCRIPT, self.original, self.work, self.out, *map(str, reports)], check=True, capture_output=True, text=True)
        [self.saved] = self.out.iterdir()
        return (self.saved / "feedback.txt").read_text()

    def apply(self, tree):
        subprocess.run(["git", "apply", self.saved / "change.patch"], cwd=tree, check=True, env={**os.environ, "GIT_CEILING_DIRECTORIES": str(self.root)})

    def test_the_patch_turns_the_original_into_the_work(self):
        (self.original / "src/edit.txt").write_text("old\n")
        (self.original / "src/gone.txt").write_text("gone\n")
        (self.work / "src/edit.txt").write_text("new\n")
        (self.work / "src/added.txt").write_text("added\n")
        (self.work / "src/kept.ignored").write_text("a captured file is never left out\n")
        (self.work / "src/data.bin").write_bytes(bytes(range(256)))
        (self.work / "run.sh").write_text("#!/bin/sh\n")
        (self.work / "run.sh").chmod(0o755)
        self.assertEqual(self.handoff(), "")
        self.apply(self.original)
        def contents(tree):
            return {str(p.relative_to(tree)): (p.read_bytes(), os.access(p, os.X_OK)) for p in tree.rglob("*") if p.is_file()}
        self.assertEqual(contents(self.original), contents(self.work))

    def test_no_change_is_an_empty_patch(self):
        self.handoff()
        self.assertEqual((self.saved / "change.patch").read_text(), "")

    def test_each_change_is_saved_beside_the_others(self):
        for text in ("one\n", "two\n"):
            (self.work / "same.txt").write_text(text)
            subprocess.run(["bash", SCRIPT, self.original, self.work, self.out], check=True)
        self.assertEqual(len(list(self.out.iterdir())), 2)

    def test_feedback_names_each_report_that_exists_and_keeps_the_end_of_a_long_one(self):
        report, review = self.root / "report.txt", self.root / "review.json"
        report.write_text("start\n" + "x" * 100_000 + "\nthe failure\n")
        review.write_text('{"notes":"fix it"}')
        feedback = self.handoff(report, self.root / "absent", "", review)
        self.assertLess(len(feedback.encode()), 65536, "it fits the feedback argument")
        self.assertIn("===== report.txt =====", feedback)
        self.assertIn("the failure\n", feedback)
        self.assertNotIn("start", feedback)
        self.assertTrue(feedback.endswith('===== review.json =====\n{"notes":"fix it"}\n'), feedback[-80:])


if __name__ == "__main__":
    unittest.main()
