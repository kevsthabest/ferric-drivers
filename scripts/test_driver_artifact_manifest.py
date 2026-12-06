from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from scripts.driver_artifact_manifest import manifest


class DriverArtifactManifestTests(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.out = Path(temp.name)
        for name in ("NORMAL.JLM", "START.COM", "WIFIGATE.BAT"):
            (self.out / name).write_bytes(b"baseline")

    def test_detects_added_removed_and_changed_outputs(self):
        baseline = manifest(self.out)
        extra = self.out / "extra.jlm"
        extra.write_bytes(b"unexpected")
        self.assertNotEqual(manifest(self.out), baseline)
        extra.unlink()
        (self.out / "NORMAL.JLM").write_bytes(b"changed")
        self.assertNotEqual(manifest(self.out), baseline)
        (self.out / "START.COM").unlink()
        with self.assertRaises(ValueError):
            manifest(self.out)

    def test_isolated_nested_package_excluded(self):
        baseline = manifest(self.out)
        nested = self.out / "cardbus-prep"
        nested.mkdir()
        (nested / "CBPREP.JLM").write_bytes(b"fixture")
        self.assertEqual(manifest(self.out), baseline)

    def test_symlink_refused(self):
        (self.out / "OTHER.COM").symlink_to("START.COM")
        with self.assertRaisesRegex(ValueError, "non-regular"):
            manifest(self.out)


if __name__ == "__main__":
    unittest.main()
