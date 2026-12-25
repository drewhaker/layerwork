"""Offline checks for the release-time Mach-O relinker, including on Linux."""

import subprocess
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import bundle_macos as bundle
from bundle_macos import Commands


class TestBundle(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name).resolve()
        self.contents = self.root / "Test App.app/Contents"
        self.helper = self.contents / "MacOS/layerwork-step"
        self.helper.parent.mkdir(parents=True)
        self.helper.write_bytes(b"original")
        self.prefix = self.root / "Test Brew"
        self.libs = self.prefix / "Cellar/opencascade/8.0/lib"
        self.libs.mkdir(parents=True)
        self.step = self.libs / "libTKDESTEP.8.dylib"
        self.step.touch()
        self.kernel = self.libs / "libTKernel.8.dylib"
        self.kernel.touch()
        self.commands = {
            self.helper: Commands(["@rpath/" + self.step.name], [str(self.libs)], None),
            self.step: Commands(
                ["@rpath/" + self.kernel.name, "/usr/lib/libSystem.B.dylib"],
                ["$ORIGIN"], str(self.step)
            ),
            self.kernel: Commands(
                ["@loader_path/" + self.step.name], ["@loader_path/../lib"], str(self.kernel)
            ),
        }

    def test_reads_macho_names_with_spaces_and_ignores_the_library_id(self):
        listing = """Load command 0
        cmd LC_ID_DYLIB
       name /old path/identity.dylib (offset 24)
Load command 1
        cmd LC_LOAD_WEAK_DYLIB
       name @rpath/my lib.dylib (offset 24)
Load command 2
        cmd LC_RPATH
       path @loader_path/../some path (offset 12)
"""
        with patch.object(subprocess, "check_output", return_value=listing):
            self.assertEqual(bundle.inspect(self.step), Commands(
                ["@rpath/my lib.dylib"], ["@loader_path/../some path"], "/old path/identity.dylib"
            ))

    def test_transitive_run_paths_and_cycles(self):
        with patch.object(bundle, "inspect", side_effect=self.commands.__getitem__):
            plan = bundle.closure(self.helper, self.prefix)
        self.assertEqual(set(plan), set(self.commands))
        self.assertEqual(plan[self.helper][1], {
            "@rpath/" + self.step.name: "@loader_path/../Frameworks/" + self.step.name
        })
        self.assertEqual(plan[self.step][1], {
            "@rpath/" + self.kernel.name: "@loader_path/" + self.kernel.name
        })

    def test_rejects_missing_or_escaped_libraries(self):
        self.kernel.unlink()
        with patch.object(bundle, "inspect", side_effect=self.commands.__getitem__):
            with self.assertRaisesRegex(ValueError, "Missing"):
                bundle.closure(self.helper, self.prefix)
            outside = self.root / "untrusted.dylib"
            outside.touch()
            self.commands[self.step].loads.append(str(outside))
            self.kernel.touch()
            with self.assertRaisesRegex(ValueError, "non-Homebrew"):
                bundle.closure(self.helper, self.prefix)

    def test_rejects_same_basename_from_two_formulas(self):
        duplicate = self.prefix / "Cellar/other/1/lib" / self.kernel.name
        duplicate.parent.mkdir(parents=True)
        duplicate.touch()
        self.commands[self.step].loads.append(str(duplicate))
        with patch.object(bundle, "inspect", side_effect=self.commands.__getitem__):
            with self.assertRaisesRegex(ValueError, "Conflicting"):
                bundle.closure(self.helper, self.prefix)

    def test_failed_rewrite_leaves_the_helper_and_other_frameworks_intact(self):
        frameworks = self.contents / "Frameworks"
        frameworks.mkdir()
        existing = frameworks / self.step.name
        existing.write_bytes(b"other")
        with patch.object(bundle, "inspect", side_effect=self.commands.__getitem__):
            with self.assertRaises(FileExistsError):
                bundle.bundle(self.helper, self.prefix)
            self.assertEqual(existing.read_bytes(), b"other")
            existing.rename(frameworks / "other.dylib")
            with patch.object(bundle, "relocate", side_effect=ValueError("bad rewrite")):
                with self.assertRaisesRegex(ValueError, "bad rewrite"):
                    bundle.bundle(self.helper, self.prefix)
        self.assertEqual(self.helper.read_bytes(), b"original")
        self.assertEqual(list(frameworks.iterdir()), [frameworks / "other.dylib"])


if __name__ == "__main__":
    unittest.main()
