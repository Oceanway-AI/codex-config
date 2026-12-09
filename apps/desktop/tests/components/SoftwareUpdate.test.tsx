import { StrictMode, useState } from "react";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { UpdateProvider } from "@/contexts/UpdateContext";
import { UpdateBanner } from "@/components/updates/UpdateBanner";
import { SoftwareUpdatePage } from "@/components/updates/SoftwareUpdatePage";
import { emitTauriEvent } from "../msw/tauriMocks";

const mocks = vi.hoisted(() => ({
  check: vi.fn(),
  install: vi.fn(),
  portable: vi.fn(),
  open: vi.fn(),
  close: vi.fn(),
}));
vi.mock("@tauri-apps/api/app", () => ({ getVersion: async () => "0.1.4" }));
vi.mock("@tauri-apps/plugin-updater", () => ({ check: mocks.check }));
vi.mock("@/lib/api", () => ({
  settingsApi: {
    installUpdateAndRestart: mocks.install,
    isPortable: mocks.portable,
    openExternal: mocks.open,
  },
}));

function Harness() {
  const [updates, setUpdates] = useState(false);
  return (
    <>
      <button onClick={() => setUpdates(!updates)}>
        {updates ? "返回首页" : "软件更新入口"}
      </button>
      {updates ? (
        <SoftwareUpdatePage />
      ) : (
        <UpdateBanner onOpenUpdates={() => setUpdates(true)} />
      )}
    </>
  );
}
function mount() {
  return render(
    <StrictMode>
      <QueryClientProvider
        client={
          new QueryClient({ defaultOptions: { queries: { retry: false } } })
        }
      >
        <UpdateProvider>
          <Harness />
        </UpdateProvider>
      </QueryClientProvider>
    </StrictMode>,
  );
}
async function startup() {
  await act(() => vi.advanceTimersByTimeAsync(1500));
}
beforeEach(() => {
  vi.useFakeTimers();
  mocks.check.mockReset().mockResolvedValue({
    currentVersion: "0.1.4",
    version: "0.1.5",
    body: "改善配置体验",
    close: mocks.close,
  });
  mocks.portable.mockReset().mockResolvedValue(false);
  mocks.install.mockReset();
  mocks.open.mockReset().mockResolvedValue(undefined);
  mocks.close.mockReset().mockResolvedValue(undefined);
});
afterEach(() => vi.useRealTimers());
const click = () => ({
  click: async (element: HTMLElement) => {
    await act(async () => {
      fireEvent.click(element);
    });
  },
});

describe("startup and home update flow", () => {
  it("checks once after startup even in StrictMode and shows a real update choice", async () => {
    mount();
    expect(mocks.check).not.toHaveBeenCalled();
    await startup();
    expect(mocks.check).toHaveBeenCalledOnce();
    expect(screen.getByText("发现新版本 v0.1.5")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "立即更新" })).toBeEnabled();
    expect(mocks.install).not.toHaveBeenCalled();
  });
  it("later hides this session's banner while update entry stays usable, then reminds on a new launch", async () => {
    const view = mount();
    await startup();
    await click().click(screen.getByRole("button", { name: "稍后" }));
    expect(screen.queryByLabelText("软件更新提醒")).not.toBeInTheDocument();
    await click().click(screen.getByRole("button", { name: "软件更新入口" }));
    expect(screen.getByRole("button", { name: "下载并安装" })).toBeEnabled();
    view.unmount();
    mount();
    await startup();
    expect(screen.getByLabelText("软件更新提醒")).toBeInTheDocument();
  });
  it("manual checking before the startup timer prevents a duplicate request", async () => {
    mount();
    await click().click(screen.getByRole("button", { name: "软件更新入口" }));
    await click().click(screen.getByRole("button", { name: "检查更新" }));
    await startup();
    expect(mocks.check).toHaveBeenCalledOnce();
  });
  it("keeps download progress across pages and requires confirmation before installing", async () => {
    let finish!: (ok: boolean) => void;
    mocks.install.mockImplementation(
      () =>
        new Promise<boolean>((resolve) => {
          finish = resolve;
        }),
    );
    mount();
    await startup();
    await click().click(screen.getByRole("button", { name: "立即更新" }));
    expect(mocks.install).not.toHaveBeenCalled();
    await click().click(
      within(screen.getByRole("dialog")).getByRole("button", {
        name: "确认更新",
      }),
    );
    expect(mocks.install).toHaveBeenCalledWith("0.1.5");
    act(() =>
      emitTauriEvent("update-download-progress", {
        downloaded: 50,
        total: 100,
      }),
    );
    expect(screen.getByText("正在下载 50%")).toBeInTheDocument();
    await click().click(screen.getByRole("button", { name: "查看详情" }));
    expect(screen.getByText("正在下载 50%")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "检查更新" })).toBeDisabled();
    await click().click(screen.getByRole("button", { name: "返回首页" }));
    act(() => emitTauriEvent("update-install-stage", "installing"));
    expect(screen.getByText("正在安装更新，请稍候…")).toBeInTheDocument();
    await act(async () => finish(true));
    expect(screen.getByText("更新已安装，正在重启应用…")).toBeInTheDocument();
    expect(mocks.install).toHaveBeenCalledOnce();
  });
  it("reports startup failure in the update page and lets the user retry", async () => {
    mocks.check.mockRejectedValueOnce(new Error("连接超时"));
    mount();
    await startup();
    expect(screen.queryByLabelText("软件更新提醒")).not.toBeInTheDocument();
    await click().click(screen.getByRole("button", { name: "软件更新入口" }));
    expect(screen.getByRole("alert")).toHaveTextContent("连接超时");
    await click().click(screen.getByRole("button", { name: "检查更新" }));
    expect(screen.getByText("发现新版本 v0.1.5")).toBeInTheDocument();
  });
  it("opens the Oceanway server for a portable update without installing", async () => {
    mocks.portable.mockResolvedValue(true);
    mount();
    await startup();
    await click().click(screen.getByRole("button", { name: "下载新版" }));
    expect(mocks.open).toHaveBeenCalledWith(
      "https://console.oceanway.tech/docs/get-started/#download",
    );
    expect(mocks.install).not.toHaveBeenCalled();
  });
  it("shows an installation failure on the home banner", async () => {
    mocks.install.mockRejectedValue(new Error("签名验证失败"));
    mount();
    await startup();
    await click().click(screen.getByRole("button", { name: "立即更新" }));
    await click().click(screen.getByRole("button", { name: "确认更新" }));
    expect(screen.getByRole("alert")).toHaveTextContent("签名验证失败");
  });
});
