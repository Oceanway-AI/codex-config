"""Run from the repo root with python3 .github/test_ci_scope.py."""
import os
import tempfile
import unittest
from pathlib import Path

from ci_scope import check_document, classify, git, prose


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


if __name__ == "__main__":
    unittest.main()
