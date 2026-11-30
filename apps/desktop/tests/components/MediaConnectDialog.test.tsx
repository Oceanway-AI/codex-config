import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { MediaConnectDialog } from "@/components/oceanway/MediaConnectDialog";
import { mediaInstalledEvent } from "@/lib/api/media-connections";

const { invoke, listen, success } = vi.hoisted(() => ({
  invoke: vi.fn(),
  listen: vi.fn(),
  success: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke, isTauri: () => true }));
vi.mock("@tauri-apps/api/event", () => ({ listen }));
vi.mock("sonner", () => ({ toast: { success } }));

const initial = { id: "request", keyId: 9, client: null, code: null };
describe("media connection approval", () => {
  it("keeps the most recent key when cold and warm reads resolve out of order", async () => {
    let notify!: () => void;
    let finishOld!: (value: typeof initial) => void;
    listen.mockImplementation(async (_event, fn) => {
      notify = fn;
      return () => {};
    });
    invoke
      .mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            finishOld = resolve;
          }),
      )
      .mockResolvedValueOnce({ ...initial, id: "latest", keyId: 17 });
    render(<MediaConnectDialog />);
    await waitFor(() => expect(finishOld).toBeTypeOf("function"));
    await act(async () => {
      notify();
    });
    expect(await screen.findByText(/API 密钥 #17/)).toBeVisible();
    await act(async () => {
      finishOld(initial);
    });
    expect(screen.queryByText(/API 密钥 #9/)).not.toBeInTheDocument();
  });
  beforeEach(() => {
    vi.resetAllMocks();
    listen.mockResolvedValue(vi.fn());
  });
  it("does not connect a host just because a link opened", async () => {
    invoke.mockImplementation(async (cmd) =>
      cmd === "oceanway_media_pending" ? initial : undefined,
    );
    render(<MediaConnectDialog />);
    const button = await screen.findByRole("button", { name: "Codex" });
    expect(button).toBeEnabled();
    expect(screen.queryByText(/单次费用上限/)).not.toBeInTheDocument();
    expect(invoke.mock.calls).toEqual([["oceanway_media_pending"]]);
    fireEvent.click(screen.getByRole("button", { name: "取消" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("oceanway_media_cancel", {
        id: "request",
      }),
    );
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
  it("shows the same challenge code and installs only the explicitly selected host", async () => {
    const refresh = vi.fn();
    window.addEventListener(mediaInstalledEvent, refresh, { once: true });
    invoke.mockImplementation(async (cmd) => {
      switch (cmd) {
        case "oceanway_media_pending":
          return initial;
        case "oceanway_media_begin":
          return { ...initial, client: "claude-code", code: "AbC_d-23" };
        case "oceanway_media_poll":
          return true;
        default:
          throw Error("unexpected command");
      }
    });
    render(<MediaConnectDialog />);
    fireEvent.click(await screen.findByRole("button", { name: "Claude Code" }));
    expect(await screen.findByText("AbC_d-23")).toBeVisible();
    expect(
      screen.getByText(/授权无固定到期日，可随时在官网 API 密钥页撤销/),
    ).toBeVisible();
    expect(invoke).toHaveBeenCalledWith("oceanway_media_begin", {
      id: "request",
      client: "claude-code",
    });
    expect(refresh).not.toHaveBeenCalled();
    await waitFor(() =>
      expect(success).toHaveBeenCalledWith(
        expect.stringContaining("Claude Code"),
      ),
    );
    expect(refresh).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});
