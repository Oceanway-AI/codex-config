"""Build the private download bucket layout from a verified Config release.

No credentials for storage are needed. This command never publishes an object.
"""
import argparse
import base64
import hashlib
import json
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

REPO = "Oceanway-AI/codex-config"
DOWNLOADS = Path("docs/get-started/downloads")
PLATFORMS = {
    "windows-x86_64": "Oceanway-Config-Windows-x64-setup.exe",
    "darwin-aarch64": "Oceanway-Config-macos-arm64.app.tar.gz",
    "darwin-x86_64": "Oceanway-Config-macos-intel.app.tar.gz",
}
INSTALLERS = (
    PLATFORMS["windows-x86_64"],
    "Oceanway-Config-macos-arm64.zip",
    "Oceanway-Config-macos-intel.zip",
)
CHECKSUMS = "SHA256SUMS.txt"
FILES = {*INSTALLERS, *PLATFORMS.values(), "latest.json", CHECKSUMS}
FILES.update(name + ".sig" for name in PLATFORMS.values())


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def stage(tag, source, output):
    if not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag) or output.exists():
        raise ValueError("Expected vX.Y.Z and a new output directory")
    info = json.loads(subprocess.check_output([
        "gh", "release", "view", tag, "--repo", REPO,
        "--json", "tagName,isDraft,isPrerelease,assets",
    ]))
    if info["tagName"] != tag or info["isDraft"] or info["isPrerelease"]:
        raise ValueError("Expected a published stable release with the requested tag")
    expected = {asset["name"]: asset["digest"] for asset in info["assets"]}
    if set(expected) != FILES:
        raise ValueError("Unexpected release contents. Review the release layout first.")
    config = Path(__file__).resolve().parents[2] / "apps/desktop/src-tauri/tauri.conf.json"
    updater = json.loads(config.read_text(encoding="utf-8"))["plugins"]["updater"]
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as work:
        keys = Path(work)
        public_key = keys / "update.pub"
        public_key.write_bytes(base64.b64decode(updater["pubkey"], validate=True))
        root = keys / "staged" / DOWNLOADS
        version = root / "updates" / tag
        version.mkdir(parents=True)
        for name in sorted(FILES):
            shutil.copyfile(source / name, version / name)
            if expected[name] != "sha256:" + digest(version / name):
                raise ValueError(f"Release digest mismatch for {name}")
        latest = version / "latest.json"
        manifest = json.loads(latest.read_bytes())
        if manifest["version"] != tag[1:] or set(manifest["platforms"]) != set(PLATFORMS):
            raise ValueError("Unexpected version or platform set")
        for platform, name in PLATFORMS.items():
            entry = manifest["platforms"][platform]
            if entry["url"] != f"https://github.com/{REPO}/releases/download/{tag}/{name}":
                raise ValueError(f"Unexpected URL for {platform}")
            signature = (version / (name + ".sig")).read_text(encoding="ascii").strip()
            if signature != entry["signature"]:
                raise ValueError(f"Signature mismatch for {name}")
            sigfile = keys / "signature"
            sigfile.write_bytes(base64.b64decode(signature, validate=True))
            subprocess.run([
                "minisign", "-V", "-q", "-p", public_key, "-m", version / name,
                "-x", sigfile,
            ], check=True)
            entry["url"] = f"https://download.oceanway.tech/{DOWNLOADS.as_posix()}/updates/{tag}/{name}"
        latest.write_bytes((json.dumps(manifest, ensure_ascii=False, indent=2) + "\n").encode())
        sums = "".join(f"{digest(version / n)}  {n}\n" for n in sorted(FILES - {CHECKSUMS}))
        (version / CHECKSUMS).write_bytes(sums.encode())
        for name in (*INSTALLERS, CHECKSUMS):
            shutil.copyfile(version / name, root / name)
        shutil.copyfile(latest, root / "updates/latest.json")
        (keys / "staged").rename(output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tag")
    parser.add_argument("source", type=Path, help="downloaded GitHub release files")
    parser.add_argument("output", type=Path, help="new local staging directory")
    args = parser.parse_args()
    stage(args.tag, args.source, args.output)
