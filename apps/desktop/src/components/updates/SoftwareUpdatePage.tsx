import { useQuery } from "@tanstack/react-query";
import { getVersion } from "@tauri-apps/api/app";
import { RefreshCw } from "lucide-react";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import { useUpdate } from "@/contexts/UpdateContext";
import { UpdatePanel } from "./UpdateControls";

export function SoftwareUpdatePage() {
  const { isPortable } = useUpdate();
  const { data: version } = useQuery({
    queryKey: ["app-version"],
    queryFn: getVersion,
    staleTime: Infinity,
  });
  return (
    <>
      <AppPageHeader title="软件更新" icon={<RefreshCw className="size-5" />} />
      <div
        id="main-content"
        className="min-h-0 flex-1 overflow-y-auto scroll-stable px-6 py-5"
      >
        <section className="mx-auto max-w-3xl divide-y divide-border overflow-hidden rounded-panel border border-border bg-surface">
          <div className="space-y-1 px-5 py-4">
            <h2 className="text-title text-fg-1">
              Oceanway Config{" "}
              {version && (
                <span className="text-body text-fg-2">v{version}</span>
              )}
            </h2>
            <p className="text-body text-fg-2">
              从 Oceanway 下载新版，更新完成后自动重启。
            </p>
          </div>
          <UpdatePanel isPortable={isPortable} />
        </section>
      </div>
    </>
  );
}
