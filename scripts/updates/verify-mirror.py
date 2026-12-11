#!/usr/bin/env python3
"""Download the public mirror and verify the bytes and updater signatures."""
import argparse
import importlib.util
import json
from pathlib import Path
import shutil
import tempfile
from urllib.request import Request, urlopen

spec = importlib.util.spec_from_file_location("sync_release", Path(__file__).with_name("sync-release.py"))
sync = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sync)


def get(url, path, headers=None):
    request = Request(url, headers={"User-Agent": "Oceanway-Config-Verification", **(headers or {})})
    with urlopen(request, timeout=90) as response, path.open("wb") as stream:
        if response.url != url:
            raise ValueError(f"Unexpected redirect: {url} -> {response.url}")
        shutil.copyfileobj(response, stream)
        return {"status": response.status, "cache_control": response.headers.get("Cache-Control")}


def verify(public_base, public_key):
    with tempfile.TemporaryDirectory(prefix="oceanway-mirror-check-") as temp:
        source = Path(temp)
        info = get(f"{public_base}/latest.json", source / "latest.json")
        manifest = json.loads((source / "latest.json").read_text())
        version = manifest["version"]
        sync.version_tuple(version)
        if set(manifest["platforms"]) != set(sync.PLATFORMS):
            raise ValueError("Expected all three desktop platforms")
        if "no-cache" not in (info["cache_control"] or ""):
            raise ValueError("Mutable update manifest must be revalidated")
        release_base = f"{public_base}/v{version}"
        get(f"{release_base}/SHA256SUMS.txt", source / "SHA256SUMS.txt")
        checksums = {name.strip(): digest for digest, name in
                     (line.split(maxsplit=1) for line in (source / "SHA256SUMS.txt").read_text().splitlines())}
        if sync.digest(source / "latest.json") != checksums["latest.json"]:
            raise ValueError("Latest pointer and versioned manifest differ")
        result = {"version": version, "manifest": info, "files": []}
        for name in sync.FILES:
            path = source / name
            response = get(f"{release_base}/{name}", path)
            digest = sync.digest(path)
            if digest != checksums[name]:
                raise ValueError(f"Downloaded checksum differs: {name}")
            entry = {"name": name, "bytes": path.stat().st_size, "sha256": digest, **response}
            for platform, updater_name in sync.PLATFORMS.items():
                if updater_name == name:
                    metadata = manifest["platforms"][platform]
                    if metadata["url"] != f"{release_base}/{name}":
                        raise ValueError(f"Updater is not using the mirror: {platform}")
                    sync.verify_signature(path, metadata["signature"], public_key)
                    entry["signature"] = "verified"
            if name in [sync.PLATFORMS["windows-x86_64"], *sync.INSTALLERS]:
                stable_base = public_base.rsplit("/updates", 1)[0]
                partial = source / "range.bin"
                stable = get(f"{stable_base}/{name}", partial, {"Range": "bytes=0-1023"})
                with path.open("rb") as stream:
                    if stable["status"] != 206 or partial.read_bytes() != stream.read(1024):
                        raise ValueError(f"Website download differs: {name}")
                entry["website_download"] = stable
            result["files"].append(entry)
        return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--public-base", default=sync.PUBLIC_BASE)
    parser.add_argument("--public-key", type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(verify(args.public_base.rstrip("/"), args.public_key), ensure_ascii=False, indent=2))
