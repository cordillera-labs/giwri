#!/usr/bin/env python3
"""Hermetic tests for the spike evidence collector (not kernel conformance)."""

import pathlib
import unittest
from unittest import mock

import s0


class InventoryTests(unittest.TestCase):
    def test_mount_is_matched_to_cgroup_membership(self):
        def fake_read(path):
            return {
                "/proc/self/cgroup": "0::/user.slice/u1000/workbench\n",
                "/proc/self/mountinfo": "44 23 0:23 /user.slice /sys/fs/cgroup rw - cgroup2 cgroup rw\n",
            }.get(str(path))

        with mock.patch.object(s0, "read", side_effect=fake_read):
            location, failure = s0.cgroup_location()
        self.assertIsNone(failure)
        self.assertEqual(location, pathlib.Path("/sys/fs/cgroup/u1000/workbench"))

    def test_v1_cgroup_has_no_controlling_path(self):
        def fake_read(path):
            if str(path) == "/proc/self/cgroup":
                return "2:cpu,cpuacct:/foo\n"
            return "22 12 0:99 / /sys/fs/cgroup rw - cgroup cgroup rw"

        with mock.patch.object(s0, "read", side_effect=fake_read):
            loc, failure = s0.cgroup_location()
        self.assertIsNone(loc)
        self.assertIn("no unified", failure)

    def test_exercise_statuses_preserve_refusal(self):
        with mock.patch.object(s0.shutil, "which", return_value=None):
            report = s0.namespace_probe()
        self.assertEqual(report["status"], "not_available")
        self.assertNotEqual(report["status"], "observed")

    def test_cow_fallback_never_mutates_source(self):
        with mock.patch.object(s0.fcntl, "ioctl", side_effect=OSError(95, "reflink unsupported")):
            report = s0.cow_probe()
        self.assertEqual(report["status"], "observed")
        self.assertFalse(report["evidence"]["reflink_available"])
        self.assertTrue(report["evidence"]["immutable_source_unchanged"])

    def test_cgroup_active_refuses_before_creation_without_v2(self):
        with mock.patch.object(s0, "cgroup_location", return_value=(None, "missing")):
            report = s0.cgroup_probe_active()
        self.assertEqual(report["status"], "not_available")
        self.assertEqual(report["evidence"]["reason"], "missing")


    def test_cgroup_active_refuses_running_as_root(self):
        with (
            mock.patch.object(s0, "cgroup_location", return_value=(pathlib.Path("/sys/fs/cgroup"), None)),
            mock.patch.object(s0.os, "geteuid", return_value=0),
        ):
            report = s0.cgroup_probe_active()
        self.assertEqual(report["status"], "refused")
        self.assertIn("unprivileged", report["evidence"]["reason"])

    def test_cgroup_active_requires_delegated_pids_controller(self):
        def fake_read(path):
            if str(path).endswith("cgroup.controllers"):
                return "cpu memory pids"
            if str(path).endswith("cgroup.subtree_control"):
                return "cpu memory"
            return None

        with (
            mock.patch.object(s0, "cgroup_location", return_value=(pathlib.Path("/sys/fs/cgroup"), None)),
            mock.patch.object(s0.os, "geteuid", return_value=1000),
            mock.patch.object(s0, "read", side_effect=fake_read),
        ):
            report = s0.cgroup_probe_active()
        self.assertEqual(report["status"], "not_available")
        self.assertIn("not delegated", report["evidence"]["reason"])


if __name__ == "__main__":
    unittest.main()
