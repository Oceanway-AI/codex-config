import React, {
  createContext,
  useContext,
  useState,
  useEffect,
  useCallback,
  useRef,
} from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { settingsApi } from "@/lib/api";
import type { UpdateInfo } from "../lib/updater";
import { checkForUpdate } from "../lib/updater";
import { extractErrorMessage } from "../utils/errorUtils";

type InstallState = "idle" | "downloading" | "installing" | "restarting";
interface DownloadProgress {
  downloaded: number;
  total?: number;
}

interface UpdateContextValue {
  hasChecked: boolean;
  installState: InstallState;
  downloadProgress: DownloadProgress;
  installUpdate: () => Promise<void>;
  // 更新状态
  hasUpdate: boolean;
  updateInfo: UpdateInfo | null;
  isChecking: boolean;
  error: string | null;
  isPortable: boolean | null;

  // 提示状态
  isDismissed: boolean;
  dismissUpdate: () => void;

  // 操作方法
  checkUpdate: () => Promise<boolean>;
  resetDismiss: () => void;
}

const UpdateContext = createContext<UpdateContextValue | undefined>(undefined);

export function UpdateProvider({ children }: { children: React.ReactNode }) {
  const [hasChecked, setHasChecked] = useState(false);
  const [installState, setInstallState] = useState<InstallState>("idle");
  const [downloadProgress, setDownloadProgress] = useState<DownloadProgress>({
    downloaded: 0,
  });
  const [hasUpdate, setHasUpdate] = useState(false);
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [isChecking, setIsChecking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [dismissedVersion, setDismissedVersion] = useState<string | null>(null);
  const [isPortable, setIsPortable] = useState<boolean | null>(null);
  const isDismissed = dismissedVersion === updateInfo?.availableVersion;
  const hasAttemptedRef = useRef(false);

  const operationRef = useRef(false);

  const checkUpdate = useCallback(async () => {
    if (operationRef.current) return false;
    hasAttemptedRef.current = true;
    operationRef.current = true;
    setIsChecking(true);
    setHasChecked(false);
    setError(null);

    try {
      setIsPortable(await settingsApi.isPortable());
      const result = await checkForUpdate({ timeout: 30000 });

      setHasChecked(true);
      if (result.status === "available") {
        setHasUpdate(true);
        setUpdateInfo(result.info);

        return true; // 有更新
      } else {
        setHasUpdate(false);
        setUpdateInfo(null);
        setDismissedVersion(null);
        return false; // 已是最新
      }
    } catch (err) {
      console.error("检查更新失败:", err);
      setError(extractErrorMessage(err) || "检查更新失败");
      setHasUpdate(false);
      setUpdateInfo(null);
      throw err; // 抛出错误让调用方处理
    } finally {
      setIsChecking(false);
      operationRef.current = false;
    }
  }, []);

  useEffect(() => {
    const timer = window.setTimeout(() => {
      if (!hasAttemptedRef.current) void checkUpdate().catch(() => {});
    }, 1500);
    return () => window.clearTimeout(timer);
  }, [checkUpdate]);

  const dismissUpdate = useCallback(() => {
    setDismissedVersion(updateInfo?.availableVersion ?? null);
  }, [updateInfo?.availableVersion]);

  const resetDismiss = useCallback(() => {
    setDismissedVersion(null);
  }, []);

  const installUpdate = useCallback(async () => {
    if (operationRef.current || !updateInfo) return;
    operationRef.current = true;
    setError(null);
    setInstallState("downloading");
    setDownloadProgress({ downloaded: 0 });
    const unlisten: UnlistenFn[] = [];
    try {
      unlisten.push(
        await listen<DownloadProgress>("update-download-progress", (event) => {
          setDownloadProgress(event.payload);
        }),
      );
      unlisten.push(
        await listen<"installing" | "restarting">(
          "update-install-stage",
          (event) => {
            setInstallState(event.payload);
          },
        ),
      );
      const installed = await settingsApi.installUpdateAndRestart(
        updateInfo.availableVersion,
      );
      if (installed) {
        setInstallState("restarting");
      } else {
        setInstallState("idle");
        setUpdateInfo(null);
        setHasUpdate(false);
        setHasChecked(true);
      }
    } catch (err) {
      setError(extractErrorMessage(err) || "安装更新失败，请重试。");
      setInstallState("idle");
    } finally {
      unlisten.forEach((stop) => stop());
      operationRef.current = false;
    }
  }, [updateInfo]);

  const value: UpdateContextValue = {
    hasChecked,
    installState,
    downloadProgress,
    installUpdate,
    hasUpdate,
    updateInfo,
    isChecking,
    error,
    isPortable,
    isDismissed,
    dismissUpdate,
    checkUpdate,
    resetDismiss,
  };

  return (
    <UpdateContext.Provider value={value}>{children}</UpdateContext.Provider>
  );
}

export function useUpdate() {
  const context = useContext(UpdateContext);
  if (!context) {
    throw new Error("useUpdate must be used within UpdateProvider");
  }
  return context;
}
