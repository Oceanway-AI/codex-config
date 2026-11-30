import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ExternalLink, Terminal } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import {
  mediaInstalledEvent,
  type MediaHost,
  type MediaPairingRequest,
} from "@/lib/api/media-connections";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";

const PreviewConsent = import.meta.env.DEV
  ? lazy(() => import("@/test-fixtures/MediaConsentPreview"))
  : null;
const hostName = (host: MediaHost) =>
  host === "codex" ? "Codex" : "Claude Code";
const message = (error: unknown) =>
  typeof error === "string" ? error : "连接失败，请从 API 密钥页重新配置。";

export function MediaConnectDialog() {
  const fixture =
    import.meta.env.DEV &&
    !isTauri() &&
    window.location.pathname === "/fixture.html";
  const [request, setRequest] = useState<MediaPairingRequest | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const active = useRef<string | null>(null);
  const generation = useRef(0);

  useEffect(() => {
    if (!isTauri() && !fixture) return;
    let mounted = true;
    let unlisten: (() => void) | undefined;
    async function load() {
      const generationAtRead = ++generation.current;
      const next = await invoke<MediaPairingRequest | null>(
        "oceanway_media_pending",
      );
      if (!mounted || generationAtRead !== generation.current) return;
      if ((next?.id ?? null) !== active.current) {
        setError("");
        setBusy(false);
      }
      active.current = next?.id ?? null;
      setRequest(next);
    }
    // Subscribe first, then recover a link received before this window mounted.
    void listen("oceanway-media-connect", () => {
      void load().catch(() => {});
    })
      .then((stop) => {
        if (mounted) {
          unlisten = stop;
          return load();
        }
        stop();
      })
      .catch(() => {});
    return () => {
      mounted = false;
      unlisten?.();
    };
  }, [fixture]);

  const id = request?.id;
  const client = request?.client;
  useEffect(() => {
    if (!id || !client || error) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      try {
        const ready = await invoke<boolean>("oceanway_media_poll", { id });
        if (stopped || active.current !== id) return;
        if (ready) {
          ++generation.current;
          active.current = null;
          setRequest(null);
          window.dispatchEvent(new Event(mediaInstalledEvent));
          toast.success(`已为 ${hostName(client!)} 配置 Oceanway 媒体 MCP`);
        } else {
          timer = setTimeout(poll, 2500);
        }
      } catch (e) {
        if (!stopped && active.current === id) setError(message(e));
      }
    }
    timer = setTimeout(poll, 300);
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [id, client, error]);

  async function begin(host: MediaHost) {
    if (!request || busy) return;
    ++generation.current;
    const id = request.id;
    setBusy(true);
    setError("");
    try {
      const next = await invoke<MediaPairingRequest>("oceanway_media_begin", {
        id,
        client: host,
      });
      if (active.current === id) setRequest(next);
    } catch (e) {
      if (active.current === id) setError(message(e));
    } finally {
      if (active.current === id) setBusy(false);
    }
  }
  function cancel() {
    if (!request) return;
    ++generation.current;
    active.current = null;
    setBusy(false);
    setError("");
    void invoke("oceanway_media_cancel", { id: request.id }).catch(() => {});
    setRequest(null);
  }
  if (!request) return null;
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) cancel();
      }}
    >
      <DialogContent className="w-[calc(100%-2rem)] max-w-sm overflow-y-auto">
        <DialogHeader>
          <DialogTitle>连接 Oceanway 媒体 MCP</DialogTitle>
          <DialogDescription>
            {request.client
              ? `${hostName(request.client)} · 请核对校验码。授权无固定到期日，可随时在官网 API 密钥页撤销。账号和密钥须保持有效。`
              : `API 密钥 #${request.keyId} · 选择要连接的应用。在官网选择只读访问或允许付费生成，图片和视频按实际用量计费。`}
          </DialogDescription>
        </DialogHeader>
        {request.code && (
          <output
            className="mx-6 mb-2 font-mono text-title font-semibold text-fg-1"
            aria-label="校验码"
          >
            {request.code}
          </output>
        )}
        {fixture && PreviewConsent && request.code && !error && (
          <Suspense fallback={null}>
            <PreviewConsent
              key={request.id}
              id={request.id}
              code={request.code}
            />
          </Suspense>
        )}
        {error && (
          <p className="px-6 text-sm text-destructive" role="alert">
            {error}
          </p>
        )}
        <DialogFooter className="flex-wrap">
          <Button variant="ghost" onClick={cancel}>
            取消
          </Button>
          {request.client && !fixture && (
            <Button
              variant="outline"
              disabled={busy || !!error}
              onClick={() => void begin(request.client!)}
            >
              <ExternalLink data-icon="inline-start" />
              重新打开官网
            </Button>
          )}
          {!request.client &&
            (["codex", "claude-code"] as const).map((host) => (
              <Button
                key={host}
                variant="outline"
                disabled={busy}
                onClick={() => void begin(host)}
              >
                <Terminal data-icon="inline-start" />
                {hostName(host)}
              </Button>
            ))}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
