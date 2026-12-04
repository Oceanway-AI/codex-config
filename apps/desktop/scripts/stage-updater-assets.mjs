import { copyFileSync, mkdirSync, readdirSync } from "node:fs";
import { join } from "node:path";

const [platform] = process.argv.slice(2);
const bundles = {
  "windows-x64": ["src-tauri/target/release/bundle/nsis", ".exe"],
  "macos-arm64": [
    "src-tauri/target/aarch64-apple-darwin/release/bundle/macos",
    ".app.tar.gz",
  ],
  "macos-intel": [
    "src-tauri/target/x86_64-apple-darwin/release/bundle/macos",
    ".app.tar.gz",
  ],
};
const bundle = bundles[platform];
if (!bundle) throw new Error(`Unsupported platform: ${platform}`);
const [directory, extension] = bundle;
const candidates = readdirSync(directory).filter((name) =>
  name.endsWith(extension),
);
if (candidates.length !== 1)
  throw new Error(`Expected one ${extension} in ${directory}`);
const source = join(directory, candidates[0]);
const filename =
  platform === "windows-x64"
    ? "Oceanway-Config-Windows-x64-setup.exe"
    : `Oceanway-Config-${platform}${extension}`;
const output = `dist/updater/${filename}`;
mkdirSync("dist/updater", { recursive: true });
copyFileSync(source, output);
copyFileSync(`${source}.sig`, `${output}.sig`);
