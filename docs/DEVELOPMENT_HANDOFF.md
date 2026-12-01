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

## 2026-12-01 对话模型回归（开发分支）

本批为 CFG-R03 / CFG-A12～14 的缺陷修复，沿用 DEV-X-07-001、DEV-X-07-002 v1.1。复核需求、开发与测试步骤；以 `7cb0ad56` 的 0.1.1 为对照，在 `codex/provider-media-settings-preview` 的本地源码上验证，未发布安装包。

- 真实测试站同一把 Key 的 `/v1/models` 及同源匿名能力目录按 ID 匹配：104 个授权模型，文本 67、图片 10、视频 27。旧版 Hermes 在 74 个候选中选中 `wan-3.0-ch03`；修复后仅剩 67 个文本候选，默认 `qwen3.8-max`。六款宿主的默认值都属于文本集合。
- 候选与持久化均限制为文本；回归覆盖已有媒体默认值、非法次选、通用端点与未知别名。第三方站点仅返回 ID 时，[已知文本型号](../apps/desktop/src-tauri/src/resources/known_text_models.txt)仅用于识别当前 Key 已返回的精确 ID；维护时核实输出类型，不按系列前缀放行。媒体能力和视频授权未扩大。
- 本批只读访问模型目录，未写真实宿主、未运行生成、未发布。安装包及宿主内的实际验证留待单独授权。

网站导入沿原 CFG-R01、CFG-R03、CFG-R04 接续，见[网站导入约定](website-config-handoff.md)。Platform 的个人密钥页和桌面端使用同一个 `resource`、`endpoint`、`apiKey` 脱敏样例。桌面浏览器预览已走通导入确认、读取示例目录、同时配置 Codex 和 Claude Code，再从高级功能核对站点、应用与五个图片工具；该预览不写入真实宿主。官网部署与已安装桌面包的操作系统唤醒不在这次本地验证范围。

## 2026-12-01 测试站原生联调

使用独立标识的 macOS arm64 Tauri 0.1.1 候选客户端、真实 `https://test.oceanway.tech/v1` 和临时 Hermes 配置目录；没有使用 `fixture.html`。通过 LaunchServices 定向派发网站格式的 `oceanway://` 链接，原生确认前及拉取模型后均未保存站点凭据。

- 首轮发现合法空 YAML 映射 `{}` 在追加宿主配置时产生无效文档，MCP 注册失败。修正空映射合并并在落盘前校验，Hermes 定向 Rust 回归 61 项通过。将同一份初始文件放入全新的隔离目录后重新验证成功。
- 真实 Key 返回 104 个模型；Hermes 文件回读 67 个文本模型，默认 `qwen3.8-max`，没有 `wan-3.0-ch03`。按宿主文件里的实际命令启动 stdio MCP，握手成功，发现 5 个图片工具，`get_image_models` 返回 10 个与授权目录一致的图片模型，默认 `gpt-image-2`。测试域未开放视频工具。
- 未发送聊天或生成请求，未退出用户 Codex；原 Codex 和 Claude Code 配置文件的 inode、大小、修改时间未变。两次自动化环境中的配置、凭据与备份已清理；隔离日志中未检出 Key。测试站密钥页在独立浏览器要求登录，未将本次定向派发计为「登录网页按钮 → 系统默认客户端」验收，也未验证实际 Hermes 对话。
