"""Exercise the release boundary with synthetic packages and no GitHub credentials."""
import json
from pathlib import Path
import tempfile
import unittest

import prepare


class DraftTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.source = self.root / "artifacts"
        self.out = self.root / "draft"
        self.commit = "a" * 40
        self.version = "0.9.0"
        for file, contents in {
            "crates/app/Cargo.toml": '[package]\nversion = "0.9.0"',
            "Formula/layerwork.rb": f'url "{prepare.REPO}.git", tag: "0.9.0"',
            "CHANGELOG.md": "# Changelog\n## 0.9.0 · 2026-12-25\n- [Guide](docs/testing.md) [Start](README.md)\n## 0.8.1 · 2026-12-25\n- Older",
            "artifacts/ubuntu/layerwork_0.9.0_amd64.deb": "Linux",
            "artifacts/macos/Layerwork-0.9.0-macos-arm64.tar.gz": "Mac",
            "artifacts/macos/Layerwork-0.9.0-macos-arm64.dmg": "Mac",
            "artifacts/windows/Layerwork-0.9.0-windows-x86_64-setup.exe": "Windows",
        }.items():
            path = self.root / file
            path.parent.mkdir(exist_ok=True, parents=True)
            path.write_text(contents, encoding="utf-8")
        for os_name, platform in [("linux", "x86_64_linux"), ("macos", "arm64_sequoia")]:
            folder = self.source / f"brew-{os_name}"
            folder.mkdir()
            base = f"layerwork--0.9.0.{platform}.bottle"
            archive = folder / f"{base}.tar.gz"
            archive.write_bytes(b"test bottle")
            info = {
                "filename": archive.name.replace("--", "-"),
                "local_filename": archive.name,
                "sha256": prepare.digest(archive),
            }
            data = {prepare.TAP: {
                "formula": {"name": "layerwork", "pkg_version": self.version, "tap_git_revision": self.commit},
                "bottle": {"tags": {platform: info}},
            }}
            (folder / f"{base}.json").write_text(json.dumps(data), encoding="utf-8")

    def stage(self):
        prepare.prepare(self.root, self.version, self.commit, self.source, self.out)

    def test_complete_release(self):
        self.stage()
        assets = self.out / "assets"
        checks = (assets / "SHA256SUMS").read_text().splitlines()
        self.assertEqual(len(checks), 6)
        self.assertEqual(len(list(assets.iterdir())), 7)
        for line in checks:
            digest, name = line.split("  ")
            self.assertEqual(digest, prepare.digest(assets / name))
            self.assertNotIn("--", name)
            self.assertFalse(name.endswith(".json"))
        notes = (self.out / "notes.md").read_text()
        self.assertIn("Under construction", notes)
        self.assertIn("/blob/0.9.0/docs/testing.md", notes)
        self.assertIn("[Start](https://github.com/mahaker1219/layerwork/blob/0.9.0/README.md)", notes)
        self.assertIn("[Installation](https://github.com/mahaker1219/layerwork/blob/0.9.0/installation.md)", notes)
        self.assertIn("[Quickstart](https://github.com/mahaker1219/layerwork/blob/0.9.0/quickstart.md)", notes)
        self.assertNotIn("Older", notes)
        with self.assertRaises(FileExistsError):
            self.stage()

    def test_corrupted_bottle(self):
        next((self.source / "brew-linux").glob("*.gz")).write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "Unverified"):
            self.stage()
        self.assertFalse(self.out.exists())

    def test_different_commit(self):
        self.commit = "b" * 40
        with self.assertRaisesRegex(ValueError, "different build"):
            self.stage()

    def test_extra_file(self):
        (self.source / "windows/unreviewed.exe").write_bytes(b"extra")
        with self.assertRaisesRegex(ValueError, "Unexpected"):
            self.stage()

    def test_missing_and_empty_installer(self):
        installer = next((self.source / "windows").iterdir())
        installer.write_bytes(b"")
        with self.assertRaisesRegex(ValueError, "nonempty"):
            self.stage()
        installer.unlink()
        with self.assertRaisesRegex(ValueError, "Unexpected"):
            self.stage()

    def test_bad_version(self):
        for tag in ("v0.9.0", "0.8.1", "00.9.0", "main", "../0.9.0"):
            with self.subTest(tag=tag), self.assertRaises(ValueError):
                prepare.release_notes(self.root, tag)

    def test_stale_changelog(self):
        (self.root / "CHANGELOG.md").write_text("# History\n## 0.8.1 · 2026-12-25\nold")
        with self.assertRaisesRegex(ValueError, "changelog"):
            self.stage()
