# 完整桌面媒体接入：本机验证

2026-11-30，macOS Apple Silicon。以 `codex/oceanway-config-rebuild` 的
`7cb0ad565c0a9cb7dff717b6d7811c57ad769f7a`（0.1.1）为基线，移植 `011bc742..1e3a3689`
的媒体配对和桥接改动。保留完整桌面首页、应用管理、会话和原图片服务，没有合入
0.1.2 发布分支或测试站简版程序。对应完整桌面验收 CFG-A55、CFG-A56、CFG-A57。

| 核对项 | 实际结果 |
| --- | --- |
| 桌面前端 | TypeScript 通过；按 CI 参数运行全部 Vitest，282 个文件、3,575 项通过，无失败。Vite 生产构建通过，入口仍为 `index.html`、`tray-panel.html`，未打入 fixture 页面、模拟授权控件或示例 Key。 |
| 浏览器操作 | Playwright 实测宽度 1366、520、390 px。连接页可独立进入；取消不安装；Codex 只读与 Claude Code 生成分别生效；另测 Codex 生成时 Claude Code 仍未配置。手动刷新和返回导航正确，无媒体区横向溢出。最终干净会话没有外站请求、控制台 warning/error 或 page error。见[完整界面](full-desktop-media.png)和[窄窗口配对](full-desktop-media-compact.png)。 |
| Rust | `cargo test --locked --lib oceanway -- --test-threads=1`：169 项通过，0 失败，2 项既有忽略。覆盖冷热链接去重、撤销、旧授权拒绝、私有凭据、只读状态和冲突；畸形或软链宿主配置未被覆盖。 |
| 真实宿主、模拟服务 | 临时宿主配置中，实际 Codex 和 Claude Code CLI 分别完成普通中文生图、生视频请求，共四种组合。模型协议与供应商为本地确定性夹具；验证工具被实际调用、同一请求 ID 取回产物和链接，不代表线上模型必然选择某个工具。 |
| 本机原生制品 | Tauri release `Oceanway Config`，`ai.oceanway.config`，0.1.1，`arm64`，本机 ad hoc 签名，无公证。应用及 ZIP 解包副本严格验签通过；包内旧图片 MCP 与两个新媒体 stdio 入口在禁网沙箱通过全部 9 项检查。没有授权时拒绝媒体请求，即使已有旧图片 Key。未启动 GUI，生成请求为零。 |

本批 ZIP：`Oceanway-Config-0.1.1-full-media-preview-macos-arm64.zip`（17,874,257 字节），
SHA-256 `0f88b17f8f049a5d463b103bfb41192982ef6709600cc6bc073fb8186a2f041b`。
包内 `Contents/MacOS/oceanway-config` 的 SHA-256 为
`e9493a4b5ed5fb19e1a15bef9c21ac98e30fae1ced934c567a31ececa66e0ac4`。
本地制品目录 `.artifacts/full-desktop-mcp-native/` 不随 Git 提交。

复验方式见[媒体连接手册](../media-mcp-connect.md)。全量前端命令在 `apps/desktop` 执行：

```sh
corepack pnpm exec vitest run --maxWorkers=2 --minWorkers=1 --testTimeout=15000 --hookTimeout=15000
```

网页预览只使用内存，不写宿主配置。完整包固定访问正式 Console；独立测试站使用不同的域名、协议及客户端。
本批没有验证生产官网授权、启动真实用户桌面或实际扣费，没有修改平台或公开发布。
原生 GUI 验收请使用独立系统测试用户或虚拟机；设置临时 `HOME` 并不能隔离系统钥匙串和正在运行的应用。
