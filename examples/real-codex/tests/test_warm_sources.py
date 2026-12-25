"""Exercise the cached source copy that lets Cargo trust a warm target."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / "warm-sources.sh"
OLD = 1_000_000_000


@unittest.skipUnless(shutil.which("rsync"), "requires rsync")
class TestWarmSources(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.work = Path(directory.name) / "work"
        self.cache = Path(directory.name) / "cache"
        self.work.mkdir()
        self.cache.mkdir()
        for name in ("a.rs", "b.rs"):
            (self.work / name).write_text(name)

    def run_script(self, *arguments):
        subprocess.run(["bash", str(SCRIPT), *map(str, arguments)], check=True)

    def sync(self):
        self.run_script("sync", self.work, self.cache)

    def built(self):
        """A visit that built from the copy long ago, then recorded it."""
        self.sync()
        for name in ("a.rs", "b.rs"):
            os.utime(self.cache / "src" / name, (OLD, OLD))
        self.run_script("record", self.cache)

    def rebuilt(self):
        return {path.name for path in (self.cache / "src").iterdir() if path.stat().st_mtime != OLD}

    def test_only_a_changed_file_looks_new(self):
        self.built()
        (self.work / "a.rs").write_text("same length?"[:4])
        for path in self.work.iterdir():
            os.utime(path)
        self.sync()
        self.assertEqual(self.rebuilt(), {"a.rs"})
        self.assertEqual((self.cache / "src/a.rs").read_text(), "same")

    def test_a_removed_file_is_removed(self):
        self.built()
        (self.work / "b.rs").unlink()
        self.sync()
        self.assertEqual([path.name for path in (self.cache / "src").iterdir()], ["a.rs"])

    def test_sources_another_visit_merged_in_are_not_trusted(self):
        self.built()
        # A parallel visit's source, beside the target this record describes.
        (self.cache / "src/a.rs").write_text("other")
        os.utime(self.cache / "src/a.rs", (OLD - 5, OLD - 5))
        (self.work / "a.rs").write_text("other")
        self.sync()
        self.assertEqual(self.rebuilt(), {"a.rs", "b.rs"})

    def test_a_copy_without_a_record_is_not_trusted(self):
        self.built()
        (self.cache / "sources").unlink()
        self.sync()
        self.assertEqual(self.rebuilt(), {"a.rs", "b.rs"})


if __name__ == "__main__":
    unittest.main()
