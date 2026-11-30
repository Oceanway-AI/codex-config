import { describe, it, expect } from "vitest";
import { createPreviewPairing } from "@/test-fixtures/media-pairing";

describe("development media preview", () => {
  it("does not install on open, host selection, polling or cancellation", () => {
    const media = createPreviewPairing();
    media.open();
    const id = media.pending()!.id;
    const attempt = media.begin(id, "codex");
    expect(attempt.code).toMatch(/^[A-Z0-9]{8}$/);
    expect(media.begin(id, "codex")).toEqual(attempt);
    expect(() => media.confirm(id, "WRONG", true)).toThrow();
    expect(media.poll(id)).toBe(false);
    media.cancel(id);
    expect(media.pending()).toBeNull();
    expect(() => media.confirm(id, attempt.code!, true)).toThrow();
    expect(media.connections().codex).toEqual({
      status: "notConfigured",
      grantStored: false,
    });
  });

  it("records consent only for the selected host, and resets on a fresh preview", () => {
    const media = createPreviewPairing();
    for (const [host, paid] of [
      ["codex", false],
      ["claude-code", true],
    ] as const) {
      media.open();
      const id = media.pending()!.id;
      const attempt = media.begin(id, host);
      expect(media.poll(id)).toBe(false);
      media.confirm(id, attempt.code!, paid);
      expect(media.poll(id)).toBe(true);
      expect(media.pending()).toBeNull();
    }
    expect(media.connections()).toEqual({
      codex: { status: "managedReadOnly", grantStored: true },
      claudeCode: { status: "managedGeneration", grantStored: true },
    });
    expect(createPreviewPairing().connections().claudeCode.status).toBe(
      "notConfigured",
    );
  });
});
