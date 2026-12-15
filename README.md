# Oceanway Config

基于 CC Switch v4.0.24 的 Oceanway 桌面配置应用。

**[下载 Windows x64 安装包](https://download.oceanway.tech/docs/get-started/downloads/Oceanway-Config-Windows-x64-setup.exe)** · **[macOS Apple 芯片](https://download.oceanway.tech/docs/get-started/downloads/Oceanway-Config-macos-arm64.zip)** · **[macOS Intel](https://download.oceanway.tech/docs/get-started/downloads/Oceanway-Config-macos-intel.zip)**

以上链接通过国内 CDN 提供已发布的稳定版。Windows 下载后双击安装，macOS 解压后将应用拖入「应用程序」。[选择版本和校验下载](https://download.oceanway.tech/index.html) · [其他应用离线安装包](https://download.oceanway.tech/downloads/agents/index.html) · [安装说明](docs/USER_GUIDE.md)

新版本源码位于 `apps/desktop/`。沿用 CC Switch 的应用框架、组件和会话管理，提供 Oceanway Key 接入、模型选择与配置流程。

[Oceanway Config 项目文档](https://docs.oceanway.site/docs/03_项目/codex-config) 维护现行需求 DEV-X-07-001 与功能规格 DEV-X-07-002。追溯本重建分支的原始功能、[图片 MCP 设计](docs/PROJECT_REQUIREMENTS.md#image-mcp)及验收材料，见[重建需求基线](docs/PROJECT_REQUIREMENTS.md)。

本分支一次配置一个站点。自定义 New API 使用原有图片 MCP；Oceanway 官方站点可用同一 MCP 生成图片，也可为有相应权限的 Key 启用视频生成。无需另行配对。已发布安装包以对应 Release 为准。构建流程见 [开发交接](docs/DEVELOPMENT_HANDOFF.md)。

## 开发

```powershell
pnpm --dir apps/desktop install --frozen-lockfile
pnpm dev
```

本地原生开发需要 Rust 与对应平台的 Tauri 编译环境。推送和 PR 只运行三平台检查。需要桌面安装包时，手动运行 [Build Oceanway Config](https://github.com/Oceanway-AI/codex-config/actions/workflows/build.yml)，在该次运行的 Artifacts 下载安装包。

```powershell
pnpm typecheck
pnpm test:desktop
pnpm build
```

仅检查界面可运行 `pnpm preview:desktop` 并打开 `http://127.0.0.1:3012/fixture.html`。测试页面使用 `fixture-key`；模型目录来自 2026-11-03 同一个 Console 测试 Key 返回的脱敏快照：界面显示其中 36 个文本模型和 8 个图片模型。正式应用从当前 Key 实时获取模型。预览页面的保存和重启动作使用模拟结果。

## 来源

- 上游与修改记录：[UPSTREAM.md](apps/desktop/UPSTREAM.md)
- CC Switch MIT 许可证：[LICENSE](apps/desktop/LICENSE)
- 根目录原配置程序保留为旧版对照，使用 `dev:legacy` / `build:legacy` 命令。


旧版使用和开发记录见 [1.3.0 归档](docs/legacy/README-v1.3.0.md)。
