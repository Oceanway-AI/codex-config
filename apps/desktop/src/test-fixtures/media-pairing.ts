import type {
  MediaConnectionsState,
  MediaHost,
  MediaPairingRequest,
} from "@/lib/api/media-connections";

// An in-memory stand-in for native IPC and the paired website. No credentials or storage.
export function createPreviewPairing() {
  const connections: MediaConnectionsState = {
    codex: { status: "notConfigured", grantStored: false },
    claudeCode: { status: "notConfigured", grantStored: false },
  };
  let pending: MediaPairingRequest | null = null;
  let approved: "read" | "generate" | null = null;
  function current(id: string) {
    if (!pending || id !== pending.id) throw new Error("示例连接已取消。");
    return pending;
  }
  return {
    connections: (): MediaConnectionsState => structuredClone(connections),
    pending: () => (pending ? { ...pending } : null),
    open() {
      approved = null;
      pending = {
        id: crypto.randomUUID(),
        keyId: 17,
        client: null,
        code: null,
      };
    },
    begin(id: string, host: MediaHost) {
      const request = current(id);
      if (
        (host !== "codex" && host !== "claude-code") ||
        (request.client && request.client !== host)
      ) {
        throw new Error("请重新选择示例连接。");
      }
      request.client = host;
      request.code ??= crypto.randomUUID().slice(0, 8).toUpperCase();
      return { ...request };
    },
    confirm(id: string, code: string, paid: boolean) {
      const request = current(id);
      if (!request.client || !request.code || request.code !== code) {
        throw new Error("示例校验码不匹配。");
      }
      approved = paid ? "generate" : "read";
    },
    poll(id: string) {
      const request = current(id);
      if (!request.client || !approved) return false;
      connections[request.client === "codex" ? "codex" : "claudeCode"] = {
        status:
          approved === "generate" ? "managedGeneration" : "managedReadOnly",
        grantStored: true,
      };
      pending = null;
      approved = null;
      return true;
    },
    cancel(id: string) {
      if (pending?.id === id) {
        approved = null;
        pending = null;
      }
    },
  };
}

export const previewPairing = createPreviewPairing();
