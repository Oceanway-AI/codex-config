import { Download, RefreshCw } from "lucide-react";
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
import { openUpdateDownloadPage, UpdateProgress } from "./UpdateControls";

export function StartupUpdateDialog() {
  const {
    updateInfo,
    showStartupPrompt,
    dismissStartupPrompt,
    isPortable,
    installUpdate,
    installState,
    error,
  } = useUpdate();
  if (!showStartupPrompt || !updateInfo) return null;

  const busy = installState !== "idle";
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) dismissStartupPrompt();
      }}
    >
      <DialogContent className="max-w-md" zIndex="alert">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <RefreshCw className="size-4" aria-hidden />
            发现新版本 v{updateInfo.availableVersion}
          </DialogTitle>
          <DialogDescription>
            当前为 Oceanway Config v{updateInfo.currentVersion}
          </DialogDescription>
        </DialogHeader>
        <div className="min-h-0 space-y-3 overflow-auto px-6 py-2 text-body">
          {updateInfo.notes && (
            <div className="whitespace-pre-wrap break-words rounded-lg bg-app p-3 leading-relaxed">
              {updateInfo.notes}
            </div>
          )}
          {busy ? (
            <UpdateProgress />
          ) : (
            <p className="text-fg-2">
              {isPortable
                ? "便携版请下载新版本后手动更新。"
                : "请先保存正在编辑的内容。点击立即更新后，将自动下载、安装并重启 Oceanway Config。"}
            </p>
          )}
          {error && (
            <p role="alert" className="break-words text-destructive">
              更新失败。{error}
            </p>
          )}
        </div>
        <DialogFooter>
          <Button variant="neutral" onClick={dismissStartupPrompt}>
            {busy ? "隐藏进度" : "稍后再说"}
          </Button>
          {!busy && (
            <Button
              disabled={isPortable === null}
              onClick={() => {
                if (isPortable) void openUpdateDownloadPage();
                else void installUpdate();
              }}
            >
              <Download className="size-3.5" aria-hidden />
              {isPortable ? "打开下载页面" : error ? "重试更新" : "立即更新"}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
