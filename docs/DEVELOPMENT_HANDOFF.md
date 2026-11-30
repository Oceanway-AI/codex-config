# Oceanway Config 开发交接

更新：2026-11-04。分支：`codex/oceanway-config-rebuild`。

现行需求及其修订从 [Oceanway Config 项目文档](https://docs.oceanway.site/docs/03_项目/codex-config) 进入。本分支原有功能、图片 MCP 工具契约、API 接入和验收材料见 [重建需求基线](PROJECT_REQUIREMENTS.md)。实际调用与安装结果见 [功能核验](functional-verification.md)，客户操作见 [使用说明](USER_GUIDE.md)。

## 开发命令

```powershell
pnpm --dir apps/desktop install --frozen-lockfile
pnpm dev
pnpm typecheck
pnpm test:desktop
pnpm build
```

独立图片模块及 MCP 子进程测试：

```shell
cargo test --manifest-path apps/desktop/src-tauri/src/oceanway_images/test-harness/Cargo.toml
```

## 构建与交付

[build.yml](../.github/workflows/build.yml) 在日常推送和 PR 上运行三平台检查。手动运行时才生成安装包、检查包内 MCP 并上传制品。选择 `main` 仅生成 Actions 制品；以下命令选择重建分支，三个目标通过且仍为分支最新提交时会更新 [oceanway-preview](https://github.com/Oceanway-AI/codex-config/releases/tag/oceanway-preview)，请确认预览发布已获授权。

```shell
gh workflow run build.yml --repo Oceanway-AI/codex-config --ref codex/oceanway-config-rebuild
```

真实接入测试使用独立数据目录和 Agent 进程，按需求文档的验收编号记录结果，完成后清理测试环境。用户手册使用实际安装包的操作截图。
