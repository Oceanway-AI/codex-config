// Executed only in the temporary Codex desktop page. No user data leaves the page.
// The second pass after a reload is strictly read-only.
((repair) => {
  if (location.protocol !== "app:" || location.host !== "-" ||
      location.pathname !== "/index.html" || self !== top) {
    return "unsupported";
  }
  const layer = "72216192";
  const hashedLayer = "4269166702";
  const object = (value) => value && typeof value === "object" && !Array.isArray(value);
  const client = () => window.__STATSIG__?.firstInstance ?? window.__STATSIG__?.instance?.();
  const controls = () => document.querySelectorAll(
    'button[aria-label], button[title], [role="button"][aria-label]');
  const translated = new Set([
    "新聊天", "新建聊天", "新建对话", "新对话", "打开设置", "切换侧边栏",
    "打开侧边栏", "隐藏侧边栏", "启用个性化建议", "关于个性化建议",
    "打开个人资料菜单", "聊天侧边栏选项", "显示标签页", "添加文件等内容",
  ]);
  const chineseLocale = () => /^zh-(CN|Hans)(-|$)/i.test(document.documentElement.lang);
  const chinese = () => {
    if (!chineseLocale()) return false;
    // Check known UI labels without reading visible text, chat titles or messages.
    return Array.from(controls()).some((control) =>
      ["aria-label", "title"].some((attr) => translated.has(control.getAttribute(attr))));
  };
  try {
    // A fresh account sometimes has no controls until onboarding is complete.
    // The loaded locale can allow a repair, but only a translated control proves it worked.
    if (!window.electronBridge || client()?.loadingStatus !== "Ready" ||
        (!chineseLocale() && !controls().length)) return "pending";
    const sdk = client();
    const enabled = sdk.getLayer(layer, {disableExposureLog: true})?.get("enable_i18n", false);
    if (!repair || enabled === true) {
      if (!enabled) return "inactive";
      return chinese() ? "verified" : "unverified";
    }

    const context = sdk.getContext();
    if (!object(context.user)) return "unsupported";
    const key = sdk.dataAdapter._getCacheKey(context.user);
    if (typeof key !== "string" || !/^statsig\.cached\.evaluations\.[a-zA-Z0-9_-]+$/.test(key))
      return "unsupported";
    const previous = localStorage.getItem(key);
    const wrapper = previous === null
      ? {source: "Bootstrap", stableID: context.stableID ?? null, fullUserHash: null}
      : JSON.parse(previous);
    if (!object(wrapper) || (wrapper.stableID && wrapper.stableID !== context.stableID)) return "unsupported";
    let data;
    if (previous !== null) {
      data = typeof wrapper.data === "string" ? JSON.parse(wrapper.data) : wrapper.data;
    } else if (context.values?.has_updates === true) {
      data = JSON.parse(JSON.stringify(context.values));
    } else {
      data = {response_format: "init-v2", time: Date.now(), feature_gates: {},
        dynamic_configs: {}, layer_configs: {}, values: {}, param_stores: {}, sdk_flags: {}, exposures: {}};
    }
    if (!object(data) || !object(data.layer_configs) ||
        ![undefined, "init-v1", "init-v2"].includes(data.response_format)) return "unsupported";
    const layers = data.layer_configs;
    const id = Object.hasOwn(layers, layer) || !Object.hasOwn(layers, hashedLayer) ? layer : hashedLayer;
    const entry = layers[id];
    if (entry !== undefined && !object(entry)) return "unsupported";
    if (data.response_format === "init-v2") {
      if (!object(data.values)) return "unsupported";
      const prior = entry === undefined ? {} : data.values[entry.v];
      if (!object(prior)) return "unsupported";
      if (prior.enable_i18n === true) return "reload";
      // Several evaluations can reference the same value. Copy on write.
      let index = 0;
      while (Object.hasOwn(data.values, index)) index++;
      data.values[index] = {locale_source: "SYSTEM", ...prior, enable_i18n: true};
      layers[id] = {...(entry ?? {r: "local-i18n", s: []}), v: String(index)};
    } else {
      if (data.values || (entry && !object(entry.value))) return "unsupported";
      if (entry?.value.enable_i18n === true) return "reload";
      layers[id] = {...(entry ?? {name: layer, rule_id: "local-i18n", secondary_exposures: []}),
        value: {locale_source: "SYSTEM", ...entry?.value, enable_i18n: true}};
    }
    data.has_updates = true;
    wrapper.source ??= "Bootstrap";
    wrapper.receivedAt = Date.now();
    wrapper.data = previous === null || typeof wrapper.data === "string" ? JSON.stringify(data) : data;
    const next = JSON.stringify(wrapper);
    if (client() !== sdk || sdk.loadingStatus !== "Ready" ||
        sdk.dataAdapter._getCacheKey(sdk.getContext().user) !== key ||
        localStorage.getItem(key) !== previous) return "changed";
    localStorage.setItem(key, next);
    return localStorage.getItem(key) === next ? "reload" : "storage";
  } catch (error) {
    return ["QuotaExceededError", "SecurityError"].includes(error?.name) ? "storage" : "unsupported";
  }
})
