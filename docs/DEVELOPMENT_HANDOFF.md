# Oceanway Config 开发交接

更新：2026-11-04。分支：`codex/oceanway-config-rebuild`。

现行需求及其修订从 [Oceanway Config 项目文档](https://docs.oceanway.site/docs/03_项目/codex-config) 进入。本分支原有功能、图片 MCP 工具契约、API 接入和验收材料见 [重建需求基线](PROJECT_REQUIREMENTS.md)。实际调用与安装结果见 [功能核验](functional-verification.md)，客户操作见 [使用说明](USER_GUIDE.md)。

## 自定义模型发现

配置页连接、刷新和保存前都读取当前地址的授权模型目录。授权以返回的原始 ID 为准。Console 与测试站另有同源公开能力摘要，自定义站点无需提供该接口。图片工具与配置页共用 `oceanway_images/model_metadata.rs` 判断输出类型。缺少类型和输出声明时，只有对话端点且没有媒体信号的条目可进入常规对话候选。用途仍不明的条目需通过单独勾选提交 `confirmedTextModels`。手动选择仍需满足授权和协议限制。确认信息仅保存在对应供应商的本地元数据中。

在 `apps/desktop/src-tauri` 运行 `cargo test --locked --lib oceanway -- --test-threads=1`。额外的只读检查使用 `oceanway::tests::live_custom_model_picker_catalog`。设置 `OCEANWAY_TEST_BASE_URL` 为目标 HTTPS 地址，`OCEANWAY_TEST_MODEL` 为待验证的 Codex 对话 ID。将该站点的测试 Key 从受保护的标准输入传入 `cargo test --locked --lib oceanway::tests::live_custom_model_picker_catalog -- --ignored --exact`。该用例读取目录并执行保存前校验，不写宿主配置，不请求推理。使用 `--nocapture` 会打印授权模型清单，分享前请脱敏。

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

## Codex 模型偏好（2026-12-15）

对应 WP-CODEXCONFIG-011、DEV-X-07-001 v1.11 与 DEV-X-07-002 v1.13，覆盖 CFG-A73～75。本地前端用 `OceanwayConfigPanel.test.tsx` 回归，原生在 `apps/desktop/src-tauri` 执行 `cargo test --locked --lib oceanway_codex -- --test-threads=1`，使用临时配置和测试凭据。

- `oceanway_get_connection` 的 `codexPreferences` 仅返回本机顶层的已知思考档位与窗口数值。提交 `oceanway_apply_config` 时，省略项在保存前重读，显式 `null` 恢复默认。校验在退出确认和写入前执行。
- `reasoningEffort` 对应 `model_reasoning_effort`，`contextWindow` 对应 `model_context_window`，单位为 token。两者通过原生供应商配置生效，模型目录沿用已有窗口和压缩阈值计算。恢复此前手写的窗口时，写入引擎仅移除仍匹配的旧值。
- 上游更新时核对 `codex_config.rs` 的推理档位与 `src/config/codexReasoning.ts`，复测原生直连、Chat Completions 转接、用户手改配置及恢复默认。可用隔离的 `CODEX_HOME` 在本机 Codex app-server 调用 `config/read` 核对读取结果。不要将真实用户的配置或密钥写入测试记录。

## Codex 桌面中文（2026-12-15）

本地开发分支 `codex/codex-chinese-ui`，对应 WP-CODEXCONFIG-010、DEV-X-07-001 v1.10、DEV-X-07-002 v1.12。方案评估与来源见 PROC-CFG-006。使用项目自有实现，未引入其他配置器的脚本或后台服务。

- `oceanway_apply_config` 仅在 `codexChinese` 为真且 Codex 对话保存成功时附加 `codexLanguage`。独立命令 `oceanway_codex_language` 只接收恢复和退出确认两个布尔值。两条路径共用配置锁、退出确认和应用发现。
- `src-tauri/src/oceanway_locale` 只在目标目录一致时写入 `[desktop].localeOverride`。原偏好按配置路径摘要保存在配置器数据目录下。恢复时不回滚其他配置和评估缓存。
- 临时实例通过随机回环端口执行随包的固定语言检查，核对进程与端口归属，拒绝外部地址。检查只在 Codex 主页面运行，读取当前身份的 Statsig 层 `72216192`，必要时更新 `enable_i18n` 并重载。版本升级后要重验应用标识、页面地址、SDK 缓存结构、中文控件和退出清理。无可识别的界面证据时仅提示未验证。
- 语言功能不依赖 Chat Completions 桥接。升级验证时不要在用户的工作实例上运行退出测试。macOS 实机用例使用单独的 HOME、CODEX_HOME、Electron 用户目录、虚拟凭据和不可用的本地地址，仅启动并关闭测试子进程。Windows 需分别实测已注册安装包和独立安装路径。

在 `apps/desktop` 目录执行以下回归。最后一项仅限已安装兼容 Codex 的 macOS 测试机，会短暂显示测试窗口。

```shell
pnpm exec vitest run tests/config/oceanwayCodexLocale.test.ts tests/config/oceanwayNativeBridge.test.ts tests/components/OceanwayConfigPanel.test.tsx
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib oceanway -- --test-threads=1
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib oceanway_locale::platform::tests::isolated_offline_cold_start -- --ignored --exact --test-threads=1
```

## 图片 MCP 回传恢复（2026-12-11）

带图的工具结果使用标准 MCP image 块（PNG Base64），随后是完整任务 JSON text 块；此时不发送 structuredContent，避免 Codex 优先取结构化文字而丢图。无图状态仍保留 structuredContent。读取方按块类型读取，不固定 text 的位置。所有原任务字段与 manifest 保持原格式。

`get_image_job` 的 `refresh_previews` 默认 false；重开或要求重新展示时置 true 一次，然后省略该参数继续分页，直到 `previewDelivery.remaining` 为零。预览从已校验本地原图重建，不需要供应商 Key，不重新生成。托管规则及工具结果指引宿主以绝对本地路径内嵌图片。原文件丢失/损坏时报告完整性错误，不能靠重试生成来恢复。

复跑、真实 Codex 宿主证据及发布边界见 [图片回传验证记录](verification/image-preview-recovery-20261211/README.md)，规范沿 DEV-X-07-002 v1.10 / WP-CODEXCONFIG-005 维护。

## 构建与交付

[build.yml](../.github/workflows/build.yml) 在目标为 `main` 的 PR 新建或重新打开时执行三平台检查、打包和包内 MCP 验证，产物保存在 Actions Artifacts。追加提交后需关闭并重新打开 PR，验证当前提交。

[release.yml](../.github/workflows/release.yml) 是手动签名发布入口。选择已核对的源码分支或提交，填写用户可见的更新说明。版本取 `apps/desktop/package.json` 并核对 Tauri / Cargo 配置，正式通道只接受 `x.y.z`。三个平台均通过后生成 Release 草稿，包括 Windows EXE、macOS 两种架构 ZIP 与 `.app.tar.gz` 更新包、签名、`latest.json` 和 `SHA256SUMS.txt`。清单指向 `v<版本>` 的固定下载地址。重复执行只替换草稿资产，已公开版本需要递增版本后另发。

[0.1.7](https://github.com/Oceanway-AI/codex-config/releases/tag/v0.1.7) 已接入 WP-CODEXCONFIG-009、010、011 的下载加速、中文界面和模型偏好。更新清单使用 `https://download.oceanway.tech/docs/get-started/downloads/updates/latest.json`，应用清单、包和选包页从同域 `/downloads/agents/` 获取。用户也可直接访问[独立下载页](https://download.oceanway.tech/index.html)。新版客户端生效需要另行授权签名发布并升级。构建与发布前按[下载目录操作手册](../scripts/config-downloads/README.md)准备、同步和检查新版本。中国内地节点只从北京私有 TOS 读取公开下载对象。

已发行的 0.1.6 仍从 `https://console.oceanway.tech/docs/get-started/downloads/updates/latest.json` 检查更新，内置应用安装地址也保留原值。Console 的 `oceanway-config-updates.timer` 只同步已有稳定 Release 到兼容入口。0.1.4 和 0.1.5 沿内置 GitHub latest 地址获取过渡更新，继续保留 GitHub 清单和资产。旧版 0.1.3 及之前须手动安装一次。便携版使用下载页面手动更新。

签名使用仓库 Secret `TAURI_SIGNING_PRIVATE_KEY` 与可选的 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`，公钥固定在 `apps/desktop/src-tauri/tauri.conf.json`。本轮在本机受限配置目录保留私钥备份，不进入源码或制品。换签名密钥前先安排旧公钥客户端升级过渡版本，已有客户端验证信任链需单独核对。普通 PR 构建不读取签名私钥，签名构建使用 `--config src-tauri/tauri.updater.conf.json`。

更新下载先完成签名验证，再执行已有安装、配置退出清理和重启流程。检查超时 30 秒，安装时重新核对用户确认版本，下载超时 10 分钟。下载失败、签名失败或版本已变化时保留明确错误并可重试。应用标识、数据目录与宿主文件的保留按 CFG-A10、28～30 在实际升级环境验证。

WP-CODEXCONFIG-004 的 0.1.8 候选版在主窗口加载 1.5 秒后检查一次。提前手动检查会取消本次自动检查。仅启动检查发现新版时弹窗，“立即更新”即确认安装弹窗列出的版本。“稍后再说”或 Esc 只关闭本次提醒。侧栏、关于页和弹窗共享同一个更新任务。可运行 `pnpm preview:desktop`，打开 `/fixture.html?update=available` 预览弹窗，预览不会执行安装。

Windows 原生升级用例 TC-CFG-UPDATE-04 通过 `gh workflow run verify-windows-desktop-package.yml --ref <待验分支> -f app=config-upgrade` 触发。仅在一次性 GitHub 托管机上运行。构建时用临时配置将起始版本降为 0.0.1，安装 NSIS 包，写入测试偏好和 Codex 配置。第一次点击“稍后再说”，检查手动入口后退出。第二次点击“立即更新”，让应用从正式下载源安装已签名的当前稳定版。脚本检查文件版本、可执行文件摘要变化、新进程窗口响应和配置保留。截图见运行的 `windows-update-dialog-*` 制品。该测试不签发新版或修改线上清单。签名发行后仍需核对正式版本间的升级。

真实接入测试使用独立数据目录和 Agent 进程，按需求文档的验收编号记录结果，完成后清理测试环境。用户手册使用实际安装包的操作截图。

## 2026-12-01 对话模型回归（开发分支）

本批为 CFG-R03 / CFG-A12～14 的缺陷修复，沿用 DEV-X-07-001、DEV-X-07-002 v1.1。复核需求、开发与测试步骤；以 `7cb0ad56` 的 0.1.1 为对照，在 `codex/provider-media-settings-preview` 的本地源码上验证，未发布安装包。

- 真实测试站同一把 Key 的 `/v1/models` 及同源匿名能力目录按 ID 匹配：104 个授权模型，文本 67、图片 10、视频 27。旧版 Hermes 在 74 个候选中选中 `wan-3.0-ch03`；修复后仅剩 67 个文本候选，默认 `qwen3.8-max`。六款宿主的默认值都属于文本集合。
- 当时的候选与持久化均限制为文本，回归覆盖已有媒体默认值、非法次选、通用端点与未知别名。第三方站点仅返回 ID 时曾使用精确文本型号表。该表已移除，现行规则见[自定义模型发现](#自定义模型发现)。
- 本批只读访问模型目录，未写真实宿主、未运行生成、未发布。安装包及宿主内的实际验证留待单独授权。

网站导入沿原 CFG-R01、CFG-R03、CFG-R04 接续，见[网站导入约定](website-config-handoff.md)。Platform 的个人密钥页和桌面端使用同一个 `resource`、`endpoint`、`apiKey` 脱敏样例。桌面浏览器预览已走通导入确认、读取示例目录、同时配置 Codex 和 Claude Code，再从高级功能核对站点、应用与五个图片工具；该预览不写入真实宿主。官网部署与已安装桌面包的操作系统唤醒不在这次本地验证范围。

## 2026-12-01 测试站原生联调

使用独立标识的 macOS arm64 Tauri 0.1.1 候选客户端、真实 `https://test.oceanway.tech/v1` 和临时 Hermes 配置目录；没有使用 `fixture.html`。通过 LaunchServices 定向派发网站格式的 `oceanway://` 链接，原生确认前及拉取模型后均未保存站点凭据。

- 首轮发现合法空 YAML 映射 `{}` 在追加宿主配置时产生无效文档，MCP 注册失败。修正空映射合并并在落盘前校验，Hermes 定向 Rust 回归 61 项通过。将同一份初始文件放入全新的隔离目录后重新验证成功。
- 真实 Key 返回 104 个模型；Hermes 文件回读 67 个文本模型，默认 `qwen3.8-max`，没有 `wan-3.0-ch03`。按宿主文件里的实际命令启动 stdio MCP，握手成功，发现 5 个图片工具，`get_image_models` 返回 10 个与授权目录一致的图片模型，默认 `gpt-image-2`。测试域未开放视频工具。
- 未发送聊天或生成请求，未退出用户 Codex；原 Codex 和 Claude Code 配置文件的 inode、大小、修改时间未变。两次自动化环境中的配置、凭据与备份已清理；隔离日志中未检出 Key。测试站密钥页在独立浏览器要求登录，未将本次定向派发计为「登录网页按钮 → 系统默认客户端」验收，也未验证实际 Hermes 对话。

Windows 专项验收使用工作流 `verify-windows-desktop-package.yml`，在要验收的分支手动选择 `app=codex` 并开启 `verify_language`。仅在 GitHub 托管的一次性 Windows 机器执行。测试通过已注册的桌面应用入口启动，使用虚拟凭据及不可用的代理地址，检查简体中文控件、退出后再启动时只读验证、端口释放、恢复原语言及保留原站点配置。普通 PR 三平台构建与这项实机验证分别记录。
