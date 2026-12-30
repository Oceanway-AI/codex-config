"""Run with python3 -B .github/test_check_delivery.py from the project root."""
import json
from pathlib import Path
import tempfile
import unittest

from check_delivery import check


class DeliveryTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name).resolve()
        self.file = self.root / "delivery.json"
        self.doc = json.loads(Path("deploy/delivery.json").read_text())

    def reject(self):
        self.file.write_text(json.dumps(self.doc))
        with self.assertRaises(ValueError):
            check(self.root)

    def test_inventory_only(self):
        result = check(Path("deploy"))
        self.assertIs(result["executionAuthorized"], False)
        self.assertEqual(result["routes"], {
            'config-desktop/preview': None,
            'config-desktop/production': None,
        })

    def test_targets_and_fields_are_exact(self):
        for unit in self.doc["units"]:
            for env, route in unit["environments"].items():
                for key, value in (("target", "ow4" if route["target"] != "ow4" else "ow-test2"),
                                   ("adapter", None), ("acceptance", None), ("approved", True)):
                    with self.subTest(service=unit["service"], env=env, key=key):
                        unit["environments"][env] = {**route, key: value}
                        self.reject()
                        unit["environments"][env] = route

    def test_unknown_environment(self):
        self.doc["units"][0]["environments"]["test"] = {"target": "ow-test2"}
        self.reject()

    def test_exact_units_and_artifacts(self):
        units = self.doc["units"]
        unit = units.pop()
        self.reject()
        units.extend([unit, unit])
        self.reject()
        units.pop()
        unit["artifacts"].popitem()
        self.reject()

    def test_identity_and_extra_fields(self):
        for key, value in (("schema", "ow.delivery/v1"), ("project", "other"),
                           ("executionAuthorized", True)):
            with self.subTest(key=key):
                original = self.doc
                self.doc = {**original, key: value}
                self.reject()
                self.doc = original

    def test_duplicate_keys_and_symlinks(self):
        raw = json.dumps(self.doc)
        self.file.write_text(raw.replace('"target":', '"target": null, "target":', 1))
        with self.assertRaises(ValueError):
            check(self.root)
        self.file.unlink()
        self.file.symlink_to(Path("deploy/delivery.json").resolve())
        with self.assertRaises(ValueError):
            check(self.root)


if __name__ == "__main__":
    unittest.main()
