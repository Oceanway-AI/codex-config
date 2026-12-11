# Oceanway Config 开发交接

更新：2026-12-10。本轮分支：`codex/oceanway-update-entry`，基于 main `0ba625f`。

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

## 图片 MCP 回传恢复（2026-12-11）

带图的工具结果使用标准 MCP image 块（PNG Base64），随后是完整任务 JSON text 块；此时不发送 structuredContent，避免 Codex 优先取结构化文字而丢图。无图状态仍保留 structuredContent。读取方按块类型读取，不固定 text 的位置。所有原任务字段与 manifest 保持原格式。

`get_image_job` 的 `refresh_previews` 默认 false；重开或要求重新展示时置 true 一次，然后省略该参数继续分页，直到 `previewDelivery.remaining` 为零。预览从已校验本地原图重建，不需要供应商 Key，不重新生成。托管规则及工具结果指引宿主以绝对本地路径内嵌图片。原文件丢失/损坏时报告完整性错误，不能靠重试生成来恢复。

复跑、真实 Codex 宿主证据及发布边界见 [图片回传验证记录](verification/image-preview-recovery-20261211/README.md)，规范沿 DEV-X-07-002 v1.10 / WP-CODEXCONFIG-005 维护。

## 构建与交付

[build.yml](../.github/workflows/build.yml) 在目标为 `main` 的 PR 新建或重新打开时执行三平台检查、打包和包内 MCP 验证，产物保存在 Actions Artifacts。追加提交后需关闭并重新打开 PR，验证当前提交。

[release.yml](../.github/workflows/release.yml) 是手动签名发布入口。选择已核对的源码分支或提交，填写用户可见的更新说明。版本取 `apps/desktop/package.json` 并核对 Tauri / Cargo 配置，正式通道只接受 `x.y.z`。三个平台均通过后生成 Release 草稿，包括 Windows EXE、macOS 两种架构 ZIP 与 `.app.tar.gz` 更新包、签名、`latest.json` 和 `SHA256SUMS.txt`。清单指向 `v<版本>` 的固定下载地址。重复执行只替换草稿资产，已公开版本需要递增版本后另发。

本轮客户端更新源为 `https://console.oceanway.tech/docs/get-started/downloads/updates/latest.json`。发布负责人核对草稿源码、完整性校验和更新说明，取得发布授权后发布并设为 latest。现有 Console 下载服务器每 5 分钟同步正式 Release，先检查三平台完整性与签名，再切换清单；合并 main 本身不发布更新。网站固定下载地址同时指向已校验的新版本。

应用启动后自动检查一次，首页顶部提示新版本，左侧常驻“软件更新”。“稍后”只关闭本次启动的提醒；用户确认后下载、安装并重启，切页保留进度。关于页继续可检查。便携版与手动更新使用 Oceanway 下载页。已发布的 0.1.4 客户端仍按其内置 GitHub 更新源获取过渡版本，安装本轮代码之后使用 Oceanway 更新源；0.1.3 及更早版本须手动安装一次。GitHub Release 中的清单保留固定 GitHub 资产地址，服务器镜像清单重写为 Oceanway 地址。

服务器目录、同步与恢复操作见 [更新服务运行手册](update-server.md)，本轮实际结果见 [更新入口与下载验证](verification/update-delivery-20261209.md)。

签名使用仓库 Secret `TAURI_SIGNING_PRIVATE_KEY` 与可选的 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`，公钥固定在 `apps/desktop/src-tauri/tauri.conf.json`。本轮在本机受限配置目录保留私钥备份，不进入源码或制品。换签名密钥前先安排旧公钥客户端升级过渡版本，已有客户端验证信任链需单独核对。普通 PR 构建不读取签名私钥，签名构建使用 `--config src-tauri/tauri.updater.conf.json`。

更新下载先完成签名验证，再执行已有安装、配置退出清理和重启流程。检查超时 30 秒，安装时重新核对用户确认版本，下载超时 10 分钟。下载失败、签名失败或版本已变化时保留明确错误并可重试。应用标识、数据目录与宿主文件的保留按 CFG-A10、28～30 在实际升级环境验证。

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
