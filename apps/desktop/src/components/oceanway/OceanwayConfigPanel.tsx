import { useEffect, useRef, useState } from "react";
import {
  ArrowRight,
  Check,
  CheckCircle2,
  ChevronDown,
  CircleAlert,
  Download,
  Eye,
  EyeOff,
  History,
  Image,
  KeyRound,
  Loader2,
  RefreshCw,
} from "lucide-react";
import { useQueryClient } from "@tanstack/react-query";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import { APP_DISPLAY_NAME, AppGlyph } from "@/components/shell/AppGlyph";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Checkbox } from "@/components/ui/checkbox";
import { ConfirmDialog } from "@/components/ConfirmDialog";

import { cn } from "@/lib/utils";
import {
  desktopDownloadUrl,
  type DownloadApp,
} from "@/components/apps/officialInstallLinks";
import {
  oceanwayApi,
  type ConnectionSummary,
  type DetectedApp,
  type ModelCatalog,
  type ApplyResult,
  type LanguageResult,
} from "@/lib/api/oceanway";
import type { AppId } from "@/lib/api";
import type { CodexProtocol, WebsiteConnection } from "@/lib/api/oceanway";
import { OCEANWAY_API_BASE } from "@/config/oceanway";
import { CodexLanguageControls } from "./CodexLanguageControls";
import { codexEdits, CodexPreferenceFields, type CodexDraft } from "./CodexPreferenceFields";
import { ModelSelection } from "./ModelSelection";
import {
  compatibleConversationModels,
  conversationChoices,
  familyModels,
  needsCodexBridge,
  imageModels,
  recommendedModel,
  recommendedImageModel,
} from "./models";

import {
  AgentInstallProgress,
  useAgentInstaller,
} from "./AgentInstallProgress";
import { ClaudeDesktopRuntime } from "./ClaudeDesktopRuntime";

const errorText = (e: unknown) =>
  e instanceof Error
    ? e.message
    : typeof e === "string"
      ? e
      : "操作失败，请重试。";
const COMMON_APPS = ["codex", "claude"];
const FAMILY_LABELS: Record<string, string> = {
  codex: "GPT",
  claude: "Claude",
  "claude-desktop": "Claude",
  gemini: "Gemini",
};
const available = (app: DetectedApp) =>
  app.configurable && (app.installed || app.configExists);

