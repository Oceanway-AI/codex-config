"""Stage official Claude CLI packages or Desktop-pinned compressed components.

Downloads are verified before publication. Desktop pins come from its unmodified
app.asar, not the terminal CLI's stable channel. Does not change the current link.
"""
import argparse
import concurrent.futures
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import urllib.request

ORIGIN = 'https://downloads.claude.ai/claude-code-releases'
TARGETS = ('win32-x64', 'win32-arm64', 'darwin-arm64', 'darwin-x64')


def digest(path):
    sha = hashlib.sha256()
    with path.open('rb') as stream:
        for chunk in iter(lambda: stream.read(1048576), b''):
            sha.update(chunk)
    return sha.hexdigest()


def version(value):
    if not isinstance(value, str) or not re.fullmatch(r'\d{1,6}\.\d{1,6}\.\d{1,6}', value):
        raise ValueError('Invalid Claude version')
    return value


def assets(pin, desktop):
    ver = version(pin['version'])
    manifest = pin['manifest'] if desktop else pin
    if manifest['version'] != ver:
        raise ValueError('Manifest version mismatch')
    for target in TARGETS:
        entry = manifest['platforms'][target]
        bundle = desktop and target.startswith('darwin-') and 'bundle' in entry
        asset = entry['bundle'] if bundle else entry
        name = 'claude.app.tar.zst' if bundle else 'claude.exe' if target.startswith('win32-') else 'claude'
        if desktop and not bundle:
            name += '.zst'
        sha, size = asset['checksum'], asset['size']
        if not re.fullmatch('[0-9a-f]{64}', sha) or not isinstance(size, int) or not 0 < size <= 1073741824:
            raise ValueError('Invalid artifact size/checksum')
        yield dict(version=ver, target=target, name=name, sha256=sha, size=size,
                   source=f'{ORIGIN}/{ver}/{target}/{name}')


def fetch(asset, destination):
    destination.parent.mkdir(parents=True, exist_ok=True)
    if destination.exists():
        if destination.stat().st_size == asset['size'] and digest(destination) == asset['sha256']:
            return
        raise ValueError(f'Existing artifact has different bytes: {destination}')
    part = destination.with_name(destination.name + '.part')
    try:
        subprocess.run(['curl', '--fail', '--silent', '--show-error', '--location',
                        '--proto', '=https', '--proto-redir', '=https', '--connect-timeout', '15',
                        '--speed-time', '30', '--speed-limit', '1024', '--max-time', '900',
                        '--retry', '2', asset['source'], '-o', str(part)], check=True)
        if part.stat().st_size != asset['size'] or digest(part) != asset['sha256']:
            raise ValueError(f'Official checksum mismatch: {destination.name}')
        part.replace(destination)
        print(json.dumps(dict(path=str(destination), **asset)), flush=True)
    finally:
        part.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--kind', choices=['desktop', 'cli'], required=True)
    parser.add_argument('--pin', type=Path, help='Extracted Desktop pin JSON (desktop only)')
    parser.add_argument('--version', help='Explicit CLI version; defaults to official stable')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    if args.kind == 'desktop':
        pin = json.loads(args.pin.read_text(encoding='utf-8'))
        if pin['baseUrl'] != ORIGIN:
            raise ValueError('Desktop pin must name the official origin')
    else:
        ver = version(args.version or urllib.request.urlopen(ORIGIN + '/stable', timeout=20).read(128).decode().strip())
        pin = json.load(urllib.request.urlopen(f'{ORIGIN}/{ver}/manifest.json', timeout=20))
        if pin['version'] != ver:
            raise ValueError('CLI manifest version changed')
    items = list(assets(pin, args.kind == 'desktop'))
    def stage(item):
        relative = Path(item['version']) / item['target'] / item['name'] if args.kind == 'desktop' else Path(f"claude-code-{item['version']}-{item['target']}-{item['name']}")
        fetch(item, args.output / relative)
        platform, arch = item['target'].split('-')
        return dict(app='claude', name='Claude Code', platform='windows' if platform == 'win32' else 'macos',
                    architecture=arch, filename=str(relative), install='native-binary',
                    **{k: item[k] for k in ('version', 'source', 'sha256', 'size')})
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
        rows = list(pool.map(stage, items))
    record = args.output / (f"desktop-pin-{pin['version']}.json" if args.kind == 'desktop' else 'manifest.json')
    record.write_text(json.dumps(pin if args.kind == 'desktop' else dict(schemaVersion=1, packages=rows), indent=2), encoding='utf-8')


if __name__ == '__main__':
    main()
