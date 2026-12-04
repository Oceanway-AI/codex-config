import { createHash } from "node:crypto";
import { readFileSync, writeFileSync, readdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

export function createManifest(directory, version, notes, pubDate) {
  if (!/^\d+\.\d+\.\d+$/.test(version)) {
    throw new Error(
      "The stable update channel requires a release version (x.y.z)",
    );
  }
  if (!Number.isFinite(Date.parse(pubDate)))
    throw new Error("Invalid publication date");
  const artifacts = {
    "windows-x86_64": "Oceanway-Config-Windows-x64-setup.exe",
    "darwin-aarch64": "Oceanway-Config-macos-arm64.app.tar.gz",
    "darwin-x86_64": "Oceanway-Config-macos-intel.app.tar.gz",
  };
  const platforms = {};
  for (const [platform, name] of Object.entries(artifacts)) {
    const bytes = readFileSync(join(directory, name));
    if (!bytes.length) throw new Error(`Empty updater artifact: ${name}`);
    const signature = readFileSync(
      join(directory, `${name}.sig`),
      "utf8",
    ).trim();
    const decoded = Buffer.from(signature, "base64").toString("utf8");
    if (
      !decoded.startsWith("untrusted comment:") ||
      !decoded.includes("trusted comment:")
    ) {
      throw new Error(`Invalid updater signature: ${name}`);
    }
    platforms[platform] = {
      signature,
      url: `https://github.com/Oceanway-AI/codex-config/releases/download/v${version}/${name}`,
    };
  }
  return { version, notes, pub_date: pubDate, platforms };
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(resolve(process.argv[1])).href
) {
  const [directory, version, notesPath] = process.argv.slice(2);
  const notes = readFileSync(notesPath, "utf8");
  const manifest = createManifest(
    directory,
    version,
    notes,
    new Date().toISOString(),
  );
  writeFileSync(
    join(directory, "latest.json"),
    JSON.stringify(manifest, null, 2) + "\n",
  );
  const checksums = readdirSync(directory)
    .sort()
    .filter((name) => name !== "SHA256SUMS.txt")
    .map(
      (name) =>
        `${createHash("sha256")
          .update(readFileSync(join(directory, name)))
          .digest("hex")}  ${name}`,
    );
  writeFileSync(join(directory, "SHA256SUMS.txt"), checksums.join("\n") + "\n");
}
