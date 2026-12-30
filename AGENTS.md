<!-- oceanway:governance:start -->
<!-- OceanWay project: codex-config -->
## OceanWay 项目协作规范

开工和恢复主动使用 [oceanway-devops](<../operations/oceanway-docs/governance/skills/oceanway-devops/SKILL.md>)。从当前目录运行已安装技能的 `node "$OW" context`，`OW` 是该技能的 `scripts/workflow.mjs` 绝对路径。核对工程、工作树、适用的工作区及各级 AGENTS 和本轮授权。按 context 核实的 Docs 根读取[治理规范](<../operations/oceanway-docs/content/docs/01_组织与品牌/03_仓库与治理/policy.documentation_文档归属修订与交付状态规范.mdx>)和[项目入口](<../operations/oceanway-docs/content/docs/03_项目/codex-config/index.mdx>)。相对链接失效时沿该根定位相同路径。来源冲突先核实，不沿用历史授权。

1. 在 Docs 执行 `pnpm --silent agent find "业务原话"`，按产品与例外补查。用 `inspect` 核对能力条款、契约、实际调用和版本。说明已读步骤、基线与下一动作。只读讨论不写文件。
2. 同一目标用 `resume` 接续原 Change。独立修复只记一份 Change，业务改变再改受影响的 Spec。并行前明确读写范围、前置和汇合条件，用 `plan` 核对已声明的 DAG。跨仓交接绑定实际工作树并用 `check` 复核原摘要。保留本地修改、首次失败与重验结果，外部动作未知时禁止重发。
3. 工程维护源码说明、测试、运行手册和脱敏原始证据。需求、规则、决定与进度归 Docs。交付说明版本、实测结果和未验项。CI 使用 GitHub 托管，CD 经 ow-test2，合并和发布分别核对授权。
4. 按技能 `references/operations.md` 的标准交付和产品仓脚本执行，无需独立适配器验收或额外签批。测试核对团队范围，生产切换、迁移与回退分别核实明确授权。保留目标、摘要、清场、互斥、健康与业务验证、兼容回退和渠道强制签名。工程专属约定见下文。
<!-- oceanway:governance:end -->

# Oceanway Config

- 桌面宿主在 `apps/desktop/`，默认分支 `codex/oceanway-config-rebuild`。根目录 `dev:legacy`、`build:legacy` 只供旧版对照。更新 CC Switch 前对照 [上游记录](apps/desktop/UPSTREAM.md) 和 [MIT 许可](apps/desktop/LICENSE)，保留 Oceanway 专属存储、品牌与应用标识。
- 安装、配置、会话历史与更新查 `config.desktop`。媒体配对、图片 MCP 和原请求恢复查 `config.multimodal` 与 [原生引擎](apps/desktop/src-tauri/src/oceanway_images/README.md)。区分配置工具、目标 Agent 和实际 API 提供方。验证写入前备份，用隔离的用户目录、凭据和临时会话复测切换、历史保留及回退。日志和测试附件须脱敏。
- 根目录执行 `pnpm --dir apps/desktop install --frozen-lockfile`，按改动运行 `pnpm typecheck` 和 `pnpm test:desktop`。全量前端、原生分组与包内 MCP 检查见 [构建说明](BUILD.md) 和 [CI](.github/workflows/build.yml)。用 `pnpm preview:desktop` 验证的模拟界面不能证明真实安装和写入成功。
- 按 [交付边界](.github/CD.md) 核对三平台检查、签名、摘要与授权。GitHub 限期检查附件不得自动更新预览版本、下载链接或正式发布渠道。
