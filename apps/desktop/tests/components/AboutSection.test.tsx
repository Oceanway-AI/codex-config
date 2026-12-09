import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { AboutSection } from "@/components/settings/AboutSection";
import { UpdateProvider } from "@/contexts/UpdateContext";
import { emitTauriEvent } from "../msw/tauriMocks";

const mocks = vi.hoisted(() => ({
  check: vi.fn(),
  install: vi.fn(),
  open: vi.fn(),
  close: vi.fn(),
}));
vi.mock("@tauri-apps/api/app", () => ({ getVersion: async () => "0.1.4" }));
vi.mock("@tauri-apps/plugin-updater", () => ({ check: mocks.check }));
vi.mock("@/lib/api", () => ({
  settingsApi: {
    isPortable: async () => false,
    installUpdateAndRestart: mocks.install,
    openExternal: mocks.open,
  },
}));

function mount(isPortable = false) {
  return render(
    <UpdateProvider>
      <AboutSection isPortable={isPortable} />
    </UpdateProvider>,
  );
}

beforeEach(() => {
  mocks.check.mockReset().mockResolvedValue({
    currentVersion: "0.1.4",
    version: "0.1.5",
    body: "修复配置保存",
    close: mocks.close,
  });
  mocks.install.mockReset();
  mocks.close.mockReset().mockResolvedValue(undefined);
  mocks.open.mockReset().mockResolvedValue(undefined);
});

async function findUpdate() {
  await userEvent.click(screen.getByRole("button", { name: "检查更新" }));
  await screen.findByText("发现新版本 v0.1.5");
}

async function confirmInstall() {
  await userEvent.click(screen.getByRole("button", { name: "下载并安装" }));
  await userEvent.click(screen.getByRole("button", { name: "确认更新" }));
}

describe("Oceanway app updates (CFG-A59–62)", () => {
  it("checks manually, reports no update, and uses a bounded request", async () => {
    mocks.check.mockResolvedValue(null);
    mount();
    expect(mocks.check).not.toHaveBeenCalled();
    expect(screen.queryByText("当前已是最新版本")).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "检查更新" }));
    expect(await screen.findByText("当前已是最新版本")).toBeInTheDocument();
    expect(mocks.check).toHaveBeenCalledWith({ timeout: 30000 });
    expect(
      screen.queryByRole("button", { name: "下载并安装" }),
    ).not.toBeInTheDocument();
  });

  it("shows release notes, closes the check resource, and requires confirmation", async () => {
    mount();
    await findUpdate();
    expect(screen.getByText("修复配置保存")).toBeInTheDocument();
    expect(mocks.close).toHaveBeenCalledOnce();
    await userEvent.click(screen.getByRole("button", { name: "下载并安装" }));
    expect(screen.getByText(/请先保存正在编辑的内容/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "取消" }));
    expect(mocks.install).not.toHaveBeenCalled();
  });

  it("shows progress, prevents duplicate installs, and reports restart", async () => {
    let finish!: (value: boolean) => void;
    mocks.install.mockImplementation(
      () =>
        new Promise<boolean>((resolve) => {
          finish = resolve;
        }),
    );
    mount();
    await findUpdate();
    await confirmInstall();
    await waitFor(() => expect(mocks.install).toHaveBeenCalledWith("0.1.5"));
    expect(screen.getByRole("button", { name: "检查更新" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "正在更新" })).toBeDisabled();
    act(() =>
      emitTauriEvent("update-download-progress", {
        downloaded: 50,
        total: 100,
      }),
    );
    expect(screen.getByText("正在下载 50%")).toBeInTheDocument();
    act(() => emitTauriEvent("update-install-stage", "installing"));
    expect(screen.getByText("正在安装更新，请稍候…")).toBeInTheDocument();
    await act(async () => finish(true));
    expect(screen.getByText("更新已安装，正在重启应用…")).toBeInTheDocument();
    expect(mocks.install).toHaveBeenCalledOnce();
  });

  it("allows retry after download or signature failure", async () => {
    mocks.install
      .mockRejectedValueOnce("签名校验失败")
      .mockResolvedValue(false);
    mount();
    await findUpdate();
    await confirmInstall();
    expect(await screen.findByRole("alert")).toHaveTextContent("签名校验失败");
    expect(screen.getByRole("button", { name: "检查更新" })).toBeEnabled();
    await confirmInstall();
    expect(await screen.findByText("当前已是最新版本")).toBeInTheDocument();
    expect(mocks.install).toHaveBeenCalledTimes(2);
  });

  it("clears stale update information after a failed recheck and recovers", async () => {
    mount();
    await findUpdate();
    mocks.check.mockRejectedValueOnce("更新服务暂不可用");
    await userEvent.click(screen.getByRole("button", { name: "检查更新" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "更新服务暂不可用",
    );
    expect(
      screen.queryByRole("button", { name: "下载并安装" }),
    ).not.toBeInTheDocument();
    expect(screen.queryByText("当前已是最新版本")).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "打开下载页面" }));
    expect(mocks.open).toHaveBeenCalledWith(
      "https://console.oceanway.tech/docs/get-started/#download",
    );
    await findUpdate();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("directs portable installations to release downloads", async () => {
    mount(true);
    await findUpdate();
    expect(
      screen.getByText("便携版请下载新版本后手动更新。"),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "下载并安装" }),
    ).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "打开下载页面" }));
    expect(mocks.open).toHaveBeenCalledOnce();
    expect(mocks.install).not.toHaveBeenCalled();
  });

  it("keeps a download alive when the about page is reopened", async () => {
    let finish!: (value: boolean) => void;
    mocks.install.mockImplementation(
      () =>
        new Promise<boolean>((resolve) => {
          finish = resolve;
        }),
    );
    const view = mount();
    await findUpdate();
    await confirmInstall();
    await waitFor(() => expect(mocks.install).toHaveBeenCalledOnce());
    view.rerender(
      <UpdateProvider>
        <div>其他设置</div>
      </UpdateProvider>,
    );
    act(() =>
      emitTauriEvent("update-download-progress", { downloaded: 1048576 }),
    );
    view.rerender(
      <UpdateProvider>
        <AboutSection isPortable={false} />
      </UpdateProvider>,
    );
    expect(screen.getByText("正在下载 1.0 MB")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "正在更新" })).toBeDisabled();
    await act(async () => finish(false));
  });
});
