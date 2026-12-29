# 桌面应用更新摘要

[加载器](../lib/whatsNew.ts) 只打包这里的 `*.json`。文件名为 `<version>.json`，`version` 与文件名一致，`items` 为空数组时该版不显示摘要。每版最多四条，`type` 取 `new`、`fix` 或 `improve`。每条含 `zh`、`zh-TW`、`ja`、`en` 四个文本，长度上限分别为 40、40、50、100。

修改后从仓库根执行 `pnpm --dir apps/desktop exec vitest run tests/config/whatsNewEntries.test.ts`。具体断言见 [目录检查](../../tests/config/whatsNewEntries.test.ts)。摘要与安装包分发分别核对，分发遵循 [本仓交付规则](../../../../.github/CD.md)。
