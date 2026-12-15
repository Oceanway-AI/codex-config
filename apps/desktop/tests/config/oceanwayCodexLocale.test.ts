import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { describe, expect, it, vi } from "vitest";

const script = readFileSync("src-tauri/src/oceanway_locale/cache.js", "utf8");
const layer = "72216192";
const hashed = "4269166702";
const key = "statsig.cached.evaluations.123";
const other = "statsig.cached.evaluations.456";

function desktop() {
  const values = new Map([[other, "another identity"]]);
  const storage = {
    getItem: vi.fn((name: string) => values.get(name) ?? null),
    setItem: vi.fn((name: string, text: string) => values.set(name, text)),
  };
  const state = {
    enabled: false,
    lang: "zh-CN",
    control: "新建对话",
    mounted: true,
  };
  const sdk = {
    loadingStatus: "Ready",
    getContext: () => ({ user: { userID: "one" }, stableID: "device" }),
    dataAdapter: { _getCacheKey: vi.fn(() => key) },
    getLayer: () => ({ get: () => state.enabled }),
  };
  const page = {};
  const location = { protocol: "app:", host: "-", pathname: "/index.html" };
  const run = (repair = true): string =>
    runInNewContext(script + "(" + repair + ")", {
      window: { electronBridge: {}, __STATSIG__: { firstInstance: sdk } },
      location,
      self: page,
      top: page,
      localStorage: storage,
      document: {
        documentElement: {
          get lang() {
            return state.lang;
          },
        },
        querySelectorAll: () =>
          state.mounted ? [{ getAttribute: () => state.control }] : [],
      },
    });
  const data = () => JSON.parse(JSON.parse(values.get(key)!).data);
  return { values, storage, sdk, state, location, run, data };
}

describe("Codex desktop language cache", () => {
  it("bootstraps the current identity offline and verifies the loaded UI without another write", () => {
    const { values, storage, state, run, data } = desktop();
    expect(run()).toBe("reload");
    const next = data();
    expect(next.values[next.layer_configs[layer].v].enable_i18n).toBe(true);
    expect(values.get(other)).toBe("another identity");
    expect(run()).toBe("reload");
    expect(run(false)).toBe("inactive");
    state.enabled = true;
    expect(run(false)).toBe("verified");
    expect(run()).toBe("verified");
    expect(storage.setItem).toHaveBeenCalledTimes(1);
    expect(storage.getItem.mock.calls.every(([name]) => name === key)).toBe(
      true,
    );
  });

  it("copies only the hashed layer's shared v2 value and keeps the existing wrapper", () => {
    const { values, run, data } = desktop();
    const prior = { enable_i18n: false, another: 3, locale_source: "USER" };
    values.set(
      key,
      JSON.stringify({
        extra: 1,
        stableID: "device",
        data: JSON.stringify({
          response_format: "init-v2",
          layer_configs: {
            [hashed]: { v: "0", r: "original" },
            other: { v: "0" },
          },
          values: { "0": prior },
          feature_gates: { abc: true },
        }),
      }),
    );
    expect(run()).toBe("reload");
    const next = data();
    expect(next.layer_configs[hashed]).toEqual({ v: "1", r: "original" });
    expect(next.layer_configs.other).toEqual({ v: "0" });
    expect(next.values["0"]).toEqual(prior);
    expect(next.values["1"]).toEqual({ ...prior, enable_i18n: true });
    expect(next.feature_gates).toEqual({ abc: true });
    expect(JSON.parse(values.get(key)!).extra).toBe(1);
  });

  it("keeps v1 attributes and other layers intact", () => {
    const { values, run } = desktop();
    const before = {
      layer_configs: {
        [layer]: { value: { theme: "dark" } },
        unrelated: { value: { x: 1 } },
      },
    };
    values.set(key, JSON.stringify({ data: before }));
    expect(run()).toBe("reload");
    const next = JSON.parse(values.get(key)!).data;
    expect(next.layer_configs[layer].value).toMatchObject({
      theme: "dark",
      enable_i18n: true,
    });
    expect(next.layer_configs.unrelated).toEqual(
      before.layer_configs.unrelated,
    );
  });

  it.each([
    "not json",
    "{}",
    '{"data":{"layer_configs":[]}}',
    '{"data":{"response_format":"future","layer_configs":{}}}',
    '{"stableID":"other","data":{"layer_configs":{}}}',
    '{"data":{"response_format":"init-v2","layer_configs":{"72216192":{"v":"1"}},"values":{}}}',
  ])("leaves unsupported records untouched (%s)", (old) => {
    const { values, storage, run } = desktop();
    values.set(key, old);
    expect(run()).toBe("unsupported");
    expect(storage.setItem).not.toHaveBeenCalled();
  });

  it("can seed a ready identity on a blank screen without claiming verification", () => {
    const { state, run, storage } = desktop();
    state.mounted = false;
    expect(run()).toBe("reload");
    state.enabled = true;
    expect(run(false)).toBe("unverified");
    expect(storage.setItem).toHaveBeenCalledTimes(1);
  });

  it("does not confuse translated preferences with actual translated controls", () => {
    const { state, run, storage } = desktop();
    state.enabled = true;
    state.control = "New chat";
    expect(run()).toBe("unverified");
    state.control = "启用个性化建议";
    state.lang = "en";
    expect(run(false)).toBe("unverified");
    state.lang = "zh-CN";
    expect(run(false)).toBe("verified");
    expect(storage.setItem).not.toHaveBeenCalled();
  });

  it("rejects a different page, a changing identity, concurrent writes and unavailable storage", () => {
    const { location, state, sdk, storage, run } = desktop();
    location.host = "different";
    expect(run()).toBe("unsupported");
    location.host = "-";
    sdk.loadingStatus = "Loading";
    expect(run()).toBe("pending");
    sdk.loadingStatus = "Ready";
    state.mounted = false;
    state.lang = "en";
    expect(run()).toBe("pending");
    state.mounted = true;
    sdk.dataAdapter._getCacheKey
      .mockReturnValueOnce(key)
      .mockReturnValueOnce(other);
    expect(run()).toBe("changed");
    storage.getItem.mockReturnValueOnce(null).mockReturnValueOnce("changed");
    expect(run()).toBe("changed");
    expect(storage.setItem).not.toHaveBeenCalled();
    storage.setItem.mockImplementationOnce(() => {
      throw { name: "QuotaExceededError" };
    });
    expect(run()).toBe("storage");
  });
});
