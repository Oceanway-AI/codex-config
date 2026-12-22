import { StrictMode } from "react";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { UpdateProvider } from "@/contexts/UpdateContext";
import { SoftwareUpdatePage } from "@/components/updates/SoftwareUpdatePage";
import { StartupUpdateDialog } from "@/components/updates/StartupUpdateDialog";
import { emitTauriEvent } from "../msw/tauriMocks";

const mocks = vi.hoisted(() => ({
  check: vi.fn(),
  install: vi.fn(),
  portable: vi.fn(),
  open: vi.fn(),
  close: vi.fn(),
}));
vi.mock("@tauri-apps/api/app", () => ({ getVersion: async () => "0.1.7" }));
vi.mock("@tauri-apps/plugin-updater", () => ({ check: mocks.check }));
vi.mock("@/lib/api", () => ({
  settingsApi: {
    installUpdateAndRestart: mocks.install,
    isPortable: mocks.portable,
    openExternal: mocks.open,
  },
}));

function mount() {
  return render(
    <StrictMode>
      <QueryClientProvider
        client={
          new QueryClient({ defaultOptions: { queries: { retry: false } } })
        }
      >
        <UpdateProvider>
          <SoftwareUpdatePage />
          <StartupUpdateDialog />
        </UpdateProvider>
      </QueryClientProvider>
    </StrictMode>,
  );
}
async function startup() {
  await act(() => vi.advanceTimersByTimeAsync(1500));
}
function button(name: string) {
  return screen.getByRole("button", { name });
}
async function click(name: string) {
  await act(async () => {
    fireEvent.click(button(name));
  });
}
beforeEach(() => {
  vi.useFakeTimers();
  mocks.check.mockReset().mockResolvedValue({
    currentVersion: "0.1.7",
    version: "0.1.8",
    body: "改善配置体验",
    close: mocks.close,
  });
  mocks.portable.mockReset().mockResolvedValue(false);
  mocks.install.mockReset();
  mocks.open.mockReset().mockResolvedValue(undefined);
  mocks.close.mockReset().mockResolvedValue(undefined);
});
afterEach(() => {
  vi.useRealTimers();
});

describe("Config startup updates", () => {
  it("checks once in StrictMode, closes the check resource and waits for consent", async () => {
    mount();
    expect(mocks.check).not.toHaveBeenCalled();
    await startup();
    expect(mocks.check).toHaveBeenCalledOnce();
    expect(mocks.check).toHaveBeenCalledWith({ timeout: 30000 });
    expect(mocks.close).toHaveBeenCalledOnce();
    const dialog = screen.getByRole("dialog", { name: "发现新版本 v0.1.8" });
    expect(dialog).toHaveTextContent("当前为 Oceanway Config v0.1.7");
    expect(dialog).toHaveTextContent("改善配置体验");
    expect(dialog).toHaveTextContent("自动下载、安装并重启");
    expect(button("稍后再说")).toHaveFocus();
    expect(button("立即更新")).toBeEnabled();
    expect(mocks.install).not.toHaveBeenCalled();
  });
  it("cancels pending checks on unmount and stays quiet when current", async () => {
    mount().unmount();
    await startup();
    expect(mocks.check).not.toHaveBeenCalled();
    mocks.check.mockResolvedValueOnce(null);
    mount();
    await startup();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByText("当前已是最新版本")).toBeInTheDocument();
    expect(mocks.install).not.toHaveBeenCalled();
  });
  it("postpones only for this launch, retaining manual access and allowing Escape", async () => {
    const first = mount();
    await startup();
    await click("稍后再说");
    await act(() => vi.advanceTimersByTimeAsync(60000));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(button("下载并安装")).toBeEnabled();
    expect(mocks.check).toHaveBeenCalledOnce();
    first.unmount();
    mount();
    await startup();
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(mocks.install).not.toHaveBeenCalled();
  });
  it("does not duplicate an early manual check or bypass manual confirmation", async () => {
    mount();
    await click("检查更新");
    await startup();
    expect(mocks.check).toHaveBeenCalledOnce();
    expect(screen.queryByRole("dialog")).toBeNull();
    await click("下载并安装");
    expect(mocks.install).not.toHaveBeenCalled();
    await click("取消");
    expect(mocks.install).not.toHaveBeenCalled();
  });
  it("allows a manual retry after a silent offline startup", async () => {
    mocks.check.mockRejectedValueOnce(new Error("连接超时"));
    mount();
    await startup();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByRole("alert")).toHaveTextContent("连接超时");
    await click("检查更新");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(button("下载并安装")).toBeEnabled();
    expect(screen.queryByRole("alert")).toBeNull();
  });
  it("starts once with the displayed version and keeps progress when hidden", async () => {
    let finish!: (installed: boolean) => void;
    mocks.install.mockImplementation(
      () =>
        new Promise<boolean>((resolve) => {
          finish = resolve;
        }),
    );
    mount();
    await startup();
    const now = button("立即更新");
    await act(async () => {
      fireEvent.click(now);
      fireEvent.click(now);
    });
    expect(mocks.install).toHaveBeenCalledWith("0.1.8");
    const dialog = within(screen.getByRole("dialog"));
    act(() =>
      emitTauriEvent("update-download-progress", { downloaded: 1048576 }),
    );
    expect(dialog.getByRole("status")).toHaveTextContent("正在下载 1.0 MB");
    act(() =>
      emitTauriEvent("update-download-progress", {
        downloaded: 50,
        total: 100,
      }),
    );
    expect(dialog.getByRole("progressbar")).toHaveAttribute("value", "50");
    await click("隐藏进度");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByText("正在下载 50%")).toBeInTheDocument();
    expect(button("检查更新")).toBeDisabled();
    expect(button("正在更新")).toBeDisabled();
    act(() => emitTauriEvent("update-install-stage", "installing"));
    expect(screen.getByText("正在安装更新，请稍候…")).toBeInTheDocument();
    await act(async () => finish(true));
    expect(screen.getByText("更新已安装，正在重启应用…")).toBeInTheDocument();
    expect(mocks.install).toHaveBeenCalledOnce();
  });
  it("shows a failed install, waits for a new click to retry and handles a withdrawn release", async () => {
    mocks.install
      .mockRejectedValueOnce(new Error("签名验证失败"))
      .mockResolvedValueOnce(false);
    mount();
    await startup();
    await click("立即更新");
    const dialog = within(screen.getByRole("dialog"));
    expect(dialog.getByRole("alert")).toHaveTextContent("签名验证失败");
    expect(mocks.install).toHaveBeenCalledOnce();
    await click("重试更新");
    expect(mocks.install).toHaveBeenCalledTimes(2);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByText("当前已是最新版本")).toBeInTheDocument();
    expect(screen.queryByText(/正在重启/)).toBeNull();
  });
  it("only opens the official download page on portable builds", async () => {
    mocks.portable.mockResolvedValue(true);
    mount();
    await startup();
    expect(screen.queryByRole("button", { name: "立即更新" })).toBeNull();
    await click("打开下载页面");
    expect(mocks.open).toHaveBeenCalledWith(
      "https://download.oceanway.tech/index.html",
    );
    expect(mocks.install).not.toHaveBeenCalled();
  });
});
