<!-- oceanway:governance:start -->
<!-- OceanWay project: codex-config -->
## OceanWay 项目协作规范

开工与恢复先读[文档治理规范](<../operations/oceanway-docs/content/docs/01_组织与品牌/03_仓库与治理/BDOC-03-002_文档归属修订与交付状态规范.mdx>)、[本项目文档入口](<../operations/oceanway-docs/content/docs/03_项目/codex-config/index.mdx>)和 [oceanway-devops 统一技能](<../operations/oceanway-docs/governance/skills/oceanway-devops/SKILL.md>)。记录本次任务类型、已读步骤、PRD／FS／WP 与采用版本、实际证据和下一动作。链接以当前工程根目录为基准，路径不可读时定位本环境的 Docs checkout 并运行接入诊断。

1. 新需求先检索项目功能索引、`state/registry.json`、原名称和替代／修订关系，记录复用、修订、替代或新建结论。已有功能沿原 PRD／FS 的稳定 ID 维护。
2. PRD 写目标与范围，FS 写规则与验收，WP 写本轮任务与完成条件，过程记录写具名事实。正文使用项目总览、功能、交付、工程与运行、历史五类目录，共享合同引用唯一维护入口。
3. 追加、修改、删除同步原规范版本、验收映射和修订记录，核对消费者、数据、在途任务及旧结果的重验。已明确并获授权的任务持续推进，待决项关联受影响任务和所需决定。
4. 测试按 [BDOC-03-005](<../operations/oceanway-docs/content/docs/01_组织与品牌/03_仓库与治理/BDOC-03-005_AI辅助测试与质量验证规范.mdx>) 维护大纲、用例 ID／版本、覆盖、实际批次、缺陷和重验。AI 用例预期以已确认 FS 为依据，结果引用实际工具证据，未执行项如实登记。
5. 资源、构建、CI/CD、部署与运行按 [BDOC-03-006](<../operations/oceanway-docs/content/docs/01_组织与品牌/03_仓库与治理/BDOC-03-006_资源构建部署与运行规范.mdx>) 核对制品摘要、配置与数据版本、现场状态、并发、中断接续、迁移恢复及交接。操作采用当前任务授权和本工程环境规则。
6. 开源改造及上游更新按 [BDOC-03-007](<../operations/oceanway-docs/content/docs/01_组织与品牌/03_仓库与治理/BDOC-03-007_开源项目接入与持续维护规范.mdx>) 保留来源与使用依据、原版证据、目标差异和维护安排。共同交付按 [BDOC-03-003](<../operations/oceanway-docs/content/docs/01_组织与品牌/03_仓库与治理/BDOC-03-003_跨项目交付结构与流转规范.mdx>) 关联总包、工程子范围及实际版本组合。
7. 获准执行基线使用 Accepted，过程事实使用 Recorded。完成阶段及时更新 WP 的 `progress`、已完成项、`status_reviewed`、`status_evidence` 与结论范围，核对完成工作遗留的 Proposed。关联 WP 按阶段运行 start／close，满足本轮完成定义后登记 done。无 WP 的独立评估按具名记录交接。
8. Docs 集中维护需求、功能与架构规范，代码仓维护源码说明、运行手册、脚本和脱敏原始证据。交付列明源码、规范、契约、用例、制品、环境、结果与剩余项。批次进展写入关联记录，AGENTS.md 维护长期工程规则。
9. Docs 修改在 main 保留已有工作，依次运行 `pnpm docs:redirects`、`pnpm docs:test`、`pnpm docs:registry`、`pnpm docs:check`，核对后提交并立即推送 `origin main`。代码仓提交、PR 和发布采用本工程现行规则。
10. 新建或接手项目时核对本文件、工程职责、真实命令与运行位置。成员接入及更新按 [BDOC-03-004](<../operations/oceanway-docs/content/docs/01_组织与品牌/03_仓库与治理/BDOC-03-004_团队技能接入与文档实操手册.mdx>) 执行 agents 检查、doctor 和实际会话演练。流程调整或发现缺口时同批修订共享技能、模板与检查，记录实际生效的仓库提交和范围。

模板及填写规则见 [BDOC-04-001](<../operations/oceanway-docs/content/docs/01_组织与品牌/04_文档模板/01_通用与决策/BDOC-04-001_通用元数据模板.mdx>)。本节随共享技能维护，工程专属规则写在后续章节，并核对适用的子目录指令。
<!-- oceanway:governance:end -->

# Oceanway Config 重建分支

`codex/oceanway-config-rebuild` 在 `apps/desktop/` 维护基于 CC Switch 的桌面应用。上游来源、版本及本地修改沿 [上游记录](apps/desktop/UPSTREAM.md) 与 [MIT 许可证](apps/desktop/LICENSE) 追溯。根目录旧版程序供对照，操作入口为 `pnpm dev:legacy`、`pnpm build:legacy`。

需求查重从本项目 Docs 入口及原有 [重建需求与验收基线](docs/PROJECT_REQUIREMENTS.md) 进入。现行 PRD 为 DEV-X-07-001，FS 与验收映射为 DEV-X-07-002。按功能检索原章节，修订时沿这两个稳定 ID 维护版本与验收，并登记采用的原分支提交。工程交接、工具检查及运行记录见 [开发交接](docs/DEVELOPMENT_HANDOFF.md)。

在仓库根执行 `pnpm --dir apps/desktop install --frozen-lockfile`。日常命令为 `pnpm dev`、`pnpm typecheck`、`pnpm test:desktop` 与 `pnpm build`。开发者可用 `pnpm preview:desktop` 查看模拟界面。在 `apps/desktop/` 按本目录 `package.json` 和 `.github/workflows/build.yml` 在新建或重新打开目标为 `main` 的 PR 时执行三平台检查并打包，也供手动发布工作流复用。分支推送及已有 PR 追加提交不触发 Actions；需要验证新提交时，关闭并重新打开该 PR。PR 安装包从该次运行的 Artifacts 获取。`.github/workflows/release.yml` 手动调用签名构建，生成三平台更新包、签名、`latest.json` 与校验和并上传 GitHub Release 草稿。签名私钥通过 Actions Secret 提供，客户端只内置公钥。正式发布须另行核对授权。流程和密钥轮换见 `docs/DEVELOPMENT_HANDOFF.md`。
