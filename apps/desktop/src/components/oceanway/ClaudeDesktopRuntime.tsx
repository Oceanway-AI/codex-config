import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Button } from "@/components/ui/button";

interface RuntimeStatus {
  stage: string;
  downloaded: number;
  total: number;
  message: string;
}
export function ClaudeDesktopRuntime() {
  const [status, setStatus] = useState<RuntimeStatus>();
  const [retrying, setRetrying] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    async function refresh() {
      try {
        const next = await invoke<RuntimeStatus>("oceanway_claude_desktop_runtime_status");
        if (!stopped) { setStatus(next); setError(""); }
      } catch {
        if (!stopped) setError("无法读取启动组件状态，请重新打开此页面。");
      } finally {
        if (!stopped) timer = setTimeout(refresh, 1000);
      }
    }
    void refresh();
    return () => { stopped = true; clearTimeout(timer); };
  }, []);
  const failed = status?.stage === "failed" || status?.stage === "cancelled";
  const active = status && ["checking", "downloading", "installing"].includes(status.stage);
  if (!error && (!status || status.stage === "idle")) return null;
  const percent = status?.total ? Math.min(100, Math.round(status.downloaded * 100 / status.total)) : 0;
  return (
    <div className="m-3 rounded-panel border border-border bg-subtle p-3">
      <p role={failed || error ? "alert" : "status"} className="text-body">
        {error || status?.message}
      </p>
      {status?.stage === "downloading" && (
        <>
          <progress aria-label="启动组件下载进度" max={100} value={percent} className="mt-2 w-full" />
          <p className="text-caption text-fg-3">{percent}% · {(status.downloaded / 1048576).toFixed(1)} / {(status.total / 1048576).toFixed(1)} MB</p>
        </>
      )}
      {failed && (
        <Button className="mt-2" disabled={retrying} onClick={() => {
          setRetrying(true);
          void invoke("oceanway_prepare_claude_desktop").catch((e) => setError(String(e))).finally(() => setRetrying(false));
        }}>{retrying ? "正在准备…" : "重试准备组件"}</Button>
      )}
      {active && status.stage !== "installing" && (
        <Button variant="quiet" size="compact" onClick={() => {
          void invoke("oceanway_cancel_claude_desktop_runtime").catch((e) => setError(String(e)));
        }}>取消下载</Button>
      )}
    </div>
  );
}
