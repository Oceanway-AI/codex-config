# Oceanway Config

基于 CC Switch v4.0.24 的 Oceanway 桌面配置应用。

**[下载最新 Windows 安装包](https://github.com/Oceanway-AI/codex-config/releases/download/oceanway-preview/Oceanway-Config-Windows-x64-setup.exe)** · **[macOS Apple Silicon](https://github.com/Oceanway-AI/codex-config/releases/download/oceanway-preview/Oceanway-Config-macos-arm64.zip)** · **[macOS Intel](https://github.com/Oceanway-AI/codex-config/releases/download/oceanway-preview/Oceanway-Config-macos-intel.zip)**

以上是本开发分支最近一次完整构建成功的测试版，构建成功后自动更新。[查看版本、提交与安装说明](https://github.com/Oceanway-AI/codex-config/releases/tag/oceanway-preview) · [查看最新构建状态](https://github.com/Oceanway-AI/codex-config/actions/workflows/build.yml?query=branch%3Acodex%2Foceanway-config-rebuild)。Windows 下载后双击安装；macOS 解压后将应用放入“应用程序”。

新版本源码位于 `apps/desktop/`。沿用 CC Switch 的应用框架、组件和会话管理，提供 Oceanway Key 接入、模型选择与配置流程。

[Oceanway Config 项目文档](https://docs.oceanway.site/docs/03_项目/codex-config) 维护现行需求 DEV-X-07-001 与功能规格 DEV-X-07-002。追溯本重建分支的原始功能、[图片 MCP 设计](docs/PROJECT_REQUIREMENTS.md#image-mcp)及验收材料，见[重建需求基线](docs/PROJECT_REQUIREMENTS.md)。

完整桌面版保留文本模型接入、本地图片 MCP 和会话历史。「连接 → 图片与视频」可查看本机 Codex、Claude Code 的媒体 MCP 配置，也可打开官方 API 密钥页配对。用户在网页明确同意后，Agent 才能按实际用量付费生图或生成视频；不需要填写单次积分上限。见[媒体连接手册](docs/media-mcp-connect.md)。程序开发与正式服务部署是两个步骤。

## 开发

```powershell
pnpm --dir apps/desktop install --frozen-lockfile
pnpm dev
```

本地原生开发需要 Rust 与对应平台的 Tauri 编译环境。GitHub Actions 的 **Build Oceanway Config** 在开发分支推送后运行 Windows / macOS 构建，测试安装包在该次运行的 Artifacts 下载。

```powershell
pnpm typecheck
pnpm test:desktop
pnpm build
```

实时预览：运行 `pnpm preview:desktop`，打开 [完整桌面](http://127.0.0.1:3012/fixture.html) 或 [媒体配对](http://127.0.0.1:3012/fixture.html?media=1)。也可在 `apps/desktop` 直接运行 `corepack pnpm preview:desktop`。修改 React 页面后会热更新。演示配对不需要 Key：选择宿主、对照校验码，再模拟只读或付费授权即可看到状态变化，刷新页面重置。对话配置演示才用 `fixture-key`。网页不访问真实授权或生成接口，不安装宿主，不写本机配置。验证 Rust 深链、授权交换和实际的宿主注册需使用桌面程序。

## 来源

- 上游与修改记录：[UPSTREAM.md](apps/desktop/UPSTREAM.md)
- CC Switch MIT 许可证：[LICENSE](apps/desktop/LICENSE)
- 根目录原配置程序保留为旧版对照，使用 `dev:legacy` / `build:legacy` 命令。


旧版使用和开发记录见 [1.3.0 归档](docs/legacy/README-v1.3.0.md)。
