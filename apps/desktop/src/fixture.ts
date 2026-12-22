// Explicit local renderer fixture. Not included in the production build inputs.
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import liveModelCatalog from "./test-fixtures/oceanway-model-catalog.json";
import { OCEANWAY_API_BASE } from "./config/oceanway";
import type { CodexPreferences } from "./lib/api/oceanway";
import type { McpServersMap } from "./types";
if (!import.meta.env.DEV) throw new Error("Fixture is for development only");
// Explicit UI samples only; no local application/version detection is performed.
// ?empty=1 previews a new computer; ?desktop=only previews Codex GUI without CLI.
let codexPreferences: CodexPreferences = { reasoningEffort: null, contextWindow: null };
const query = new URLSearchParams(window.location.search);
const empty = query.get("empty") === "1";
const desktopOnly = query.get("desktop") === "only";
const codexDesktopInstalled =
  !empty && ["1", "only"].includes(query.get("desktop") ?? "");
const installedCli = new Set(
  empty
    ? []
    : desktopOnly
      ? ["claude", "gemini"]
      : ["codex", "claude", "gemini"],
);
const fixtureVersion = "0.0.0-fixture";
const apps = [
  ["codex", "Codex"],
  ["claude-desktop", "Claude Desktop"],
  ["claude", "Claude Code"],
  ["dsh", "DeepSeek Harness"],
  ["hermes", "Hermes"],
  ["kimi", "Kimi Code Desktop"],
];
let configured = false;
let languageManaged = false;
function previewLanguage(restore: boolean) {
  languageManaged = !restore;
  return {
    ok: true,
    managed: languageManaged,
    message: restore ? "预览已恢复原语言偏好。" : "中文界面预览，未改动本机 Codex。",
  };
}
let savedBaseUrl = OCEANWAY_API_BASE;
let configuredApps: string[] = [];
let savedImageModel: string | null = null;
let savedVideo = false;
const servers: McpServersMap = {};
let showImport = query.get("import") === "1";
localStorage.setItem("oceanway-last-view", query.get("media") === "1" ? "mcp" : "connection");
localStorage.setItem("i18nextLng", "zh");
mockWindows("main");
mockIPC(async (command, args: any) => {
  if (command === "peek_pending_deeplink") return showImport ? {
    id: 1, link: {kind: "import", request: {version: "v1", resource: "provider",
      endpoint: "https://gateway.example/v1", apiKey: "fixture-key"}},
  } : null;
  if (command === "ack_pending_deeplink") { showImport = false; return; }
  if (command === "oceanway_mcp_details") return {
    endpoint: configured ? savedBaseUrl : null,
    tools: ["generate_images","get_image_job","cancel_image_job","retry_image_job","get_image_models",
      ...(savedVideo ? ["get_video_models","generate_video","get_video_job"] : [])],
  };
  if (command === "oceanway_get_connection")
    return {
      configured,
      videoEnabled: savedVideo,
      codexPreferences,
      keyPreview: configured ? "fixture…key" : null,
      baseUrl: savedBaseUrl,
      configuredApps,
      defaultImageModel: savedImageModel,
    };
  if (command === "oceanway_detect_apps")
    return apps.map(([appId, name]) => ({
      appId,
      name,
      installed:
        installedCli.has(appId) || (appId === "codex" && codexDesktopInstalled),
      desktopInstalled: appId === "codex" && codexDesktopInstalled,
      codexLanguageManaged: appId === "codex" && languageManaged,
      configExists:
        !empty && !desktopOnly && ["codex", "claude"].includes(appId),
      configurable: true,
    }));
  if (command === "get_tool_versions")
    return (args.tools ?? []).map((name: string) => ({
      name,
      version: installedCli.has(name) ? fixtureVersion : null,
      latest_version: fixtureVersion,
      error: null,
      installed_but_broken: false,
      desktop_installed: name === "codex" && codexDesktopInstalled,
      env_type: "windows",
      wsl_distro: null,
      update_blocked_by_node: null,
    }));
  if (
    command === "list_tool_installations" ||
    command === "probe_tool_installations"
  )
    return (args.tools ?? []).map((tool: string) => ({
      tool,
      installs: installedCli.has(tool)
        ? [
            {
              path: `fixture-only/${tool}`,
              version: fixtureVersion,
              runnable: true,
              error: null,
              source: "system",
              is_path_default: true,
            },
          ]
        : [],
      is_conflict: false,
      needs_confirmation: false,
      command: "",
      anchored: false,
      unmanaged: true,
    }));
  if (command === "get_claude_desktop_status")
    return { supported: true, installed: false, configured: false };
  if (
    command === "run_tool_lifecycle_action" ||
    command === "prepare_tool_uninstall"
  )
    throw new Error("界面测试不会安装、升级或卸载本机应用。");
  if (command === "open_external") {
    window.open(args.url, "_blank", "noopener,noreferrer");
    return true;
  }
  if (command === "oceanway_check_key") {
    if (!configured && args.apiKey !== "fixture-key")
      throw new Error("界面测试请填写 fixture-key，不使用真实 Key。");
    // Sanitized catalog from the same Console Key used for native acceptance.
    const base = new URL((args.baseUrl ?? savedBaseUrl).trim());
    if (
      !["https:", "http:"].includes(base.protocol) ||
      base.username ||
      base.password ||
      base.search ||
      base.hash
    )
      throw new Error("请输入有效的 HTTP 或 HTTPS 服务地址。");
    if (base.pathname === "/") base.pathname = "/v1";
    return {
      ...liveModelCatalog,
      videoAvailable: base.toString().replace(/\/+$/, "") === OCEANWAY_API_BASE && query.get("videos") !== "0",
      baseUrl: base.toString().replace(/\/+$/, ""),
      models: liveModelCatalog.models.filter(
        (model) => query.get("images") !== "0" || model.modelType !== "image",
      ),
    };
  }
  if (command === "oceanway_codex_language") {
    if (query.has("codexRunning") && !args.closeCodexConfirmed) throw "OCEANWAY_CODEX_CLOSE_REQUIRED";
    query.delete("codexRunning");
    return previewLanguage(args.restore);
  }
  if (command === "oceanway_apply_config") {
    if (query.has("codexRunning") && args.request.apps.some((a: any) => a.appId === "codex")) {
      if (!args.request.closeCodexConfirmed) throw "OCEANWAY_CODEX_CLOSE_REQUIRED";
      query.delete("codexRunning");
    }
    configured = true;
    savedBaseUrl = args.request.baseUrl ?? savedBaseUrl;
    configuredApps = args.request.apps.map((a: any) => a.appId);
    if (configuredApps.includes("codex") && args.request.codexPreferences) {
      codexPreferences = { ...codexPreferences, ...args.request.codexPreferences };
    }
    savedImageModel = args.request.imageModel ?? savedImageModel;
    savedVideo = savedBaseUrl === OCEANWAY_API_BASE && args.request.enableVideo === true && query.get("videos") !== "0";
    if ((args.request.imageModel || savedVideo) && query.get("error") !== "image") {
      const server = servers.oceanway_images ??= {
        id: "oceanway_images",
        name: "Oceanway MCP",
        server: { command: "oceanway-config", args: ["--image-mcp-stdio"] },
        apps: { claude: false, codex: false, gemini: false, opencode: false, openclaw: false, hermes: false },
        tags: ["image", "oceanway-managed"],
      };
      for (const app of configuredApps) {
        server.apps[app as keyof typeof server.apps] = true;
      }
    }
    return {
      codexLanguage: args.request.codexChinese && configuredApps.includes("codex")
        ? previewLanguage(false) : undefined,
      results: args.request.apps.map((a: any) => ({
        appId: a.appId,
        ok: true,
        videoConfigured: savedVideo && query.get("error") !== "image",
        message: "界面测试：配置结果示例",
        imageConfigured:
          !!args.request.imageModel &&
          a.appId !== "openclaw" &&
          query.get("error") !== "image",
        imageMessage: args.request.imageModel
          ? a.appId === "openclaw"
            ? "OpenClaw 的图片工具尚需适配"
            : query.get("error") === "image"
              ? "图片工具启动失败，请重新配置。"
              : "Oceanway 图片工具已配置，可在对话中直接生图。"
          : null,
      })),
      restartRequired: true,
      backupPath: "fixture/backups",
      imagesConfigured:
        !!args.request.imageModel &&
        query.get("error") !== "image" &&
        !args.request.apps.some((a: any) => a.appId === "openclaw"),
    };
  }
  if (command === "oceanway_launch_app") {
    if (query.has("codexReopened") && args.appId === "codex" && !args.restart) throw "OCEANWAY_CODEX_RESTART_REQUIRED";
    return {
      launched: false,
      restartRequired: true,
      message: "界面测试不会启动或重启本机应用。",
    };
  }
  if (command === "get_settings")
    return {
      language: "zh",
      checkToolUpdatesOnStartup: false,
      visibleApps: Object.fromEntries(apps.map(([id]) => [id, true])),
    };
  if (
    command === "get_providers" ||
    command === "get_proxy_takeover_status" ||
    command === "check_all_env_conflicts"
  )
    return {};
  if (command === "get_current_provider") return "";
  if (command === "get_mcp_servers") return structuredClone(servers);
  if (command === "toggle_mcp_app") {
    const server = servers[args.serverId];
    if (!server) throw new Error("MCP 不存在");
    server.apps[args.app as keyof typeof server.apps] = args.enabled;
    return;
  }
  if (command === "upsert_mcp_server") {
    servers[args.server.id] = structuredClone(args.server);
    return;
  }
  if (command === "delete_mcp_server") return delete servers[args.id];
  if (command === "get_proxy_status")
    return { running: false, currentProviders: [], totalRequests: 0 };
  if (command === "get_app_mode")
    return { mode: "direct", direct: null, route: null };
  if (command === "get_usage_summary")
    return { totalCost: "0", totalTokens: 0, totalRequests: 0 };
  if (command === "get_models_dev_sync_config")
    return { config: { autoSyncEnabled: false, lastSyncAt: null } };
  if (command === "auth_get_status") return { connected: false, accounts: [] };
  if (
    command === "list_sessions" ||
    command === "take_startup_attach_failures" ||
    command === "get_managed_auth_statuses"
  )
    return [];
  if (command === "plugin:app|version") return fixtureVersion;
  if (command === "is_portable_mode") return false;
  if (command === "plugin:updater|check") {
    if (query.get("update") !== "available") return null;
    return {
      rid: 1,
      currentVersion: fixtureVersion,
      version: "0.0.1-fixture",
      body: "这是启动更新提醒的界面预览，预览时不会下载或安装软件。",
    };
  }
  if (command === "plugin:resources|close") return null;
  if (command === "install_update_and_restart")
    throw new Error("界面预览不能安装更新，请使用正式客户端。");
  if (command === "get_migration_result") return false;
  if (command === "get_init_error" || command === "take_tray_navigation")
    return null;
  if (command.startsWith("plugin:event|")) return 1;
  if (command.startsWith("plugin:log|")) return null;
  if (command.startsWith("plugin:window|"))
    return command.endsWith("scale_factor") ? 1 : false;
  if (
    command.startsWith("get_") ||
    command.startsWith("list_") ||
    command.startsWith("check_")
  )
    return [];
  throw new Error(`Fixture does not implement ${command}`);
});
await import("./main");
