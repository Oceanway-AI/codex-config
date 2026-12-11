"""Publish a verified CLI staging directory, preserving all other Agent packages."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil


def sha256(path):
    h = hashlib.sha256()
    with path.open('rb') as stream:
        for b in iter(lambda: stream.read(1048576), b''):
            h.update(b)
    return h.hexdigest()


def publish(root, staging, name):
    if not name or any(c not in '0123456789abcdefghijklmnopqrstuvwxyz-' for c in name):
        raise ValueError('Invalid publication name')
    current = (root / 'current').resolve(strict=True)
    published = (root / 'published').resolve(strict=True)
    if current.parent != published:
        raise ValueError('Current publication is outside the expected root')
    rows = json.loads((staging / 'manifest.json').read_text())['packages']
    if len(rows) != 4 or {(r['platform'], r['architecture']) for r in rows} != {('windows','x64'),('windows','arm64'),('macos','x64'),('macos','arm64')}:
        raise ValueError('Missing CLI platform')
    for row in rows:
        if row['app'] != 'claude' or row['install'] != 'native-binary' or Path(row['filename']).name != row['filename'] or any(c in row['filename'] for c in '\\/:'):
            raise ValueError('Invalid staged package')
        f = staging / row['filename']
        if f.stat().st_size != row['size'] or sha256(f) != row['sha256']:
            raise ValueError(f'Checksum mismatch: {f.name}')
    target = published / name
    target.mkdir(exist_ok=False)
    for source in current.iterdir():
        if source.is_file() and source.name not in ('manifest.json','SHA256SUMS.txt'):
            os.link(source, target / source.name)
    for row in rows:
        destination = target / row['filename']
        if destination.exists():
            if destination.stat().st_size != row['size'] or sha256(destination) != row['sha256']:
                raise ValueError(f'Published filename already has different bytes: {destination.name}')
        else:
            os.link(staging / row['filename'], destination)
    old = json.loads((current / 'manifest.json').read_text())
    old['packages'] = [r for r in old['packages'] if r['app'] != 'claude'] + rows
    (target / 'manifest.json').write_text(json.dumps(old,ensure_ascii=False,indent=2),encoding='utf8')
    (target / 'SHA256SUMS.txt').write_text(''.join(f"{r['sha256']}  {r['filename']}\n" for r in old['packages']),encoding='ascii')
    pointer = root / ('.current-' + name)
    pointer.symlink_to(target)
    os.replace(pointer,root / 'current')
    print(json.dumps(dict(previous=str(current),current=str(target),cli_versions=sorted(set(r['version'] for r in rows)))))


if __name__ == '__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--root',type=Path,required=True)
    p.add_argument('--staging',type=Path,required=True)
    p.add_argument('--name',required=True)
    a=p.parse_args();publish(a.root,a.staging,a.name)