/** Guided setup using CC Switch's components, configuration and launch services. */
export function OceanwayConfigPanel({
  appId,
  onOpenApps,
  websiteImport,
  onImportReceived,
}: {
  appId?: AppId;
  onOpenApps?: () => void;
  websiteImport?: WebsiteConnection;
  onImportReceived?: () => void;
}) {
  const queryClient = useQueryClient();
  const installer = useAgentInstaller();
  const [connection, setConnection] = useState<ConnectionSummary>();
  const [apps, setApps] = useState<DetectedApp[]>([]);
  const [key, setKey] = useState(websiteImport?.apiKey ?? "");
  const [baseUrl, setBaseUrl] = useState(websiteImport?.endpoint ?? OCEANWAY_API_BASE);
  const addressEdited = useRef(!!websiteImport);
  const keyBoundToSite = useRef(!!websiteImport);
  const autoCheckImport = useRef(!!websiteImport);
  const [showKey, setShowKey] = useState(false);
  const [editingKey, setEditingKey] = useState(false);
  const [editingModels, setEditingModels] = useState<Record<string, boolean>>(
    {},
  );
  const [editingImage, setEditingImage] = useState(false);
  const [catalog, setCatalog] = useState<ModelCatalog>();
  const [codexDraft, setCodexDraft] = useState<CodexDraft>({});
  const [codexChinese, setCodexChinese] = useState(false);
  const [language, setLanguage] = useState<LanguageResult>();
  const [codexProtocol, setCodexProtocol] = useState<CodexProtocol>();
  const [selected, setSelected] = useState<string[]>([]);
  const [models, setModels] = useState<Record<string, string>>({});
  const [selectedModels, setSelectedModels] = useState<
    Record<string, string[]>
  >({});
  const [imageModel, setImageModel] = useState("");
  const [enableVideo, setEnableVideo] = useState(false);
  const [selectedImages, setSelectedImages] = useState<string[]>([]);
  const [busy, setBusy] = useState<"load" | "check" | "save" | "launch" | "language" | null>(
    "load",
  );
  const [error, setError] = useState("");
  const [result, setResult] = useState<ApplyResult>();
  const [launchMessage, setLaunchMessage] = useState("");
  const [downloadMessage, setDownloadMessage] = useState("");
  const [restartApp, setRestartApp] = useState<string>();
  const [confirmCloseCodex, setConfirmCloseCodex] = useState<"save" | "repair" | "restore">();
  const [openingId, setOpeningId] = useState<string>();
  const generation = useRef(0);
  const initialized = useRef(false);
  const detectedIds = useRef<string[]>([]);
  const pictures = imageModels(catalog?.models ?? []);
  const codexChatBridge = selected.includes("codex") &&
    (codexProtocol ? codexProtocol === "openai-chat" :
      needsCodexBridge(catalog?.models ?? [], selectedModels.codex ?? []));
  const officialVideo = catalog?.baseUrl === OCEANWAY_API_BASE && !!catalog.videoAvailable;
  const canReuseKey = connection?.configured &&
    baseUrl.trim().replace(/\/+$/, "") === connection.baseUrl.replace(/\/+$/, "");
  const displayed = appId ? apps.filter((a) => a.appId === appId) : apps;
  const edits = codexEdits(selected.includes("codex") ? codexDraft : {}, connection?.codexPreferences);
  const canSave =
    !!catalog &&
    !edits.error &&
    selected.length > 0 &&
    selected.every(
      (id) => !!models[id] && selectedModels[id]?.includes(models[id]),
    ) &&
    !busy;
  const step = result ? 3 : catalog ? 2 : 1;
  const appName = (id: string) => apps.find((a) => a.appId === id)?.name ?? id;
  const codexApp = displayed.find((app) => app.appId === "codex");
  const hasDesktop = codexApp?.desktopInstalled ?? codexApp?.installed;
  const includeChinese = !!hasDesktop && selected.includes("codex") && codexChinese;
  const resultComplete =
    result?.results.length &&
    result.codexLanguage?.ok !== false &&
    result.results.every((r) => r.ok && (!imageModel || r.imageConfigured) && (!enableVideo || r.videoConfigured));

  async function refresh() {
    setBusy("load");
    setError("");
    try {
      await Promise.all(
        Object.values(installer.jobs)
          .filter(
            (job) =>
              (!appId || job.appId === appId) &&
              ["ready", "awaiting_install"].includes(job.stage),
          )
          .map((job) => installer.check(job.appId)),
      );
      const [summary, detected] = await Promise.all([
        oceanwayApi.connection().catch((e) => {
          // Desktop language repair is available even with an unreadable provider.
          setError(errorText(e));
          return undefined;
        }),
        oceanwayApi.detectApps(),
      ]);
      const newlyAvailable = detected
        .filter(
          (a) =>
            available(a) &&
            (appId ? a.appId === appId : COMMON_APPS.includes(a.appId)) &&
            (appId ||
              !initialized.current ||
              !detectedIds.current.includes(a.appId)),
        )
        .map((a) => a.appId);
      setConnection(summary);
      if (summary && !addressEdited.current) setBaseUrl(summary.baseUrl);
      setApps(detected);
      setSelected((previous) => [
        ...new Set([
          ...previous.filter(
            (id) =>
              (!appId || id === appId) &&
              detected.some((a) => a.appId === id && available(a)),
          ),
          ...newlyAvailable,
        ]),
      ]);
      initialized.current = true;
      detectedIds.current = detected.filter(available).map((a) => a.appId);
      if (catalog) {
        setModels((previous) =>
          Object.fromEntries(
            detected.map((a) => [
              a.appId,
              previous[a.appId] ??
                recommendedModel(
                  a.appId,
                  compatibleConversationModels(a.appId, catalog.models, "", codexProtocol),
                ),
            ]),
          ),
        );
        setSelectedModels((previous) =>
          Object.fromEntries(
            detected.map((a) => [
              a.appId,
              previous[a.appId] ??
                familyModels(
                  a.appId,
                  compatibleConversationModels(
                    a.appId,
                    catalog.models,
                    models[a.appId],
                    codexProtocol,
                  ),
                ),
            ]),
          ),
        );
      }
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }
  useEffect(() => {
    onImportReceived?.();
    void refresh();
    return () => {
      generation.current++;
    };
  }, [appId]);

  useEffect(() => {
    if (busy === null && apps.length && autoCheckImport.current) {
      autoCheckImport.current = false;
      void check();
    }
  }, [busy, apps]);

  useEffect(() => {
    if (installer.installed) void refresh();
  }, [installer.installed]);

  function changeKey(value: string) {
    autoCheckImport.current = false;
    generation.current++;
    setKey(value);
    setCatalog(undefined);
    setCodexProtocol(undefined);
    setCodexDraft({});
    setResult(undefined);
    setModels({});
    setSelectedModels({});
    setEditingModels({});
    setImageModel("");
    setEnableVideo(false);
    setSelectedImages([]);
    setEditingImage(false);
    setError("");
    setLaunchMessage("");
  }
  async function check() {
    const current = ++generation.current;
    keyBoundToSite.current = true;
    setBusy("check");
    setError("");
    setResult(undefined);
    setLaunchMessage("");
    try {
      const data = await oceanwayApi.checkKey(key.trim(), baseUrl.trim());
      if (current !== generation.current) return;
      setCatalog(data);
      setBaseUrl(data.baseUrl);
      const sameConnection =
        !key.trim() && data.baseUrl === connection?.baseUrl;
      const retryingCatalog = catalog?.baseUrl === data.baseUrl;
      const restoredProtocol = retryingCatalog ? codexProtocol
        : sameConnection ? connection?.appModels?.codex?.codexProtocol : undefined;
      setCodexProtocol(restoredProtocol);
      setEnableVideo(!!(data.baseUrl === OCEANWAY_API_BASE && data.videoAvailable &&
        (retryingCatalog ? enableVideo : sameConnection && connection?.videoEnabled)));
      const previouslyUntyped = new Set(
        catalog?.models.filter((m) => m.modelType === undefined).map((m) => m.id),
      );
      const selectionFor = (id: string) => {
        const saved = retryingCatalog
          ? {
              model: models[id],
              models: selectedModels[id] ?? [],
              confirmedTextModels: selectedModels[id]?.filter((model) => previouslyUntyped.has(model)),
            }
          : sameConnection ? connection?.appModels?.[id] : undefined;
        let choices = conversationChoices(
          id,
          data.models,
          saved?.model,
          restoredProtocol,
        );
        if (saved && !choices.all.includes(saved.model)) {
          choices = conversationChoices(id, data.models, "", restoredProtocol);
        }
        const selected = saved?.models.filter((model) =>
          choices.text.includes(model) ||
          (choices.manual.includes(model) && saved.confirmedTextModels?.includes(model)),
        );
        const list = selected?.length ? selected : familyModels(id, choices.text);
        return {
          models: list,
          model:
            saved && list.includes(saved.model)
              ? saved.model
              : recommendedModel(id, list) || selected?.[0] || "",
        };
      };
      const selections = apps.map(({ appId }) => ({ appId, ...selectionFor(appId) }));
      setModels(Object.fromEntries(selections.map((s) => [s.appId, s.model])));
      setSelectedModels(Object.fromEntries(selections.map((s) => [s.appId, s.models])));
      if (!retryingCatalog) setEditingModels({});
      const images = imageModels(data.models);
      const savedImages = (retryingCatalog ? selectedImages
        : sameConnection ? connection?.allowedImageModels : undefined)?.filter((id) => images.includes(id));
      const chosenImages = savedImages?.length ? savedImages : images;
      setSelectedImages(chosenImages);
      const savedImage = retryingCatalog ? imageModel : sameConnection ? connection?.defaultImageModel : undefined;
      setImageModel(savedImage && chosenImages.includes(savedImage) ? savedImage : recommendedImageModel(chosenImages));
      setEditingImage(false);
      setEditingKey(false);
      setShowKey(false);
    } catch (e) {
      if (current === generation.current) {
        // A failed refresh should not discard the user's current selections.
        // Native apply always rechecks authorization against a fresh catalog.
        setError(errorText(e));
      }
    } finally {
      if (current === generation.current) setBusy(null);
    }
  }
  async function save(closeCodexConfirmed = false) {
    if (!canSave) return;
    setConfirmCloseCodex(undefined);
    setBusy("save");
    setError("");
    setLaunchMessage("");
    try {
      const chosen = new Set(selected.flatMap((id) => selectedModels[id]));
      const confirmedTextModels = catalog!.models
        .filter((m) => m.modelType === undefined && chosen.has(m.id))
        .map((m) => m.id);
      const response = await oceanwayApi.apply({
        apiKey: key.trim(),
        ...(confirmedTextModels.length ? { confirmedTextModels } : {}),
        ...(selected.includes("codex") && codexProtocol ? { codexProtocol } : {}),
        ...(codexChatBridge ? { codexChatBridge: true } : {}),
        ...(edits.changes ? { codexPreferences: edits.changes } : {}),
        ...(includeChinese ? { codexChinese: true } : {}),
        ...(officialVideo && enableVideo ? { enableVideo: true } : {}),
        ...(closeCodexConfirmed ? { closeCodexConfirmed: true } : {}),
        baseUrl: catalog!.baseUrl,
        apps: selected.map((id) => ({
          appId: id,
          model: models[id],
          models: selectedModels[id],
        })),
        ...(imageModel
          ? { imageModel, allowedImageModels: selectedImages }
          : {}),
      });
      setResult(response);
      if (response.codexLanguage) {
        setLanguage(response.codexLanguage);
        setCodexChinese(false);
      }
      await queryClient.invalidateQueries();
      if (response.results.some((r) => r.ok)) {
        // Never persist the Key in the browser, including the preview.
        setKey("");
        setConnection(await oceanwayApi.connection());
        if (response.results.some((r) => r.appId === "codex" && r.ok)) {
          setCodexDraft({});
        }
      }
    } catch (e) {
      if (errorText(e) === "OCEANWAY_CODEX_CLOSE_REQUIRED") {
        setConfirmCloseCodex("save");
      } else {
        setError(errorText(e));
      }
    } finally {
      setBusy(null);
    }
  }
  async function changeLanguage(restore: boolean, confirmed = false) {
    if (busy) return;
    setConfirmCloseCodex(undefined);
    setBusy("language");
    setError("");
    setLaunchMessage("");
    try {
      const outcome = await oceanwayApi.codexLanguage(restore, confirmed);
      setLanguage(outcome);
      setCodexChinese(false);
      setResult((current) => current && { ...current, codexLanguage: outcome });
    } catch (e) {
      if (errorText(e) === "OCEANWAY_CODEX_CLOSE_REQUIRED") {
        setConfirmCloseCodex(restore ? "restore" : "repair");
      } else {
        setError(errorText(e));
      }
    } finally {
      setBusy(null);
    }
  }

  function languageControls() {
    if (!hasDesktop) return null;
    return (
      <CodexLanguageControls
        checked={includeChinese}
        onChange={!result && catalog && selected.includes("codex") ? setCodexChinese : undefined}
        managed={language?.managed ?? !!codexApp?.codexLanguageManaged}
        disabled={!!busy}
        running={busy === "language" || (busy === "save" && includeChinese)}
        outcome={language}
        onAction={(restore) => void changeLanguage(restore)}
        showLaunch={!result}
        onLaunch={() => void launch("codex", false)}
      />
    );
  }

  async function launch(id: string, restart: boolean) {
    setOpeningId(id);
    setRestartApp(undefined);
    setBusy("launch");
    setError("");
    setLaunchMessage("");
    try {
      setLaunchMessage((await oceanwayApi.launch(id, restart)).message);
    } catch (e) {
      if (id === "codex" && !restart && errorText(e) === "OCEANWAY_CODEX_RESTART_REQUIRED") {
        setRestartApp(id);
      } else {
        setError(errorText(e));
      }
    } finally {
      setBusy(null);
      setOpeningId(undefined);
    }
  }
  async function install(id: string) {
    setError("");
    setDownloadMessage("");
    try {
      await installer.start(id);
    } catch (e) {
      setError(errorText(e));
    }
  }

  if (
    appId &&
    initialized.current &&
    !apps.some((app) => app.appId === appId)
  ) {
    const name = APP_DISPLAY_NAME[appId];
    return (
      <div
        id="main-content"
        className="min-h-0 flex-1 overflow-y-auto scroll-stable px-4 pb-8 pt-6 sm:px-6"
      >
        <section className="mx-auto max-w-[760px] rounded-panel border border-border bg-surface p-6">
          <AppGlyph app={appId} size={32} />
          <h2 className="mt-4 text-title font-semibold text-fg-1">
            {name} 尚未开放 Oceanway 接入
          </h2>
          <p className="mt-2 text-body leading-relaxed text-fg-2">
            你可以在“应用安装”中安装和更新 {name}。
            {appId === "hermes" && "上方“记忆”页可以查看和保存现有记忆。"}
          </p>
          {onOpenApps && (
            <Button className="mt-5" onClick={onOpenApps}>
              <Download className="h-4 w-4" />
              管理应用安装
            </Button>
          )}
        </section>
      </div>
    );
  }

  return (
    <>
      {!appId && (
        <AppPageHeader
          icon={<KeyRound className="h-5 w-5" />}
          title="连接 Oceanway"
          actions={
            <Button
              variant="quiet"
              size="regular"
              disabled={!!busy}
              onClick={() => void refresh()}
            >
              <RefreshCw
                className={cn("h-4 w-4", busy === "load" && "animate-spin")}
              />
              重新检测
            </Button>
          }
        />
      )}
      <div
        id="main-content"
        className="min-h-0 flex-1 overflow-y-auto scroll-stable px-4 pb-8 pt-6 sm:px-6"
      >
        <div className="mx-auto max-w-[760px] space-y-6">
          <ol
            aria-label="配置进度"
            className="flex items-center gap-2 text-caption sm:gap-4"
          >
            {["连接 Oceanway", "选择应用", "开始使用"].map((label, i) => (
              <li
                key={label}
                aria-current={step === i + 1 ? "step" : undefined}
                className={cn(
                  "flex min-w-0 flex-1 items-center gap-2",
                  step < i + 1 ? "text-fg-3" : "text-fg-1",
                )}
              >
                <span
                  className={cn(
                    "flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-caption font-medium",
                    step > i + 1
                      ? "bg-success-soft text-success-text"
                      : step === i + 1
                        ? "bg-action text-action-fg"
                        : "bg-subtle text-fg-3",
                  )}
                >
                  {step > i + 1 ? <Check className="h-3.5 w-3.5" /> : i + 1}
                </span>
                <span className="truncate">{label}</span>
                {i < 2 && (
                  <span className="ms-1 hidden h-px flex-1 bg-border sm:block" />
                )}
              </li>
            ))}
          </ol>
          <div>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h2 className="text-xl font-semibold tracking-tight text-fg-1">
                {result
                  ? resultComplete
                    ? "准备好了，开始使用吧"
                    : "配置结果"
                  : appId
                    ? `让 ${appName(appId)} 连上 Oceanway`
                    : "连接你的 AI 应用"}
              </h2>
              {appId && (
                <Button
                  variant="quiet"
                  size="compact"
                  disabled={!!busy}
                  onClick={() => void refresh()}
                >
                  <RefreshCw
                    className={cn(
                      "h-3.5 w-3.5",
                      busy === "load" && "animate-spin",
                    )}
                  />
                  重新检测
                </Button>
              )}
            </div>
            <p className="mt-2 text-body leading-relaxed text-fg-2">
              {result
                ? result.results.some((item) => item.ok)
                  ? "打开已配好的应用，就可以开始对话。"
                  : "根据下方提示调整后，再试一次。"
                : "填入服务地址和 API Key，连接后选择应用和模型。"}
            </p>
          </div>
          {error && !result && (
            <div
              role="alert"
              className="flex items-start gap-2 rounded-panel border border-border bg-danger-soft p-3 text-body text-danger-text"
            >
              <CircleAlert className="mt-0.5 h-4 w-4 shrink-0" />
              <span className="break-words">{error}</span>
            </div>
          )}
          {!result ? (
            <>
              <section
                aria-label="Oceanway 连接"
                className="rounded-panel border border-border bg-surface p-5"
              >
                {catalog && !editingKey ? (
                  <div className="flex flex-wrap items-center gap-3">
                    <CheckCircle2 className="h-5 w-5 text-success-text" />
                    <div className="min-w-0 flex-1">
                      <h3 className="text-body font-semibold">
                        {catalog.baseUrl === OCEANWAY_API_BASE
                          ? "Oceanway 已连接"
                          : "服务已连接"}
                      </h3>
                      <p role="status" className="mt-1 text-caption text-fg-3">
                        {catalog.models.length} 个可用模型{catalog.compatibilityWarning
                          ? "，已保留授权模型列表"
                          : selected.some((id) => !models[id])
                            ? "，请为应用选择对话模型"
                            : "，已为你选好默认模型"}
                      </p>
                      <p className="mt-1 break-all text-caption text-fg-3">
                        {catalog.baseUrl}
                      </p>
                    </div>
                    <Button
                      type="button"
                      variant="quiet"
                      size="compact"
                      disabled={!!busy}
                      onClick={() => void check()}
                    >
                      <RefreshCw className={cn("h-3.5 w-3.5", busy === "check" && "animate-spin")} />
                      {catalog.compatibilityWarning ? "重新读取模型目录" : "刷新模型"}
                    </Button>
                    <Button
                      variant="quiet"
                      size="compact"
                      disabled={!!busy}
                      onClick={() => setEditingKey(true)}
                    >
                      更换 Key 或地址
                    </Button>
                  </div>
                ) : (
                  <form
                    onSubmit={(e) => {
                      e.preventDefault();
                      if (!busy && (key.trim() || canReuseKey))
                        void check();
                    }}
                  >
                    <div className="mb-4">
                      <label htmlFor="oceanway-base-url" className="text-body font-semibold">
                        服务地址（Base URL）
                      </label>
                      <div className="mt-2 flex gap-2">
                        <Input
                          id="oceanway-base-url"
                          value={baseUrl}
                          disabled={!!busy}
                          autoComplete="off"
                          spellCheck={false}
                          placeholder={OCEANWAY_API_BASE}
                          onChange={(e) => {
                            addressEdited.current = true;
                            setBaseUrl(e.target.value);
                            changeKey(keyBoundToSite.current ? "" : key);
                          }}
                        />
                        <Button
                          type="button"
                          variant="quiet"
                          disabled={!!busy || baseUrl === OCEANWAY_API_BASE}
                          onClick={() => {
                            addressEdited.current = true;
                            setBaseUrl(OCEANWAY_API_BASE);
                            changeKey(keyBoundToSite.current ? "" : key);
                          }}
                        >
                          恢复默认
                        </Button>
                      </div>
                    </div>
                    <label
                      htmlFor="oceanway-key"
                      className="text-body font-semibold"
                    >
                      API Key
                    </label>
                    <p
                      id="oceanway-key-hint"
                      className="mt-1 text-caption text-fg-3"
                    >
                      使用该站点签发的 API Key。
                    </p>
                    <div className="mt-3 flex flex-col gap-2 sm:flex-row">
                      <div className="relative min-w-0 flex-1">
                        <Input
                          id="oceanway-key"
                          type={showKey ? "text" : "password"}
                          autoComplete="off"
                          spellCheck={false}
                          aria-describedby="oceanway-key-hint"
                          value={key}
                          disabled={!!busy}
                          placeholder={
                            canReuseKey
                              ? "Key 已保存，可直接连接"
                              : "粘贴你的 API Key"
                          }
                          onChange={(e) => changeKey(e.target.value)}
                          className="h-10 pe-10"
                        />
                        <button
                          type="button"
                          disabled={!!busy}
                          onClick={() => setShowKey((v) => !v)}
                          aria-label={showKey ? "隐藏 Key" : "显示 Key"}
                          className="absolute end-2 top-1/2 -translate-y-1/2 rounded p-1 text-fg-3 focus-visible:outline focus-visible:outline-2"
                        >
                          {showKey ? (
                            <EyeOff className="h-4 w-4" />
                          ) : (
                            <Eye className="h-4 w-4" />
                          )}
                        </button>
                      </div>
                      <Button
                        type="submit"
                        variant="solid"
                        className="h-10 px-5"
                        disabled={
                          !!busy || (!key.trim() && !canReuseKey)
                        }
                      >
                        {busy === "check" ? (
                          <Loader2 className="h-4 w-4 animate-spin" />
                        ) : (
                          <ArrowRight className="h-4 w-4" />
                        )}
                        {busy === "check" ? "正在连接…" : "连接并继续"}
                      </Button>
                    </div>
                    {catalog && (
                      <Button
                        type="button"
                        variant="quiet"
                        size="compact"
                        className="mt-2"
                        onClick={() => setEditingKey(false)}
                      >
                        取消更换
                      </Button>
                    )}
                  </form>
                )}
                {catalog?.compatibilityWarning && !editingKey && (
                  <div role="status" className="mt-3 flex flex-wrap items-center gap-2 text-caption text-warning-text">
                    <span>{catalog.compatibilityWarning}</span>
                  </div>
                )}
              </section>
              <section
                aria-labelledby="oceanway-apps-label"
                className="space-y-3"
              >
                <header className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
                  <div className="min-w-0">
                    <h3
                      id="oceanway-apps-label"
                      className="text-body font-semibold"
                    >
                      {appId ? "应用设置" : "你想用哪个应用？"}
                    </h3>
                    <p className="mt-1 text-caption text-fg-3">
                      {appId
                        ? catalog
                          ? "已勾选推荐系列，可多选模型，再设置默认模型。"
                          : "连接后会自动选择模型。"
                        : apps.some(available)
                          ? "可以多选。默认勾选已安装的常用应用。"
                          : "先安装一个应用，再回来完成配置。"}
                    </p>
                  </div>
                  {catalog && (
                    <div className="ms-auto flex max-w-full flex-wrap items-center justify-end gap-2">
                      <span id="oceanway-apply-summary" aria-live="polite" className="text-caption text-fg-2">
                        {!selected.length
                          ? "请先选择一个应用"
                          : selected.some((id) => !models[id])
                            ? "请为所选应用选择模型"
                            : `已选 ${selected.length} 个应用`}
                      </span>
                      <Button
                        type="button"
                        variant="solid"
                        className="h-10 px-5"
                        aria-describedby="oceanway-apply-summary"
                        disabled={!canSave}
                        onClick={() => void save()}
                      >
                        {busy === "save" ? (
                          <Loader2 className="h-4 w-4 animate-spin" />
                        ) : (
                          <ArrowRight className="h-4 w-4" />
                        )}
                        {busy === "save" ? "正在配置…" : "一键配置"}
                      </Button>
                    </div>
                  )}
                  {busy === "load" && (
                    <span role="status" className="text-caption text-fg-3">
                      正在检测应用…
                    </span>
                  )}
                </header>
                <div className="space-y-2">
                  {displayed.map((app) => {
                    const checked = selected.includes(app.appId);
                    const family = FAMILY_LABELS[app.appId];
                    const missingModel =
                      !!catalog && checked && !models[app.appId];
                    const isEditing = editingModels[app.appId] || missingModel;
                    const { text: compatible, manual } = conversationChoices(
                      app.appId,
                      catalog?.models ?? [],
                      models[app.appId],
                      codexProtocol,
                    );
                    const recommended = familyModels(app.appId, compatible);
                    const modelChoices = [...recommended, ...compatible.filter((id) => !recommended.includes(id))];
                    return (
                      <div
                        key={app.appId}
                        className={cn(
                          "overflow-hidden rounded-panel border bg-surface transition-colors",
                          checked ? "border-border-strong" : "border-border",
                        )}
                      >
                        <div className="flex flex-wrap items-center gap-x-3 gap-y-2 px-4 py-3.5">
                          <label
                            className={cn(
                              "flex min-w-0 flex-1 items-center gap-3",
                              available(app) && "cursor-pointer",
                            )}
                          >
                            <Checkbox
                              aria-label={`配置 ${app.name}`}
                              checked={checked}
                              disabled={!!busy || !available(app)}
                              onCheckedChange={(value) =>
                                setSelected((s) =>
                                  value
                                    ? [...new Set([...s, app.appId])]
                                    : s.filter((id) => id !== app.appId),
                                )
                              }
                            />
                            <AppGlyph app={app.appId as AppId} size={26} />
                            <div className="min-w-0">
                              <span className="block text-body font-semibold">
                                {app.name}
                              </span>
                              <span className="mt-1 block text-caption text-fg-3">
                                {!app.configurable
                                  ? (app.reason ?? "正在适配")
                                  : app.desktopInstalled
                                    ? `已检测到 ${app.name}${app.name.endsWith("Desktop") ? "" : " 桌面版"}`
                                    : app.installed
                                      ? "已安装"
                                      : app.configExists
                                        ? "检测到已有配置"
                                        : "尚未安装"}
                              </span>
                            </div>
                          </label>
                          {!app.installed &&
                            desktopDownloadUrl(app.appId as DownloadApp) && (
                              <Button
                                variant="outline"
                                size="regular"
                                disabled={
                                  !!busy ||
                                  installer.isBusy(app.appId) ||
                                  app.installAvailable === false
                                }
                                onClick={() => void install(app.appId)}
                              >
                                {installer.isBusy(app.appId) ? (
                                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                                ) : (
                                  <Download className="h-3.5 w-3.5" />
                                )}
                                {installer.isBusy(app.appId)
                                  ? "正在处理"
                                  : app.installAvailable === false
                                    ? "当前系统暂无安装包"
                                    : "下载安装"}{" "}
                                {app.name}
                              </Button>
                            )}
                          {app.configurable &&
                            (app.installed || app.configExists) && (
                              <div className="flex min-w-0 items-center gap-2 ps-7 sm:ps-0">
                                <span
                                  className={cn(
                                    "max-w-[210px] truncate text-caption",
                                    missingModel
                                      ? "text-warning-text"
                                      : "text-fg-3",
                                  )}
                                  title={models[app.appId]}
                                >
                                  {catalog
                                    ? selectedModels[app.appId]?.length
                                      ? `已选 ${selectedModels[app.appId].length} 个模型`
                                      : "请选择可用模型"
                                    : family
                                      ? `默认使用 ${family} 系列`
                                      : "连接后自动匹配模型"}
                                </span>
                                {catalog && (
                                  <Button
                                    variant="quiet"
                                    size="compact"
                                    aria-label={`更换 ${app.name} 模型`}
                                    aria-expanded={!!isEditing}
                                    disabled={!!busy}
                                    onClick={() =>
                                      setEditingModels((s) => ({
                                        ...s,
                                        [app.appId]: !isEditing,
                                      }))
                                    }
                                  >
                                    选择模型
                                    <ChevronDown
                                      className={cn(
                                        "h-3.5 w-3.5 transition-transform",
                                        isEditing && "rotate-180",
                                      )}
                                    />
                                  </Button>
                                )}
                              </div>
                            )}
                        </div>
                        {app.appId === "codex" && catalog && checked && app.configurable && (
                          <CodexPreferenceFields
                            current={connection?.codexPreferences}
                            draft={codexDraft}
                            onChange={setCodexDraft}
                            disabled={!!busy}
                            error={edits.error}
                          />
                        )}
                        {app.appId === "codex" && languageControls()}
                        {app.appId === "codex" && codexChatBridge && (
                          <p className="px-4 pb-3 text-caption text-fg-2">
                            已选模型中有模型使用 Chat Completions。使用 Codex 时请保持 Oceanway Config 运行。
                          </p>
                        )}
                        <AgentInstallProgress appId={app.appId} />
                        {app.appId === "claude-desktop" && <ClaudeDesktopRuntime />}
                        {catalog && isEditing && app.configurable && (
                          <div className="space-y-2 border-t border-border bg-subtle px-4 py-3">
                            {app.appId === "codex" && (
                              <label className="flex flex-wrap items-center gap-2 text-caption">
                                Codex 连接协议
                                <select value={codexProtocol ?? "auto"} disabled={!!busy}
                                  className="h-9 rounded-control border border-input bg-surface px-2 text-body"
                                  onChange={(event) => {
                                    const mode = event.target.value;
                                    const next = mode === "openai-chat" || mode === "openai-responses" ? mode : undefined;
                                    setCodexProtocol(next);
                                    const choices = conversationChoices("codex", catalog.models, "", next).all;
                                    const kept = (selectedModels.codex ?? []).filter((id) => choices.includes(id));
                                    setSelectedModels((current) => ({ ...current, codex: kept }));
                                    setModels((current) => ({ ...current, codex: kept.includes(current.codex) ? current.codex : kept[0] ?? "" }));
                                  }}>
                                  <option value="auto">自动匹配</option>
                                  <option value="openai-responses">手动 · Responses（/v1/responses）</option>
                                  <option value="openai-chat">手动 · Chat Completions（/v1/chat/completions）</option>
                                </select>
                              </label>
                            )}
                            {app.appId === "codex" && codexProtocol && (
                              <p className="text-caption text-fg-2">所选协议将用于全部已勾选的 Codex 文本模型，请按站点提供的接口选择。</p>
                            )}
                            {missingModel && (
                              <p className="text-caption text-warning-text">
                                {!compatible.length && !manual.length
                                  ? `当前站点没有可确认与 ${app.name} 兼容的文本模型。`
                                  : "请选择至少一个对话模型并设置默认模型。"}
                              </p>
                            )}
                            <ModelSelection
                              label={`${app.name} 对话`}
                              choices={modelChoices}
                              manualChoices={manual}
                              selected={selectedModels[app.appId] ?? []}
                              defaultModel={models[app.appId] ?? ""}
                              disabled={!!busy}
                              onChange={(list, primary) => {
                                const supported = conversationChoices(
                                  app.appId,
                                  catalog.models,
                                  primary,
                                  codexProtocol,
                                ).all;
                                const compatibleList = list.filter((id) =>
                                  supported.includes(id),
                                );
                                setSelectedModels((previous) => ({
                                  ...previous,
                                  [app.appId]: compatibleList,
                                }));
                                setModels((previous) => ({
                                  ...previous,
                                  [app.appId]: primary,
                                }));
                              }}
                            />
                            <p className="text-caption text-fg-3">
                              配好后，可在 {app.name} 里切换已选模型。
                            </p>
                          </div>
                        )}
                      </div>
                    );
                  })}
                  {!displayed.length && !busy && (
                    <p className="rounded-panel border border-border p-4 text-body text-fg-2">
                      暂未获取到应用，请点击右上角“重新检测”。
                    </p>
                  )}
                </div>
                {displayed.some((a) => !a.installed) && (
                  <p className="text-caption text-fg-3">
                    Codex 和 Claude Desktop 从 Oceanway
                    下载完成后点击“打开安装包”，按提示装好后检测安装结果。左下角“应用”可管理所有安装。
                  </p>
                )}
                {downloadMessage && (
                  <p role="status" className="text-body text-fg-2">
                    {downloadMessage}
                  </p>
                )}
              </section>
              <section
                aria-label="在对话中生成图片和视频"
                className="rounded-panel border border-border bg-subtle p-4"
              >
                <div className="flex flex-wrap items-center gap-3">
                  <Image className="h-5 w-5 shrink-0 text-fg-2" />
                  <div className="min-w-0 flex-1">
                    <h3 className="text-body font-medium">在对话中生成图片和视频</h3>
                    <p className="mt-1 text-caption text-fg-3">
                      {!catalog
                        ? "图片：连接后可选择模型。"
                        : imageModel
                          ? `共 ${pictures.length} 个图片模型，可在对话中选择，支持一次生成多张。`
                          : pictures.length
                            ? "本次不修改生图设置。"
                            : "当前 Key 暂未开通图片模型，可以先使用对话。"}
                    </p>
                    {officialVideo ? (
                      <label className="mt-2 flex items-center gap-2 text-body">
                        <Checkbox checked={enableVideo} disabled={!!busy}
                          onCheckedChange={(value) => setEnableVideo(value === true)} />
                        为使用此站点 MCP 的应用启用视频生成（按实际调用计费）
                      </label>
                    ) : (
                      <p className="mt-1 text-caption text-fg-3">
                        {!catalog ? "视频：仅 Oceanway 官方站点支持，连接后检查 Key 权限。"
                          : catalog.baseUrl === OCEANWAY_API_BASE ? "视频：当前 Key 没有可用的视频模型。"
                          : "此 New API 站点使用原有图片 MCP，不启用视频。"}
                      </p>
                    )}
                  </div>
                  {catalog && pictures.length > 0 && (
                    <Button
                      variant="quiet"
                      size="compact"
                      disabled={!!busy}
                      aria-expanded={editingImage}
                      onClick={() => setEditingImage((v) => !v)}
                    >
                      生图设置
                      <ChevronDown
                        className={cn(
                          "h-3.5 w-3.5",
                          editingImage && "rotate-180",
                        )}
                      />
                    </Button>
                  )}
                </div>
                {editingImage && catalog && (
                  <div className="mt-3 border-t border-border pt-3">
                    <ModelSelection
                      label="图片"
                      choices={pictures}
                      selected={selectedImages}
                      defaultModel={imageModel}
                      disabled={!!busy}
                      onChange={(list, primary) => {
                        setSelectedImages(list);
                        setImageModel(primary);
                      }}
                    />
                    <p className="mt-3 text-caption text-fg-3">
                      在对话中告诉 AI 使用哪个图片模型；未指定时使用默认模型。AI
                      可查询当前 Key 的全部图片模型。
                    </p>
                  </div>
                )}
              </section>
              <div className="flex flex-wrap items-center justify-between gap-3 border-t border-border pt-4">
                <p className="flex items-center gap-2 text-caption text-fg-3">
                  <History className="h-3.5 w-3.5" />
                  原有会话继续保留
                </p>
              </div>
            </>
          ) : (
            <section
              aria-label="配置结果"
              aria-live="polite"
              className="space-y-4"
            >
              {error && (
                <p role="alert" className="break-words text-body text-danger-text">
                  {error}
                </p>
              )}
              <div className="divide-y divide-border overflow-hidden rounded-panel border border-border bg-surface">
                {result.results.map((item) => (
                  <div key={item.appId} className="p-5">
                    {item.appId === "claude-desktop" && <ClaudeDesktopRuntime />}
                    <div className="flex flex-wrap items-center gap-3">
                      <AppGlyph app={item.appId as AppId} size={28} />
                      <div className="min-w-0 flex-1">
                        <h3 className="text-body font-semibold">
                          {appName(item.appId)}
                        </h3>
                        <p
                          className={cn(
                            "mt-1 flex items-center gap-1.5 text-caption",
                            item.ok ? "text-success-text" : "text-danger-text",
                          )}
                        >
                          {item.ok ? (
                            <CheckCircle2 className="h-3.5 w-3.5" />
                          ) : (
                            <CircleAlert className="h-3.5 w-3.5" />
                          )}
                          {item.ok ? "对话已配好" : "配置未完成"}
                        </p>
                      </div>
                      {item.ok && (
                        <Button
                          variant="solid"
                          className="h-9"
                          disabled={!!busy}
                          onClick={() => {
                            if (
                              !apps.find((a) => a.appId === item.appId)
                                ?.installed &&
                              desktopDownloadUrl(item.appId as DownloadApp)
                            )
                              void install(item.appId);
                            else if (item.appId !== "codex" &&
                              apps.find((a) => a.appId === item.appId)
                                ?.desktopInstalled
                            )
                              setRestartApp(item.appId);
                            else void launch(item.appId, false);
                          }}
                        >
                          {openingId === item.appId ? (
                            <Loader2 className="h-4 w-4 animate-spin" />
                          ) : (
                            <ArrowRight className="h-4 w-4" />
                          )}
                          {openingId === item.appId ? "正在打开" : apps.find((a) => a.appId === item.appId)?.installed
                            ? "打开"
                            : "安装"}{" "}
                          {appName(item.appId)}
                        </Button>
                      )}
                    </div>
                    {item.appId === "codex" && result.codexLanguage && (
                      <div className="-mx-4 mt-3">{languageControls()}</div>
                    )}
                    {!item.ok && (
                      <p className="mt-3 break-words text-body text-danger-text">
                        {item.message}
                      </p>
                    )}
                    {item.ok &&
                      (item.imageConfigured ? (
                        <p className="mt-3 text-body text-fg-2">
                          生图已配好，试着说：“帮我画两张海边日落。”
                        </p>
                      ) : !item.videoConfigured && item.imageMessage ? (
                        <p className="mt-3 break-words text-body text-warning-text">
                          生图：{item.imageMessage}
                        </p>
                      ) : null)}
                    {item.ok && item.videoConfigured && (
                      <p className="mt-3 text-body text-fg-2">视频 MCP 已配好，可在对话中生成视频。</p>
                    )}
                    <details className="mt-3 text-caption text-fg-3">
                      <summary className="w-fit cursor-pointer rounded focus-visible:outline focus-visible:outline-2">
                        配置详情
                      </summary>
                      <div className="mt-2 space-y-1 break-words">
                        <p>{item.message}</p>
                        {item.imageConfigured && item.imageMessage && (
                          <p>{item.imageMessage}</p>
                        )}
                      </div>
                    </details>
                  </div>
                ))}
              </div>
              <div className="flex flex-wrap items-center justify-between gap-3">
                <p className="text-caption text-fg-3">
                  原有会话继续保留，配置备份已保存。
                </p>
                <Button
                  variant="quiet"
                  disabled={!!busy}
                  onClick={() => {
                    setResult(undefined);
                    setError("");
                    setLaunchMessage("");
                  }}
                >
                  返回调整
                </Button>
              </div>
            </section>
          )}
          {launchMessage && (
            <p
              role="status"
              className="rounded-panel border border-border bg-subtle p-4 text-body"
            >
              {launchMessage}
            </p>
          )}
        </div>
      </div>
      <ConfirmDialog
        isOpen={!!confirmCloseCodex}
        variant="info"
        title={confirmCloseCodex === "repair" ? "退出 Codex 后修复中文界面？"
          : confirmCloseCodex === "restore" ? "退出 Codex 后恢复原语言偏好？"
          : "退出 Codex 后继续配置？"}
        message="Codex 仍在运行。请保存工作并等当前任务结束。继续后会退出本机当前用户的 Codex 桌面、终端任务和后台服务。已保存的会话会保留。"
        confirmText={confirmCloseCodex === "save" ? "已保存，退出并配置" : "已保存，退出并继续"}
        cancelText="取消"
        onCancel={() => setConfirmCloseCodex(undefined)}
        onConfirm={() => {
          if (confirmCloseCodex === "save") void save(true);
          else if (confirmCloseCodex) void changeLanguage(confirmCloseCodex === "restore", true);
        }}
      />
      <ConfirmDialog
        isOpen={!!restartApp}
        variant="info"
        title={restartApp === "codex" ? "重启 Codex 并加载配置？" : `打开 ${restartApp ? appName(restartApp) : "应用"} 并加载配置`}
        message={restartApp === "codex" ? "Codex 已在运行。请保存工作并等任务结束，再重启桌面和后台服务。" : "如果应用已经打开，会先关闭再重新打开。请先保存正在进行的工作。"}
        confirmText={restartApp === "codex" ? "已保存，重启 Codex" : "保存好了，打开应用"}
        cancelText="稍后打开"
        pending={busy === "launch"}
        onCancel={() => setRestartApp(undefined)}
        onConfirm={() => restartApp && void launch(restartApp, true)}
      />
    </>
  );
}
