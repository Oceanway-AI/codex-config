# 默认 Trace 日志验证

日期为 2026-12-04，执行人为 Codex。本轮依据用户“默认设置为trace，方便定位完整的错误”，采用 DEV-X-07-001 v1.7、DEV-X-07-002 v1.8 / CFG-A64，工作包 WP-CODEXCONFIG-003，修订 REV-CFG-002。规范提交为 oceanway-docs `b21e9ed98`。开工源码为 `09d13ad`，执行期间已有任务追加交接提交 `5058bc0`。

已读取治理、需求、开发交付、变更和测试步骤。查重后沿原 F01 维护。默认值、JSON 缺字段、非法级别、数据库可用前及启动／导入读取失败采用 trace。显式保存的有效级别及关闭状态继续生效。配置格式沿用现有 JSON。

## 检查记录

| 检查 | 结果与范围 |
| --- | --- |
| TypeScript 类型检查 | `node node_modules/typescript/bin/tsc --noEmit` 通过，执行目录为 apps/desktop。 |
| 前端日志 | `node node_modules/vitest/vitest.mjs run tests/lib/frontendLogger.test.ts`，18 项通过，覆盖异常记录及脱敏。 |
| 前端格式 | Prettier 对 LogConfigPanel.tsx 检查通过。 |
| Rust 日志配置 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --lib log_config`，5 项通过，含真实数据库 get/set 兼容回归。 |
| Rust 动态过滤 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --lib runtime_log_filter_honors_dynamic_max_level`，1 项通过。 |
| 差异检查 | `git diff --check` 通过。 |
| 全仓 Rust 格式 | `cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml --check` 因已有 agent_desktops.rs、tray.rs 等格式差异失败。定向格式检查亦命中 database/tests.rs 中既有代码的格式差异。 |
| Docs | redirects、56 项测试、registry、check 通过，现有超长文档提示仍存在。工作包 start 通过。 |

根 pnpm 启动器引用缺失的 12.15.0，改用已安装 Node 与项目依赖执行相同的类型检查和 Vitest 入口。Docs 的 pnpm 11.9.0 触发依赖目录确认后退出，改用 Node 顺序执行 package.json 中四项脚本及 registry --check，未改动依赖目录。

本轮验证覆盖源码、内存数据库和前端日志函数。安装包构建、三平台安装和已安装客户端的启动行为尚未验证，发布需要包含本次修改的软件版本。

Rust 测试构建成功，输出既有未使用符号警告及测试二进制的 compact unwind 大小警告。6 项 Rust 定向用例、18 项前端日志用例和类型检查通过。
