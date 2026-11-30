import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ExternalLink, RefreshCw } from "lucide-react";
import { APP_DISPLAY_NAME, AppGlyph } from "@/components/shell/AppGlyph";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import {
  mediaConnections,
  mediaInstalledEvent,
  openMediaKeys,
  type MediaConnectionStatus,
} from "@/lib/api/media-connections";
import { cn } from "@/lib/utils";

const queryKey = ["oceanway", "media-connections"] as const;
const hosts = [
  { key: "codex", app: "codex" },
  { key: "claudeCode", app: "claude" },
] as const;
const labels: Record<MediaConnectionStatus, string> = {
  notConfigured: "未配置",
  managedReadOnly: "已配置只读模式",
  managedGeneration: "已配置生成模式",
  managedMissingCredential: "缺少本机授权凭据",
  conflict: "同名配置冲突，不会覆盖",
  unavailable: "无法读取本机配置",
};

export function MediaConnections() {
  const client = useQueryClient();
  const { data, isError, isFetching, isPending, refetch } = useQuery({
    queryKey,
    queryFn: () => mediaConnections(),
    networkMode: "always",
    refetchOnMount: "always",
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
    retry: false,
  });
  const [openState, setOpenState] = useState<"idle" | "opening" | "error">(
    "idle",
  );

  useEffect(() => {
    function installed() {
      // An in-flight initial read may still describe the previous installation.
      void client
        .cancelQueries({ queryKey, exact: true })
        .then(() => client.invalidateQueries({ queryKey, exact: true }));
    }
    window.addEventListener(mediaInstalledEvent, installed);
    return () => window.removeEventListener(mediaInstalledEvent, installed);
  }, [client]);

  async function openKeys() {
    if (openState === "opening") return;
    setOpenState("opening");
    try {
      await openMediaKeys();
      setOpenState("idle");
    } catch {
      setOpenState("error");
    }
  }

  return (
    <section aria-label="媒体 MCP" className="flex flex-col gap-3">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <h2 className="text-title font-semibold text-fg-1">图片与视频</h2>
          <p className="mt-1 text-caption text-fg-3">
            媒体 MCP · 仅显示本机配置，实际权限以官网授权为准。
          </p>
        </div>
        <div className="flex items-center gap-1">
          <Button
            type="button"
            variant="quiet"
            size="icon-compact"
            aria-label="刷新媒体连接状态"
            title="刷新媒体连接状态"
            disabled={isFetching}
            onClick={() => void refetch()}
          >
            <RefreshCw
              size={14}
              aria-hidden="true"
              className={cn(isFetching && "motion-safe:animate-spin")}
            />
          </Button>
          <Button
            type="button"
            variant="neutral"
            size="compact"
            title="在官网选择密钥，连接或重新授权"
            disabled={openState === "opening"}
            onClick={() => void openKeys()}
          >
            打开 API 密钥页
            <ExternalLink size={14} data-icon="inline-end" aria-hidden="true" />
          </Button>
        </div>
      </div>
      <dl
        aria-live="polite"
        aria-busy={isFetching}
        className="divide-y divide-border border-y border-border"
      >
        {hosts.map(({ key, app }) => {
          const status = isError ? "unavailable" : data?.[key]?.status;
          const label = status ? labels[status] : undefined;
          return (
            <div
              key={key}
              className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 py-2"
            >
              <dt className="flex items-center gap-2 text-body font-medium text-fg-1">
                <AppGlyph app={app} size={16} />
                {APP_DISPLAY_NAME[app]}
              </dt>
              <dd className="text-caption text-fg-2">
                {label ?? (isPending ? "正在读取…" : labels.unavailable)}
              </dd>
            </div>
          );
        })}
      </dl>
      {openState === "error" && (
        <Alert variant="destructive">
          <AlertDescription>未能打开官网 API 密钥页，请重试。</AlertDescription>
        </Alert>
      )}
    </section>
  );
}
