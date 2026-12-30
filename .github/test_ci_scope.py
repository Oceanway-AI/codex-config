"""Run from the repo root with python3 .github/test_ci_scope.py."""
import os
import tempfile
import unittest
from pathlib import Path

from ci_scope import GOVERNANCE, WORKFLOWS, check_document, classify, git, prose, select


class Scope(unittest.TestCase):
    def test_inputs_and_unknowns_are_not_docs(self):
        for path in ["docs/openapi/spec.md", "docs/contracts.md", "docs/generated.md",
                     ".github/workflows/build.yml", ".github/ci_scope.py", "pnpm-lock.yaml",
                     "web/src/content/README.md", "backend/builtin/x/SKILL.md", "docs/input.mdx",
                     "docs/verification/a.md", "vendor/example/README.md", "unknown.md"]:
            self.assertFalse(prose(path), path)
        for path in ["AGENTS.md", "README.md", "docs/guide.md",
                     "apps/desktop/src-tauri/src/oceanway_images/README.md"]:
            self.assertTrue(prose(path), path)

    def test_candidate_tree(self):
        original = Path.cwd()
        with tempfile.TemporaryDirectory() as tmp:
            try:
                os.chdir(tmp)
                git("init", "-q")
                def commit():
                    git("add", "-A")
                    git("-c", "user.name=CI", "-c", "user.email=ci@example.invalid",
                        "-c", "commit.gpgsign=false", "commit", "-qm", "fixture")
                    return git("rev-parse", "HEAD").decode().strip()

                Path("app.py").write_text("a\n")
                base = commit()
                Path("README.md").write_text("[app](app.py)\n")
                doc = commit()
                self.assertEqual(classify(base, doc), ["README.md"])
                check_document(doc, "README.md")
                for missing in [None, "0" * 40, "f" * 40, doc]:
                    self.assertIsNone(classify(missing, doc))
                Path("app.py").write_text("b\n")
                code = commit()
                Path("README.md").write_text("[bad](gone.md)\n")
                mixed = commit()
                self.assertIsNone(classify(doc, mixed))
                self.assertEqual(classify(code, mixed), ["README.md"])
                with self.assertRaises(ValueError):
                    check_document(mixed, "README.md")
                Path("README.md").rename("AGENTS.md")
                renamed = commit()
                self.assertIsNone(classify(mixed, renamed))
                Path("AGENTS.md").unlink()
                deleted = commit()
                self.assertIsNone(classify(renamed, deleted))
                Path("README.md").symlink_to("app.py")
                self.assertIsNone(classify(deleted, commit()))
            finally:
                os.chdir(original)


    def test_delivery_scope_and_packaging_inputs(self):
        original = Path.cwd()
        workflows = {p: Path(p).read_bytes() for p in WORKFLOWS}
        try:
            with tempfile.TemporaryDirectory() as root:
                os.chdir(root)
                git("init", "-q")
                git("config", "user.email", "ci@example.invalid")
                git("config", "user.name", "CI")

                def write(path, data):
                    p = Path(path)
                    p.parent.mkdir(parents=True, exist_ok=True)
                    p.write_bytes(data)

                def commit():
                    git("add", "-A")
                    git("commit", "-qm", "fixture")
                    return git("rev-parse", "HEAD").decode().strip()

                for path, data in workflows.items():
                    write(path, data)
                base = commit()
                write("AGENTS.md", b"# Rules\n")
                docs = commit()
                self.assertEqual(select(base, docs)[0], "docs")
                for path in GOVERNANCE - WORKFLOWS.keys():
                    write(path, b"check\n")
                for path, data in workflows.items():
                    write(path, data.replace(b"  scope:\n", b"  scope:\n    # scope change\n", 1))
                write("docs/USER_GUIDE.md", b"# Guide\n")
                policy = commit()
                self.assertEqual(select(base, policy)[0], "governance")
                for path in ["apps/desktop/package.json", "apps/desktop/src/app.ts",
                             "apps/desktop/src-tauri/Cargo.lock", "deploy/config.json",
                             ".github/workflows/release.yml", "README.unknown"]:
                    write(path, b"change\n")
                    self.assertEqual(select(base, commit())[0], "full", path)
                    Path(path).unlink()
                for path, data in workflows.items():
                    write(path, data + b"      - run: echo native-job-changed\n")
                    self.assertEqual(select(base, commit())[0], "full")
                    write(path, data)
                path = ".github/workflows/build.yml"
                data = workflows[path]
                for changed in [
                    data.replace(b"permissions:", b"env:\n  RUSTFLAGS: -Copt-level=1\npermissions:", 1),
                    data.replace(b"      - uses: pnpm/action-setup@", b"      - run: echo prepare\n      - uses: pnpm/action-setup@", 1),
                    data.replace(b"pnpm tauri build", b"pnpm tauri build --debug", 1),
                ]:
                    write(path, changed)
                    self.assertEqual(select(base, commit())[0], "full")
                write(path, data)
                for bad in [None, "0" * 40, "missing"]:
                    self.assertEqual(select(bad, policy)[0], "full")
                Path(".github/check_delivery.py").unlink()
                self.assertEqual(select(policy, commit())[0], "full")
        finally:
            os.chdir(original)

    def test_automatic_and_manual_modes(self):
        # Never suppress a required PR check via trigger path filters.
        desktop = Path(".github/workflows/build.yml").read_text()
        media = Path(".github/workflows/media-mcp.yml").read_text()
        for text in (desktop, media):
            self.assertNotIn("\n  push:", text)
            self.assertIn("\n  workflow_dispatch:", text)
            self.assertIn("\n  pull_request:", text)
            self.assertIn("github.event_name == 'pull_request' && startsWith(github.workflow_ref", text)
            self.assertIn('echo "mode=full" >> "$GITHUB_OUTPUT"', text)
            self.assertIn("steps.select.outputs.mode != 'governance'", text)
        self.assertNotIn("paths:", desktop.split("permissions:", 1)[0])
        self.assertIn("\n  workflow_call:", desktop)
        self.assertIn("docs|governance)", desktop)
        for platform in ("macos-arm64", "macos-intel", "windows-x64"):
            self.assertIn("- platform: " + platform, desktop)
        for step in desktop.split("      - uses: pnpm/action-setup@", 1)[1].split("\n      - "):
            self.assertIn("needs.scope.outputs.mode == 'full'", step)


if __name__ == "__main__":
    unittest.main()
