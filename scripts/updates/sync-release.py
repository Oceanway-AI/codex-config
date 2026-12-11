#!/usr/bin/env python3
"""Mirror the latest official release, verify it, then publish the update pointer."""
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
from urllib.request import Request, urlopen

REPOSITORY = "Oceanway-AI/codex-config"
PUBLIC_BASE = "https://console.oceanway.tech/docs/get-started/downloads/updates"
PLATFORMS = {
    "windows-x86_64": "Oceanway-Config-Windows-x64-setup.exe",
    "darwin-aarch64": "Oceanway-Config-macos-arm64.app.tar.gz",
    "darwin-x86_64": "Oceanway-Config-macos-intel.app.tar.gz",
}
INSTALLERS = ["Oceanway-Config-macos-arm64.zip", "Oceanway-Config-macos-intel.zip"]
FILES = [*PLATFORMS.values(), *INSTALLERS]


def version_tuple(version):
    if not isinstance(version, str) or not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError("Expected a stable version x.y.z")
    return tuple(map(int, version.split(".")))


def digest(path):
    result = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            result.update(chunk)
    return result.hexdigest()


def fetch(url, target):
    request = Request(url, headers={"User-Agent": "Oceanway-Config-Updater"})
    with urlopen(request, timeout=90) as response, target.open("wb") as stream:
        shutil.copyfileobj(response, stream)


def verify_signature(package, signature, public_key):
    with tempfile.TemporaryDirectory(prefix="oceanway-signature-") as temp:
        sig = Path(temp) / "package.sig"
        sig.write_bytes(base64.b64decode(signature, validate=True))
        subprocess.run(["minisign", "-Vm", str(package), "-p", str(public_key), "-x", str(sig)],
                       check=True, capture_output=True, timeout=30)


def publish(source, root, public_key, public_base=PUBLIC_BASE, verifier=verify_signature):
    manifest = json.loads((source / "latest.json").read_text())
    version = manifest["version"]
    candidate = version_tuple(version)
    platforms = manifest.get("platforms", {})
    if set(platforms) != set(PLATFORMS):
        raise ValueError("The release must contain all three desktop platforms")
    checksums = {}
    for line in (source / "SHA256SUMS.txt").read_text().splitlines():
        checksum, name = line.split(maxsplit=1)
        checksums[name.strip()] = checksum
    for name in ["latest.json", *FILES]:
        path = source / name
        if not path.is_file() or path.stat().st_size == 0 or digest(path) != checksums.get(name):
            raise ValueError(f"Checksum mismatch or missing artifact: {name}")
    for platform, name in PLATFORMS.items():
        verifier(source / name, platforms[platform]["signature"], public_key)
        platforms[platform]["url"] = f"{public_base.rstrip('/')}/v{version}/{name}"

    root.mkdir(parents=True, exist_ok=True)
    current_manifest = root / "latest.json"
    if current_manifest.exists():
        current = json.loads(current_manifest.read_text())
        if version_tuple(current["version"]) > candidate:
            raise ValueError("Refusing to replace a newer release")

    destination = root / f"v{version}"
    if destination.exists():
        if json.loads((destination / "latest.json").read_text()) != manifest:
            raise ValueError("Published version metadata is immutable")
        for name in FILES:
            if not (destination / name).is_file() or digest(destination / name) != checksums[name]:
                raise ValueError(f"Published version is immutable: {name}")
    else:
        with tempfile.TemporaryDirectory(prefix=".staging-", dir=root) as temp:
            staged = Path(temp) / "release"
            staged.mkdir()
            for name in FILES:
                shutil.copyfile(source / name, staged / name)
            for platform, name in PLATFORMS.items():
                (staged / f"{name}.sig").write_text(platforms[platform]["signature"] + "\n")
            (staged / "latest.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n")
            sums = "".join(f"{digest(path)}  {path.name}\n" for path in sorted(staged.iterdir()))
            (staged / "SHA256SUMS.txt").write_text(sums)
            os.replace(staged, destination)

    # All versioned URLs exist before either public pointer can change.
    link = root / ".current-next"
    link.unlink(missing_ok=True)
    link.symlink_to(destination.name, target_is_directory=True)
    os.replace(link, root / "current")
    with tempfile.NamedTemporaryFile(mode="w", dir=root, prefix=".latest-", delete=False) as stream:
        json.dump(manifest, stream, ensure_ascii=False, indent=2)
        stream.write("\n")
        stream.flush()
        os.fsync(stream.fileno())
        temporary = Path(stream.name)
    temporary.chmod(0o644)
    os.replace(temporary, current_manifest)
    return version


def sync_latest(root, public_key, public_base=PUBLIC_BASE):
    with tempfile.TemporaryDirectory(prefix="oceanway-release-") as temp:
        source = Path(temp)
        fetch(f"https://api.github.com/repos/{REPOSITORY}/releases/latest", source / "release.json")
        release = json.loads((source / "release.json").read_text())
        tag = release["tag_name"]
        version = tag[1:] if tag.startswith("v") else tag
        version_tuple(version)
        if release["draft"] or release["prerelease"] or tag != f"v{version}":
            raise ValueError("Only published stable releases can be mirrored")
        current_manifest = root / "latest.json"
        if current_manifest.exists() and version_tuple(json.loads(current_manifest.read_text())["version"]) >= version_tuple(version):
            print(f"Already serving {json.loads(current_manifest.read_text())['version']}", flush=True)
            return
        assets = {asset["name"]: asset["browser_download_url"] for asset in release["assets"]}
        for name in ["latest.json", "SHA256SUMS.txt", *FILES]:
            expected = f"https://github.com/{REPOSITORY}/releases/download/{tag}/{name}"
            if assets.get(name) != expected:
                raise ValueError(f"Missing or unexpected release asset: {name}")
            fetch(expected, source / name)
        if json.loads((source / "latest.json").read_text())["version"] != version:
            raise ValueError("Release tag and manifest version differ")
        print(f"Published {publish(source, root, public_key, public_base)}", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--public-key", type=Path, required=True)
    parser.add_argument("--public-base", default=PUBLIC_BASE)
    parser.add_argument("--source", type=Path, help="Use already downloaded release assets")
    args = parser.parse_args()
    # A timer and a manual sync share the same lock.
    import fcntl
    args.root.mkdir(parents=True, exist_ok=True)
    with (args.root / ".sync.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        if args.source:
            print(f"Published {publish(args.source, args.root, args.public_key, args.public_base)}", flush=True)
        else:
            sync_latest(args.root, args.public_key, args.public_base)
