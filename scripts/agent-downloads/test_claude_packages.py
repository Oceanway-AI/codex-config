import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest


def load(name):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(name + '.py'))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


sync = load('sync-claude')
publish = load('publish-claude').publish


class ClaudePackages(unittest.TestCase):
    def test_desktop_pin_selects_signed_mac_bundle_and_cli_is_separate(self):
        fixtures = Path(__file__).resolve().parents[2] / 'apps/desktop/src-tauri/src/claude_desktop_runtime/test-harness/fixtures'
        for source in fixtures.glob('*.json'):
            pin = json.loads(source.read_text())
            assets = list(sync.assets(pin, True))
            self.assertEqual(len(assets), 4)
            self.assertTrue(all(a['name'] == 'claude.app.tar.zst' for a in assets if a['target'].startswith('darwin-')))
            self.assertTrue(all(a['name'] == 'claude.exe.zst' for a in assets if a['target'].startswith('win32-')))

    def test_rejects_bad_version_and_checksums(self):
        with self.assertRaises(ValueError):
            sync.version('../../other')
        pin = {'version':'2.1.1', 'platforms':{t:{'checksum':'bad','size':2} for t in sync.TARGETS}}
        with self.assertRaises(ValueError):
            list(sync.assets(pin, False))

    def test_atomic_publish_keeps_other_packages_and_validates_before_switch(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder); published = root/'published'; published.mkdir()
            previous = published/'before'; previous.mkdir()
            keep = dict(app='codex', filename='codex.exe', sha256=hashlib.sha256(b'keep').hexdigest(), size=4)
            (previous/'codex.exe').write_bytes(b'keep')
            (previous/'manifest.json').write_text(json.dumps({'packages':[keep]}))
            (root/'current').symlink_to(previous, target_is_directory=True)
            staging = root/'staging'; staging.mkdir(); rows=[]
            for target in sync.TARGETS:
                platform, arch = target.split('-'); name = f'claude-2.1.1-{target}.exe'
                content = target.encode(); (staging/name).write_bytes(content)
                rows.append(dict(app='claude', platform='windows' if platform=='win32' else 'macos',
                                 architecture=arch, filename=name, install='native-binary', version='2.1.1',
                                 size=len(content), sha256=hashlib.sha256(content).hexdigest()))
            (staging/'manifest.json').write_text(json.dumps({'packages':rows}))
            publish(root,staging,'one')
            self.assertEqual((root/'current/codex.exe').read_bytes(),b'keep')
            self.assertEqual(len(json.loads((root/'current/manifest.json').read_text())['packages']),5)
            publish(root,staging,'two')
            self.assertEqual((root/'current').resolve(),published/'two')
            # Published files are hardlinked; corrupt a new staging inode.
            (staging/rows[0]['filename']).unlink()
            (staging/rows[0]['filename']).write_bytes(b'corrupt')
            with self.assertRaises(ValueError):
                publish(root,staging,'bad')
            self.assertEqual((root/'current').resolve(),published/'two')
            self.assertEqual((root/'current'/rows[0]['filename']).read_bytes(),sync.TARGETS[0].encode())


if __name__ == '__main__':
    unittest.main()
