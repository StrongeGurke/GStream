"""Requests to the plugin test server name files. Checks that none leads out of its folder.

    python scripts/test_plugins_paths.py
"""
import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import test_plugins as p


class Inside(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        self.drive, self.outside = root / "drive", root / "outside"
        (self.drive / "Movies").mkdir(parents=True)
        self.outside.mkdir()
        (root / "drive-next-door").mkdir()
        patch = mock.patch.object(p, "DRIVE", self.drive)
        patch.start()
        self.addCleanup(patch.stop)

    def refused(self, *names):
        for name in names:
            with self.subTest(name=name), self.assertRaises(ValueError):
                p.inside(name)

    def test_names_below_the_folder(self):
        for name in ("", "Movies", "Movies/new.mkv"):
            self.assertEqual(p.inside(name), Path(os.path.realpath(self.drive / name)))

    def test_ways_out(self):
        self.refused("../outside", "Movies/../../outside", "../drive-next-door",
                     str(self.outside), "/etc/passwd")

    @unittest.skipUnless(os.name == "nt", "Windows paths")
    def test_windows_ways_out(self):
        self.refused("..\\outside", "C:\\Windows\\win.ini", "C:file", "\\Windows", "\\\\?\\C:\\Windows", "\\\\.\\pipe\\x")

    def test_link_leading_out(self):
        link = self.drive / "link"
        if os.name == "nt":  # a junction needs no special permission, unlike a symlink
            subprocess.run(["cmd", "/c", "mklink", "/J", str(link), str(self.outside)], check=True, capture_output=True)
            self.addCleanup(os.rmdir, link)
        else:
            link.symlink_to(self.outside)
        self.refused("link", "link/file", "link/missing/file")

    def test_other_computers_are_never_contacted(self):
        # Resolving \\host\share already connects to the host, so it has to be refused before that.
        real = os.path.realpath
        asked = []

        def spy(path, **kwargs):
            asked.append(os.fspath(path))
            return real(self.drive if "192.0.2.1" in os.fspath(path) else path, **kwargs)

        with mock.patch.object(os.path, "realpath", spy):
            for name in ("\\\\192.0.2.1\\share\\x", "//192.0.2.1/share/x"):
                with self.subTest(name=name), self.assertRaises(ValueError):
                    p.inside(name)
        self.assertFalse([a for a in asked if "192.0.2.1" in a])


if __name__ == "__main__":
    unittest.main()
