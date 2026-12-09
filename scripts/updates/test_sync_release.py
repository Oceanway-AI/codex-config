import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location("sync_release", Path(__file__).with_name("sync-release.py"))
sync = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sync)


class ReleasePublishTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.source = Path(self.temp.name) / "source"
        self.source.mkdir()
        self.root = Path(self.temp.name) / "web"
        self.verifications = []
        self.manifest = {"version": "0.1.4", "notes": "test", "pub_date": "2026-12-09T00:00:00Z",
                         "platforms": {platform: {"signature": "test signature", "url": "https://github.com/file"}
                                       for platform in sync.PLATFORMS}}
        for name in sync.FILES:
            (self.source / name).write_bytes(b"fixture package")
        self.write_manifest()

    def write_manifest(self):
        (self.source / "latest.json").write_text(json.dumps(self.manifest))
        self.write_checksums()

    def write_checksums(self):
        (self.source / "SHA256SUMS.txt").write_text("".join(
            f"{sync.digest(self.source / name)}  {name}\n" for name in ["latest.json", *sync.FILES]))

    def publish(self, verifier=None):
        return sync.publish(self.source, self.root, Path("test.pub"),
                            verifier=verifier or (lambda path, sig, key: self.verifications.append(path.name)))

    def test_publishes_all_platforms_only_after_signature_verification(self):
        self.publish()
        manifest = json.loads((self.root / "latest.json").read_text())
        self.assertEqual(self.verifications, list(sync.PLATFORMS.values()))
        for platform, name in sync.PLATFORMS.items():
            self.assertEqual(manifest["platforms"][platform]["url"], f"{sync.PUBLIC_BASE}/v0.1.4/{name}")
            self.assertEqual((self.root / "current" / name).read_bytes(), b"fixture package")

    def test_corrupted_download_preserves_published_release(self):
        self.publish()
        old = (self.root / "latest.json").read_bytes()
        (self.source / sync.FILES[0]).write_bytes(b"corrupt")
        with self.assertRaisesRegex(ValueError, "Checksum"):
            self.publish()
        self.assertEqual(old, (self.root / "latest.json").read_bytes())

    def test_signature_failure_publishes_nothing(self):
        def fail(*args):
            raise ValueError("Invalid signature")
        with self.assertRaisesRegex(ValueError, "signature"):
            self.publish(fail)
        self.assertFalse((self.root / "latest.json").exists())

    def test_missing_platform_cannot_replace_current(self):
        self.manifest["platforms"].pop("darwin-x86_64")
        self.write_manifest()
        with self.assertRaisesRegex(ValueError, "three desktop"):
            self.publish()
        self.assertFalse(self.root.exists())

    def test_republish_same_version_is_idempotent_but_different_content_is_rejected(self):
        self.publish()
        self.publish()
        (self.source / sync.FILES[0]).write_bytes(b"replacement")
        self.write_checksums()
        with self.assertRaisesRegex(ValueError, "immutable"):
            self.publish()
        self.assertEqual((self.root / "current" / sync.FILES[0]).read_bytes(), b"fixture package")

    def test_older_release_cannot_replace_newer(self):
        self.manifest["version"] = "0.1.5"
        self.write_manifest()
        self.publish()
        self.manifest["version"] = "0.1.4"
        self.write_manifest()
        with self.assertRaisesRegex(ValueError, "newer"):
            self.publish()
        self.assertEqual(json.loads((self.root / "latest.json").read_text())["version"], "0.1.5")

    def test_published_version_metadata_cannot_change(self):
        self.publish()
        old = (self.root / "latest.json").read_bytes()
        self.manifest["notes"] = "changed release"
        self.write_manifest()
        with self.assertRaisesRegex(ValueError, "immutable"):
            self.publish()
        self.assertEqual((self.root / "latest.json").read_bytes(), old)


if __name__ == "__main__":
    unittest.main()
