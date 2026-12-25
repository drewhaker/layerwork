"""Run offline with python3 -B -m unittest discover -s packaging/macos."""

import plistlib
import tarfile
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import build
import smoke


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def test_app_metadata_uses_the_current_crate_version(self):
        version = smoke.crate_version()
        info = plistlib.loads(plistlib.dumps(build.metadata(version)))
        self.assertEqual(info["CFBundleIdentifier"], "org.layerwork.Layerwork")
        self.assertEqual(info["LSMinimumSystemVersion"], "15.0")
        self.assertEqual(info["CFBundleVersion"], version)
        self.assertEqual(info["CFBundleShortVersionString"], version)
        self.assertIn("phone", info["NSLocalNetworkUsageDescription"])

    def test_step_notices_follow_exact_linked_formula_versions(self):
        licenses = self.root / "Licenses"
        licenses.mkdir()
        manifest = ""
        for formula, files in smoke.NOTICES.items():
            location = Path("Cellar") / formula / "1.2.3"
            for name in (*files, f".brew/{formula}.rb"):
                source = self.root / location / name
                source.parent.mkdir(parents=True, exist_ok=True)
                source.write_text(name)
            manifest += f"{location}/lib/{formula}.dylib\n"
        build.notices(licenses, self.root, manifest)
        self.assertEqual((licenses / "step-dylibs.txt").read_text(), manifest)
        self.assertIn("FreeType Team", (licenses / "Third-Party.txt").read_text(encoding="utf-8"))
        for formula, files in smoke.NOTICES.items():
            for name in files:
                self.assertEqual((licenses / formula / Path(name).name).read_text(), name)
        with self.assertRaisesRegex(RuntimeError, "new STEP dependency"):
            build.notices(licenses, self.root, "Cellar/new/1.0/lib/new.dylib\n")

    def test_bundle_carries_the_project_license_and_notice(self):
        binary = self.root / "test-executable"
        binary.write_bytes(b"test")
        with patch.object(build, "make_icon"), patch.object(build, "run"), \
                patch.object(build.bundle_macos, "bundle"):
            app = build.stage(self.root, binary, binary, self.root, smoke.crate_version())
        for name in ("LICENSE", "NOTICE"):
            installed = app / "Contents/Resources/Licenses" / name
            self.assertEqual(installed.read_bytes(), (smoke.ROOT / name).read_bytes())

    def test_archive_retains_executable_bits_and_omits_builder_ownership(self):
        app = self.root / "Layerwork.app"
        main = app / "Contents/MacOS/layerwork"
        main.parent.mkdir(parents=True)
        main.write_bytes(b"executable")
        main.chmod(0o755)
        tarball = self.root / "Layerwork.tar.gz"
        build.archive(app, tarball)
        with tarfile.open(tarball, "r:gz") as archive:
            item = archive.getmember("Layerwork.app/Contents/MacOS/layerwork")
            self.assertEqual((item.uid, item.gid, item.uname, item.gname), (0, 0, "", ""))
            self.assertTrue(item.mode & 0o111)
        with patch.object(smoke, "verify_app") as verify, patch("builtins.print"):
            smoke.check(tarball, "0.9.0")
            verify.assert_called_once()

    def test_archive_rejects_links_and_parent_traversal_before_launch(self):
        tarball = self.root / "broken.tar.gz"
        for member in [tarfile.TarInfo("Layerwork.app/../unsafe"), tarfile.TarInfo("Layerwork.app/link")]:
            if member.name.endswith("link"):
                member.type = tarfile.SYMTYPE
                member.linkname = "../unsafe"
            with tarfile.open(tarball, "w:gz") as archive:
                archive.addfile(member)
            with self.assertRaisesRegex(RuntimeError, "Unexpected entry"):
                smoke.check(tarball, "0.9.0")

    def test_detaches_disk_image_even_when_a_check_fails(self):
        with patch.object(smoke, "run") as run:
            with self.assertRaisesRegex(RuntimeError, "failed smoke test"):
                with smoke.mounted(self.root / "image.dmg") as root:
                    raise RuntimeError("failed smoke test")
        self.assertIn("-readonly", run.call_args_list[0].args)
        run.assert_called_with("hdiutil", "detach", "-quiet", root)
        self.assertFalse(root.exists())


if __name__ == "__main__":
    unittest.main()
