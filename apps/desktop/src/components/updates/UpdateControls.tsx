import { useState } from "react";
import { Download, Loader2, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { useUpdate } from "@/contexts/UpdateContext";
import { settingsApi } from "@/lib/api";
import { OCEANWAY_DOWNLOAD_PAGE } from "@/config/oceanway";
import { toast } from "@/lib/toast";

export async function openUpdateDownloadPage() {
  try {
    await settingsApi.openExternal(OCEANWAY_DOWNLOAD_PAGE);
  } catch {
    toast.error("下载页面未能打开，请稍后重试。");
  }
}

export function UpdateInstallButton({
  label = "下载并安装",
  isPortable,
}: {
  label?: string;
  isPortable: boolean | null;
}) {
  const { hasUpdate, updateInfo, isChecking, installState, installUpdate } =
    useUpdate();
  const [confirm, setConfirm] = useState(false);
  const busy = installState !== "idle";
  if (!hasUpdate || !updateInfo) return null;
  return (
    <>
      <Button
        size="compact"
        disabled={busy || isChecking || isPortable === null}
        onClick={() =>
          isPortable ? void openUpdateDownloadPage() : setConfirm(true)
        }
      >
        {busy ? (
          <Loader2 className="size-3.5 animate-spin" />
        ) : (
          <Download className="size-3.5" />
        )}
        {busy ? "正在更新" : isPortable ? "下载新版" : label}
      </Button>
      <Dialog open={confirm} onOpenChange={setConfirm}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>
              安装 v{updateInfo.availableVersion} 并重启
            </DialogTitle>
            <DialogDescription>
              安装完成后 Oceanway Config 将重启。请先保存正在编辑的内容。
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="neutral" onClick={() => setConfirm(false)}>
              取消
            </Button>
            <Button
              disabled={busy || isChecking || !hasUpdate}
              onClick={() => {
                setConfirm(false);
                void installUpdate();
              }}
            >
              确认更新
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}

export function UpdateProgress() {
  const { installState, downloadProgress } = useUpdate();
  if (installState === "idle") return null;
  const percent = downloadProgress.total
    ? Math.min(
        100,
        Math.round(
          (downloadProgress.downloaded / downloadProgress.total) * 100,
        ),
      )
    : undefined;
  return (
    <div role="status" aria-live="polite" className="space-y-2 text-body">
      {installState === "downloading" && (
        <>
          <p>
            正在下载{" "}
            {percent === undefined
              ? `${(downloadProgress.downloaded / 1024 / 1024).toFixed(1)} MB`
              : `${percent}%`}
          </p>
          <progress
            aria-label="更新下载进度"
            max={100}
            value={percent}
            className="h-2 w-full accent-action"
          />
        </>
      )}
      {installState === "installing" && <p>正在安装更新，请稍候…</p>}
      {installState === "restarting" && <p>更新已安装，正在重启应用…</p>}
    </div>
  );
}

export function UpdatePanel({ isPortable }: { isPortable: boolean | null }) {
  const {
    hasUpdate,
    updateInfo,
    isChecking,
    hasChecked,
    error,
    checkUpdate,
    installState,
  } = useUpdate();
  return (
    <div className="flex flex-col gap-3 px-5 py-4">
      <div className="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          variant="neutral"
          size="compact"
          disabled={isChecking || installState !== "idle"}
          onClick={() => void checkUpdate().catch(() => {})}
        >
          {isChecking ? (
            <Loader2 className="size-3.5 animate-spin" />
          ) : (
            <RefreshCw className="size-3.5" />
          )}
          {isChecking ? "正在检查更新" : "检查更新"}
        </Button>
        <UpdateInstallButton isPortable={isPortable} />
        {(isPortable || error) && (
          <Button
            variant="neutral"
            size="compact"
            onClick={() => void openUpdateDownloadPage()}
          >
            打开下载页面
          </Button>
        )}
      </div>
      <div role="status" aria-live="polite" className="text-body text-fg-2">
        {isChecking
          ? "正在连接更新服务…"
          : hasUpdate && updateInfo
            ? `发现新版本 v${updateInfo.availableVersion}`
            : hasChecked && !error
              ? "当前已是最新版本"
              : "打开软件时会自动检查更新。"}
      </div>
      <UpdateProgress />
      {isPortable && (
        <p className="text-caption text-fg-2">便携版请下载新版本后手动更新。</p>
      )}
      {error && (
        <p role="alert" className="text-body text-destructive">
          更新失败。{error} 可重新检查更新或打开下载页面。
        </p>
      )}
      {hasUpdate && updateInfo?.notes && (
        <div className="whitespace-pre-wrap break-words text-body text-fg-2">
          {updateInfo.notes}
        </div>
      )}
    </div>
  );
}
