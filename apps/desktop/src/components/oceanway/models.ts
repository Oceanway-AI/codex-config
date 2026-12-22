import type { CodexProtocol, OceanwayModel } from "@/lib/api/oceanway";

const GPT_FAMILY = /(?:^|\/)gpt(?:-|$)/i;

export function conversationProtocol(appId: string, defaultModel = ""): string {
  if (appId === "codex") return "openai-responses";
  if (appId === "gemini") return "gemini";
  if (appId.startsWith("claude")) return "anthropic-messages";
  if (appId === "hermes") {
    const family = defaultModel.split("/").pop() ?? defaultModel;
    if (/^(gpt-|o1|o3|o4)/i.test(family)) return "openai-responses";
    if (/^claude-/i.test(family)) return "anthropic-messages";
  }
  return "openai-chat";
}

function compatibleRows(
  appId: string,
  models: OceanwayModel[],
  defaultModel = "",
  manualProtocol?: CodexProtocol,
): OceanwayModel[] {
  if (appId === "codex") {
    if (manualProtocol) return models;
    return models.filter(({ supportedProtocols }) =>
      supportedProtocols === undefined ||
      supportedProtocols.some((p) => p === "openai-chat" || p === "openai-responses"),
    );
  }
  if (appId === "claude-desktop") {
    // The desktop host rejects the entire direct profile if one route ID is invalid.
    models = models.filter(({ id }) =>
      /^(?:anthropic\/)?claude-(?:sonnet|opus|haiku|fable)-.+$/i.test(id.trim()) &&
      !id.toLowerCase().includes("[1m]"),
    );
  }
  if (!defaultModel) {
    defaultModel = recommendedModel(
      appId,
      conversationModels(
        models.filter(
          (model) =>
            model.supportedProtocols === undefined ||
            model.supportedProtocols.includes(
              conversationProtocol(appId, model.id),
            ),
        ),
      ),
    );
  }
  const protocol = conversationProtocol(appId, defaultModel);
  return models.filter(
    (model) =>
      model.supportedProtocols === undefined ||
      model.supportedProtocols.includes(protocol),
  );
}

export function compatibleConversationModels(
  appId: string,
  models: OceanwayModel[],
  defaultModel = "",
  manualProtocol?: CodexProtocol,
): string[] {
  return conversationModels(compatibleRows(appId, models, defaultModel, manualProtocol));
}

export function conversationChoices(
  appId: string,
  models: OceanwayModel[],
  defaultModel = "",
  manualProtocol?: CodexProtocol,
) {
  const rows = compatibleRows(appId, models, defaultModel, manualProtocol);
  const text = conversationModels(rows);
  const manual = sortedIds(rows.filter((m) => m.modelType === undefined && !isImageModel(m.id)));
  return { text, manual, all: [...text, ...manual] };
}

export function needsCodexBridge(models: OceanwayModel[], selected: string[]): boolean {
  return models.some(({ id, supportedProtocols }) =>
    selected.includes(id) && !!supportedProtocols?.includes("openai-chat") &&
    !supportedProtocols.includes("openai-responses"),
  );
}

export function isImageModel(id: string): boolean {
  return /(?:gpt-image|dall-e|imagen|flux|stable-diffusion|nano-banana|(?:^|[-_/])image(?:[-_/]|$))|gemini.*image/i.test(
    id,
  );
}
function sortedIds(models: OceanwayModel[]): string[] {
  return [...new Set(models.map((m) => m.id))]
    .sort((a, b) => b.localeCompare(a, "en", { numeric: true }));
}
export function conversationModels(models: OceanwayModel[]): string[] {
  return sortedIds(models.filter((m) => m.modelType === "text"));
}
export function imageModels(models: OceanwayModel[]): string[] {
  return sortedIds(models.filter((m) =>
    m.modelType ? m.modelType === "image" : isImageModel(m.id),
  ));
}

export function recommendedImageModel(models: string[]): string {
  // The catalog is sorted newest first. Prefer versioned stable releases.
  return (
    models.find((id) => /^gpt-image-\d+(?:\.\d+)*$/i.test(id)) ??
    models.find((id) => !/preview|experimental/i.test(id)) ??
    models[0] ??
    ""
  );
}
export function recommendedModel(appId: string, models: string[]): string {
  const family =
    appId === "codex"
      ? GPT_FAMILY
      : appId.startsWith("claude")
        ? /claude/i
        : appId === "gemini"
          ? /gemini/i
          : appId === "dsh"
            ? /deepseek/i
            : appId === "kimi"
              ? /kimi/i
              : null;
  const preferred = models.filter(
    (id) => !/preview|experimental|latest|mini|nano|haiku/i.test(id),
  );
  // Do not silently select a different family when the expected one is absent.
  return (
    (family
      ? (preferred.find((id) => family.test(id)) ??
        models.find((id) => family.test(id)))
      : (preferred[0] ?? models[0])) ?? ""
  );
}

export function familyModels(appId: string, models: string[]): string[] {
  const family =
    appId === "codex"
      ? GPT_FAMILY
      : appId.startsWith("claude")
        ? /claude/i
        : appId === "gemini"
          ? /gemini/i
          : appId === "dsh"
            ? /deepseek/i
            : appId === "kimi"
              ? /kimi/i
              : null;
  return family ? models.filter((id) => family.test(id)) : models;
}
