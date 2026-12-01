# Oceanway Config 开发交接

桌面应用源自 `codex/oceanway-config-rebuild`；以下打包规则适用于目标分支为 `main` 的 PR。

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

[build.yml](../.github/workflows/build.yml) 只接受目标为 `main` 的 PR 的 `opened` 和 `reopened` 事件。每个平台检查通过后构建安装包、验证包内 MCP 并上传 Actions 制品，不改动已发布的 `oceanway-preview`。

PR 追加提交不触发检查。若最新提交缺少 `main` 要求的三项构建结果，关闭并重新打开 PR；重新运行旧的 Actions 运行只会验证旧提交。

2026-12-01 CI 规则调整：从代码基线 `01a0c0b` 的「push/PR 检查、手动打包」改为上述规则。查重并复用 DEV-X-07-001 v1.5、DEV-X-07-002 v1.6；本次只变更 CI 入口，未修改产品验收或历史工作包。按开发交付、变更、测试及运行步骤核对了工作流与必需检查。`actionlint` v1.7.12 和六份 workflow 的本地 YAML 触发条件断言均通过，未执行远端打包。当日 GitHub API 显示默认分支为 `codex/oceanway-config-rebuild`；创建 PR 时请明确选择 `main` 为目标。采用新规则后，到该 PR 的运行记录核对三个平台的制品。

真实接入测试使用独立数据目录和 Agent 进程，按需求文档的验收编号记录结果，完成后清理测试环境。用户手册使用实际安装包的操作截图。
