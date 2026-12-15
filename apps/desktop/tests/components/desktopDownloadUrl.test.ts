import { describe, expect, it } from "vitest";
import {
  DESKTOP_DOWNLOAD_BASE,
  desktopDownloadUrl,
} from "@/components/apps/officialInstallLinks";

describe("desktop offline download selection", () => {
  it("uses the public download domain for offline installers", () => {
    expect(DESKTOP_DOWNLOAD_BASE).toBe(
      "https://download.oceanway.tech/downloads/agents/",
    );
  });

  it.each([
    ["hermes", "windows", "x64", "hermes-windows-x64.msix"],
    ["hermes", "macos", "arm64", "hermes-macos-arm64.dmg"],
    ["dsh", "windows", "x64", "dsh-windows-x64.exe"],
    ["dsh", "macos", "x64", "dsh-macos-x64.dmg"],
    ["kimi", "windows", "x64", "kimi-windows-x64.exe"],
    ["kimi", "macos", "aarch64", "kimi-macos-arm64.dmg"],
    ["codex", "windows", "x86_64", "codex-windows-x64-offline.exe"],
    [
      "claude-desktop",
      "windows",
      "x86_64",
      "claude-desktop-windows-x64-offline.exe",
    ],
    ["codex", "darwin", "aarch64", "codex-macos-arm64.dmg"],
    ["codex", "darwin", "x86_64", "codex-macos-x64.dmg"],
    [
      "claude-desktop",
      "darwin",
      "aarch64",
      "claude-desktop-macos-universal.pkg",
    ],
    [
      "claude-desktop",
      "darwin",
      "x86_64",
      "claude-desktop-macos-universal.pkg",
    ],
  ] as const)("selects %s for %s %s", (app, platform, arch, filename) => {
    expect(desktopDownloadUrl(app, platform, arch)).toBe(
      `${DESKTOP_DOWNLOAD_BASE}${filename}`,
    );
  });

  it.each([
    ["claude", "windows", "x64"],
    ["claude", "darwin", "aarch64"],
    ["hermes", "darwin", "x86_64"],
  ] as const)("links to a real page for %s on %s %s", (app, platform, arch) => {
    expect(desktopDownloadUrl(app, platform, arch)).toBe(
      `${DESKTOP_DOWNLOAD_BASE}index.html?app=${app}`,
    );
  });

  it.each([
    ["windows", "aarch64"],
    ["darwin", ""],
    ["linux", "x86_64"],
    ["", ""],
  ])("opens the package chooser for %s %s", (platform, arch) => {
    expect(desktopDownloadUrl("codex", platform, arch)).toBe(
      `${DESKTOP_DOWNLOAD_BASE}index.html?app=codex`,
    );
  });
});
