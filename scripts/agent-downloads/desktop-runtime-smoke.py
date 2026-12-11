"""Download and launch the real Desktop component in a disposable profile.

Uses the production Rust core. This checks the executable and cache, not the
Desktop GUI. No API key is needed and no customer profile is read or modified.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile


def run(pin_path, target):
    repo = Path(__file__).resolve().parents[2]
    manifest = repo / 'apps/desktop/src-tauri/src/claude_desktop_runtime/test-harness/Cargo.toml'
    pin = json.loads(pin_path.read_text(encoding='utf-8'))
    with tempfile.TemporaryDirectory(prefix='oceanway-runtime-smoke-') as folder:
        root = Path(folder).resolve()
        env = {k: v for k, v in os.environ.items()
               if not k.startswith(('ANTHROPIC_', 'CLAUDE_')) and not k.upper().endswith('_PROXY')}
        env.update(CLAUDE_CONFIG_DIR=str(root / 'cli-config'),
                   CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC='1')
        command = ['cargo', 'run', '--locked', '--quiet', '--manifest-path', str(manifest),
                   '--bin', 'prepare-runtime', '--', str(pin_path), target, str(root / 'desktop-data')]
        first = subprocess.run(command, env=env, check=True, encoding='utf-8', capture_output=True, timeout=1800)
        binary = Path(first.stdout.strip().splitlines()[-1])
        if not binary.is_relative_to(root) or not binary.is_file():
            raise AssertionError('Component path is outside the isolated directory')
        version = subprocess.check_output([str(binary), '--version'], env=env, encoding='utf-8', timeout=30).strip()
        if not version.startswith(pin['version'] + ' '):
            raise AssertionError(f'Unexpected version: {version}')
        if target.startswith('darwin-'):
            subprocess.run(['/usr/bin/codesign', '--verify', '--deep', '--strict', str(binary.parents[2])],
                           check=True, capture_output=True, timeout=30)
        before = binary.stat().st_mtime_ns
        second = subprocess.run(command, env=env, check=True, encoding='utf-8', capture_output=True, timeout=180)
        if '"stage":"downloading"' in second.stderr or binary.stat().st_mtime_ns != before:
            raise AssertionError('Complete component was downloaded or rewritten on reuse')
        with binary.open('rb') as source:
            digest = hashlib.file_digest(source, 'sha256').hexdigest()
        print(json.dumps(dict(platform=target, version=version, executable_sha256=digest,
                              reused=True, signature='verified' if target.startswith('darwin-') else 'manifest-sha256'), indent=2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--pin', type=Path, required=True)
    parser.add_argument('--platform', required=True, choices=['win32-x64', 'win32-arm64', 'darwin-x64', 'darwin-arm64'])
    args = parser.parse_args()
    run(args.pin.resolve(), args.platform)
