import { Download } from "lucide-react";
import { Button } from "@/components/ui/button";
import { useUpdate } from "@/contexts/UpdateContext";
import { UpdateInstallButton, UpdateProgress } from "./UpdateControls";

export function UpdateBanner({ onOpenUpdates }: { onOpenUpdates: () => void }) {
  const {
    hasUpdate,
    updateInfo,
    isDismissed,
    dismissUpdate,
    installState,
    isPortable,
    error,
  } = useUpdate();
  const busy = installState !== "idle";
  if (!hasUpdate || !updateInfo || (isDismissed && !busy)) return null;
  return (
    <section
      aria-label="软件更新提醒"
      className="shrink-0 border-b border-action/20 bg-action/10 px-6 py-3"
    >
      <div className="flex flex-wrap items-center gap-3">
        <Download className="size-5 shrink-0 text-action" aria-hidden="true" />
        <div className="min-w-0 flex-1">
          <p className="text-strong font-medium text-fg-1">
            发现新版本 v{updateInfo.availableVersion}
          </p>
          <p className="line-clamp-1 text-caption text-fg-2">
            {updateInfo.notes || "更新完成后自动重启 Oceanway Config。"}
          </p>
        </div>
        <Button variant="ghost" size="compact" onClick={onOpenUpdates}>
          查看详情
        </Button>
        {!busy && (
          <Button variant="neutral" size="compact" onClick={dismissUpdate}>
            稍后
          </Button>
        )}
        <UpdateInstallButton label="立即更新" isPortable={isPortable} />
      </div>
      {busy && (
        <div className="mt-2">
          <UpdateProgress />
        </div>
      )}
      {error && (
        <p role="alert" className="mt-2 text-body text-destructive">
          {error} 请查看详情后重试。
        </p>
      )}
    </section>
  );
}
