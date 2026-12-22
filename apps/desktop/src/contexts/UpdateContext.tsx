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
  showStartupPrompt: boolean;
  dismissStartupPrompt: () => void;
  checkUpdate: () => Promise<boolean>;
}

const UpdateContext = createContext<UpdateContextValue | undefined>(undefined);

export function UpdateProvider({ children }: { children: React.ReactNode }) {
  const [hasChecked, setHasChecked] = useState(false);
  const [installState, setInstallState] = useState<InstallState>("idle");
  const [downloadProgress, setDownloadProgress] = useState<DownloadProgress>({
    downloaded: 0,
  });
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [isChecking, setIsChecking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [isPortable, setIsPortable] = useState<boolean | null>(null);
  const [showStartupPrompt, setShowStartupPrompt] = useState(false);
  const attempted = useRef(false);
  const operationRef = useRef(false);

  const checkUpdate = useCallback(
    async (source: "manual" | "startup" = "manual") => {
      if (operationRef.current) return false;
      attempted.current = true;
      operationRef.current = true;
      setIsChecking(true);
      setHasChecked(false);
      setError(null);
      setShowStartupPrompt(false);

      try {
        const result = await checkForUpdate({ timeout: 30000 });
        if (result.status === "available") {
          setIsPortable(await settingsApi.isPortable());
          setUpdateInfo(result.info);
          setShowStartupPrompt(source === "startup");
        } else {
          setUpdateInfo(null);
        }
        setHasChecked(true);
        return result.status === "available";
      } catch (err) {
        setError(extractErrorMessage(err) || "检查更新失败");
        setUpdateInfo(null);
        return false;
      } finally {
        setIsChecking(false);
        operationRef.current = false;
      }
    },
    [],
  );

  useEffect(() => {
    // A manual check during startup replaces the scheduled check, including on failure.
    const timer = window.setTimeout(() => {
      if (!attempted.current) void checkUpdate("startup");
    }, 1500);
    return () => window.clearTimeout(timer);
  }, [checkUpdate]);

  const installUpdate = useCallback(async () => {
    if (
      operationRef.current ||
      !updateInfo ||
      isPortable !== false ||
      installState !== "idle"
    )
      return;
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
        setShowStartupPrompt(false);
        setHasChecked(true);
      }
    } catch (err) {
      setError(extractErrorMessage(err) || "安装更新失败，请重试。");
      setInstallState("idle");
    } finally {
      unlisten.forEach((stop) => stop());
      operationRef.current = false;
    }
  }, [updateInfo, isPortable, installState]);

  const value: UpdateContextValue = {
    hasChecked,
    installState,
    downloadProgress,
    installUpdate,
    hasUpdate: updateInfo !== null,
    updateInfo,
    isChecking,
    error,
    isPortable,
    showStartupPrompt,
    dismissStartupPrompt: () => setShowStartupPrompt(false),
    checkUpdate,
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
