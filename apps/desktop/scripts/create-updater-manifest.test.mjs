import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, writeFileSync, rmSync, unlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createManifest } from "./create-updater-manifest.mjs";

const names = [
  "Oceanway-Config-Windows-x64-setup.exe",
  "Oceanway-Config-macos-arm64.app.tar.gz",
  "Oceanway-Config-macos-intel.app.tar.gz",
];
function fixture(t) {
  const path = mkdtempSync(join(tmpdir(), "oceanway-updater-test-"));
  t.after(() => rmSync(path, { recursive: true, force: true }));
  for (const name of names) {
    writeFileSync(join(path, name), "fixture installer");
    writeFileSync(
      join(path, `${name}.sig`),
      Buffer.from(
        "untrusted comment: test fixture\nsignature\ntrusted comment: test\nsignature\n",
      ).toString("base64"),
    );
  }
  return path;
}
const date = "2026-12-04T00:00:00.000Z";
test("CFG-A63: complete platform map uses immutable versioned release URLs", (t) => {
  const manifest = createManifest(fixture(t), "0.1.4", "release notes", date);
  assert.equal(manifest.version, "0.1.4");
  assert.equal(manifest.notes, "release notes");
  assert.deepEqual(Object.keys(manifest.platforms), [
    "windows-x86_64",
    "darwin-aarch64",
    "darwin-x86_64",
  ]);
  for (const entry of Object.values(manifest.platforms)) {
    assert.match(
      entry.url,
      /^https:\/\/github.com\/Oceanway-AI\/codex-config\/releases\/download\/v0.1.4\//,
    );
    assert.ok(entry.signature);
  }
});
test("CFG-A63: refuses missing platforms or unsigned artifacts", (t) => {
  const path = fixture(t);
  unlinkSync(join(path, `${names[1]}.sig`));
  assert.throws(() => createManifest(path, "0.1.4", "", date), /ENOENT/);
});
test("CFG-A63: rejects empty packages, malformed signatures and prereleases", (t) => {
  const path = fixture(t);
  assert.throws(() => createManifest(path, "0.1.4-beta.1", "", date), /stable/);
  writeFileSync(join(path, `${names[0]}.sig`), "bad signature");
  assert.throws(() => createManifest(path, "0.1.4", "", date), /signature/);
  writeFileSync(join(path, names[0]), "");
  assert.throws(() => createManifest(path, "0.1.4", "", date), /Empty/);
});
