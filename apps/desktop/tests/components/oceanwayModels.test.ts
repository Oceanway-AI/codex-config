import { describe, expect, it } from "vitest";
import consoleCatalog from "../fixtures/oceanway-catalog-20261214.json";
import {
  conversationModels,
  compatibleConversationModels,
  familyModels,
  imageModels,
  recommendedModel,
} from "@/components/oceanway/models";

describe("Oceanway model modalities", () => {
  it("offers every compatible text model from the complete live Console summary", () => {
    const text = conversationModels(consoleCatalog.models);
    expect(text).toHaveLength(59);
    expect(imageModels(consoleCatalog.models)).toHaveLength(10);
    for (const app of ["codex", "claude", "hermes", "kimi", "dsh"]) {
      expect(compatibleConversationModels(app, consoleCatalog.models)).toEqual(text);
    }
    expect(text).toEqual(expect.arrayContaining(["gpt-6.3-astra", "minimax-m4", "glm-5.4"]));
    expect(recommendedModel("codex", text)).toBe("gpt-6.3-astra");
    expect(compatibleConversationModels("claude-desktop", consoleCatalog.models)).toEqual(
      text.filter((id) => id.startsWith("claude-")),
    );
  });
  it("only offers models supported by the agent connection, including compatible other families", () => {
    const catalog = [
      { id: "gpt-6.1-sol", supportedProtocols: ["openai-responses"] },
      { id: "gpt-6-sol", supportedProtocols: ["openai-responses"] },
      { id: "claude-sonnet-5-5", supportedProtocols: ["anthropic-messages"] },
      {
        id: "deepseek-v4.1-flash",
        supportedProtocols: ["openai-chat", "openai-responses"],
      },
      {
        id: "kimi-k3-1",
        supportedProtocols: ["openai-chat", "openai-responses"],
      },
      { id: "unpublished", supportedProtocols: [] },
    ].map((model) => ({ ...model, modelType: "text" }));
    expect(compatibleConversationModels("codex", catalog)).toEqual(
      expect.arrayContaining([
        "gpt-6.1-sol",
        "gpt-6-sol",
        "deepseek-v4.1-flash",
        "kimi-k3-1",
      ]),
    );
    expect(compatibleConversationModels("codex", catalog)).not.toContain(
      "claude-sonnet-5-5",
    );
    expect(compatibleConversationModels("claude", catalog)).toEqual([
      "claude-sonnet-5-5",
    ]);
    expect(compatibleConversationModels("kimi", catalog)).toHaveLength(2);
    expect(compatibleConversationModels("dsh", catalog)).not.toContain(
      "gpt-6.1-sol",
    );
    expect(
      compatibleConversationModels("hermes", catalog, "gpt-6.1-sol"),
    ).not.toContain("claude-sonnet-5-5");
    expect(
      compatibleConversationModels("hermes", catalog, "claude-sonnet-5-5"),
    ).toEqual(["claude-sonnet-5-5"]);
    expect(compatibleConversationModels("hermes", catalog)).not.toContain(
      "unpublished",
    );
  });
  it("keeps the media models returned by Oceanway out of conversation choices", () => {
    const pictures = [
      "gpt-image-2",
      "gpt-image-2.5-sunburst",
      "gpt-image-2.5-flare",
      "gemini-3-pro-image-preview",
      "gemini-3.1-flash-image",
      "gemini-3.1-flash-image-preview",
      "gemini-nano-banana-2.1",
      "grok-imagine-image",
      "grok-imagine-image-2.0",
    ];
    const models = [
      ...["gpt-6.1-sol", "claude-opus-5-5", "deepseek-v4-pro"].map(id => ({ id, modelType: "text" })),
      ...pictures.map(id => ({ id, modelType: "image" })),
      ...["seedance-2.0", "seedance-2.0-fast", "seedance-2.0-mini", "seedance-2.5"].map(id => ({ id, modelType: "video" })),
    ];
    expect(imageModels(models)).toHaveLength(9);
    expect(imageModels(models)).not.toContain("seedance-2.0");
    expect(conversationModels(models)).toHaveLength(3);
    expect(familyModels("codex", conversationModels(models))).toEqual([
      "gpt-6.1-sol",
    ]);
    expect(familyModels("claude", conversationModels(models))).toEqual([
      "claude-opus-5-5",
    ]);
  });
  it("never offers a media or unclassified entry as a conversation choice or default", () => {
    const media = [
      { id: "wan-3.0-ch03", modelType: "video", supportedProtocols: ["openai-chat"] },
      { id: "gpt-alias", modelType: "image", supportedProtocols: ["openai-responses"] },
      { id: "unknown-alias" },
    ];
    const catalog = [...media, { id: "qwen3.8-max", modelType: "text" }];
    for (const app of ["hermes", "codex", "claude", "claude-desktop", "kimi", "dsh", "gemini"]) {
      expect(compatibleConversationModels(app, catalog, "wan-3.0-ch03")).toEqual(
        app === "claude-desktop" ? [] : ["qwen3.8-max"],
      );
      expect(recommendedModel(app, compatibleConversationModels(app, media))).toBe("");
    }
    expect(recommendedModel("hermes", compatibleConversationModels("hermes", catalog))).toBe("qwen3.8-max");
    expect(imageModels(catalog)).toEqual(["gpt-alias"]);
  });
  it("defaults DeepSeek and Kimi to their own families", () => {
    const models = [
      "gpt-6.1-sol",
      "deepseek-v4-pro",
      "kimi-k2.5",
      "claude-opus-5-5",
    ];
    expect(recommendedModel("dsh", models)).toBe("deepseek-v4-pro");
    expect(recommendedModel("kimi", models)).toBe("kimi-k2.5");
    expect(familyModels("dsh", models)).toEqual(["deepseek-v4-pro"]);
    expect(familyModels("kimi", models)).toEqual(["kimi-k2.5"]);
    expect(recommendedModel("dsh", ["gpt-6.1-sol"])).toBe("");
  });
});
