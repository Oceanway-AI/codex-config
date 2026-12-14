# Console 新模型发现验证

2026-12-14。基线为 main `c1d9446636ddf0236c5fc086bc6c395a8fe34a61`（0.1.5），本地分支 `codex/model-discovery-20261214`。采用 DEV-X-07-001 v1.9、DEV-X-07-002 v1.11，工作包 WP-CODEXCONFIG-007，验收 CFG-A11～14、33～35、52。

## 复现与修改

同一 Console 测试 Key 的 `/v1/models` 返回 94 个模型，包含 `gpt-6.3-astra`、`minimax-m4`；该接口返回的行只有 ID 等基本字段。原实现从 `/api/platform/v1/public/offering` 补充类型、协议，失败后依赖内置精确型号名单。该旧接口本机一次请求在 20 秒内只收到 573176 字节，超时，响应未完成。

实时文本摘要分五页返回 59 个文本型号，其中 8 个不在内置名单：`gpt-6.3-astra`、`deepseek-v4.1-flash-1017`、`glm-5.4`、`gemini-3.6-flash`、`gemini-4-carbon`、`gemini-4-hydrogen`、`gemini-4-neon`、`minimax-m4`。前端只接受已经识别为文本的型号，因此旧补充请求失败时这些型号被隐藏。

修复使用同源匿名 `/api/platform/v1/public/model-catalog/summaries`。以 `has_more`/`next_cursor` 读取全部类型的分页，核对同一 `catalog_revision`，完成后按精确 ID 补充当前 Key 目录的类型和协议。每页少于 limit 时仍按游标继续。授权模型仍来自 `/v1/models`，自定义地址的原有发现行为不变。

## 实际结果

- 修改后的实际 Rust 发现函数读取真实 Console：94 个授权模型，文本 59、图片 10、视频 25；没有 compatibilityWarning。视频仅是目录分类，未增加视频功能。
- `gpt-6.3-astra`、`minimax-m4` 均识别为文本，具有 Console 公布的 Responses、Chat、Messages、Gemini 协议。
- Rust 隔离测试 5 项通过：完整分页、特殊游标、后页新增型号、权限交集、媒体分类、公共请求不携带 Key、分页异常、版本变化及网络/JSON 错误。
- 前端 36 项通过：真实目录快照进入模型列表，Codex 同时勾选两个新型号并将原始 ID 交给配置接口；兼容文本候选共 59 个，图片 10 个，Claude Desktop 保持宿主自身的型号规则。
- TypeScript 检查通过。

本轮读取目录，不发送推理或生成请求，不写当前用户的 Agent 配置，不重启 Agent。Rust 检查在本机 Docker 中编译实际源码函数，依赖版本取产品 Cargo.lock；不是完整 Tauri 桌面包构建。未构建、发布安装包。

## 复跑

```powershell
python scripts/verify-model-discovery.py --output <任务临时目录>
# 在该目录执行 cargo test；有需要时用 stdin 传入站点测试 Key 后 cargo run --quiet。
pnpm --dir apps/desktop exec vitest run tests/components/oceanwayModels.test.ts tests/components/OceanwayConfigPanel.test.tsx --maxWorkers=2 --minWorkers=1
pnpm --dir apps/desktop typecheck
```

脱敏真实目录位于 `apps/desktop/tests/fixtures/oceanway-catalog-20261214.json`。隔离脚本从产品文件提取实际函数和相应用例，不复制另一份模型分类实现。当前环境的 AGENTS 相对 Docs 路径跨 C/D 盘无法解析，已改用实际 Docs checkout 读取规范和运行工作包检查，未改写共享工程规则。
