import type { CodexEffort } from "@/config/codexReasoning";
import { invoke } from "@tauri-apps/api/core";

export interface WebsiteConnection {
  endpoint: string;
  apiKey: string;
}
export type CodexProtocol = "openai-responses" | "openai-chat";

export interface CodexPreferences {
  reasoningEffort: CodexEffort | null;
  contextWindow: number | null;
}

export interface ConnectionSummary {
  codexPreferences?: CodexPreferences | null;
  videoEnabled?: boolean;
  configured: boolean;
  keyPreview: string | null;
  baseUrl: string;
  configuredApps: string[];
  defaultImageModel: string | null;
  allowedImageModels?: string[];
  appModels?: Record<string, {
    model: string;
    models: string[];
    codexProtocol?: CodexProtocol;
    confirmedTextModels?: string[];
  }>;
}
export interface OceanwayModel {
  id: string;
  supportedProtocols?: string[];
  modelType?: string;
}
export interface ModelCatalog {
  compatibilityWarning?: string;
  videoAvailable?: boolean;
  baseUrl: string;
  models: OceanwayModel[];
  checkedAt: string;
}
export interface DetectedApp {
  appId: string;
  name: string;
  installed: boolean;
  desktopInstalled?: boolean;
  codexLanguageManaged?: boolean;
  configExists: boolean;
  configurable: boolean;
  installAvailable?: boolean;
  reason?: string;
}
export interface ApplyRequest {
  // Omit unchanged fields. Explicit null restores the model default.
  codexPreferences?: Partial<CodexPreferences>;
  codexProtocol?: CodexProtocol;
  codexChatBridge?: boolean;
  confirmedTextModels?: string[];
  codexChinese?: boolean;
  enableVideo?: boolean;
  apiKey: string;
  closeCodexConfirmed?: boolean;
  baseUrl: string;
  apps: { appId: string; model: string; models?: string[] }[];
  imageModel?: string;
  allowedImageModels?: string[];
}
export interface LanguageResult {
  ok: boolean;
  managed: boolean;
  message: string;
}
export interface ApplyResult {
  codexLanguage?: LanguageResult;
  results: {
    appId: string;
    ok: boolean;
    message: string;
    imageConfigured?: boolean;
    videoConfigured?: boolean;
    imageMessage?: string | null;
  }[];
  restartRequired: boolean;
  backupPath: string;
  imagesConfigured: boolean;
}
export interface LaunchResult {
  launched: boolean;
  restartRequired: boolean;
  message: string;
}

export const oceanwayApi = {
  mcpDetails: () => invoke<{ endpoint: string | null; tools: string[] }>("oceanway_mcp_details"),
  connection: () => invoke<ConnectionSummary>("oceanway_get_connection"),
  checkKey: (apiKey: string, baseUrl: string) =>
    invoke<ModelCatalog>("oceanway_check_key", { apiKey, baseUrl }),
  detectApps: () => invoke<DetectedApp[]>("oceanway_detect_apps"),
  apply: (request: ApplyRequest) =>
    invoke<ApplyResult>("oceanway_apply_config", { request }),
  codexLanguage: (restore: boolean, closeCodexConfirmed = false) =>
    invoke<LanguageResult>("oceanway_codex_language", { restore, closeCodexConfirmed }),
  launch: (appId: string, restart: boolean) =>
    invoke<LaunchResult>("oceanway_launch_app", { appId, restart }),
};
