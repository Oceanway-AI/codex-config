import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ClaudeDesktopRuntime } from "@/components/oceanway/ClaudeDesktopRuntime";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
let status = { stage: "idle", downloaded: 0, total: 0, message: "" };
beforeEach(() => {
  vi.useFakeTimers();
  status = { stage: "idle", downloaded: 0, total: 0, message: "" };
  invoke.mockImplementation(async (command) => command.endsWith("_status") ? status : undefined);
});
afterEach(() => vi.useRealTimers());
async function refresh() { await act(async () => { await vi.advanceTimersByTimeAsync(1000); }); }

describe("Desktop startup component preparation", () => {
  it("shows real progress, cancel and ready without another installation step", async () => {
    await act(async () => { render(<ClaudeDesktopRuntime />); });
    expect(screen.queryByRole("progressbar")).toBeNull();
    status = { stage: "downloading", downloaded: 50, total: 100, message: "正在下载启动组件" };
    await refresh();
    expect(screen.getByRole("progressbar")).toHaveAttribute("value", "50");
    fireEvent.click(screen.getByRole("button", { name: "取消下载" }));
    expect(invoke).toHaveBeenCalledWith("oceanway_cancel_claude_desktop_runtime");
    status = { ...status, stage: "ready", message: "Claude Desktop 启动组件已就绪" };
    await refresh();
    expect(screen.getByRole("status")).toHaveTextContent("启动组件已就绪");
    expect(screen.queryByRole("button")).toBeNull();
  });
  it("allows retry after failure and keeps polling after remount", async () => {
    status = { stage: "failed", downloaded: 0, total: 0, message: "下载失败" };
    let view: ReturnType<typeof render>;
    await act(async () => { view = render(<ClaudeDesktopRuntime />); });
    expect(screen.getByRole("alert")).toHaveTextContent("下载失败");
    await act(async () => { fireEvent.click(screen.getByRole("button", { name: "重试准备组件" })); });
    expect(invoke).toHaveBeenCalledWith("oceanway_prepare_claude_desktop");
    view!.unmount();
    status = { stage: "downloading", downloaded: 75, total: 100, message: "继续下载" };
    await act(async () => { render(<ClaudeDesktopRuntime />); });
    expect(screen.getByRole("progressbar")).toHaveAttribute("value", "75");
  });
});
