# Config 图片回传与预览恢复

2026-12-11；用户授权修复并验证首次回传、批次交付和重开任务恢复。代码基于 main `0ba625f16c0f1f79229762f21d39dbbc0d50dc66`，独立分支 `codex/image-preview-recovery-20261211`。

## 基线与修复

采用 DEV-X-07-001 v1.8、DEV-X-07-002 v1.10（F04，原 CFG-A17～18/20～21/40～42/54）、REV-CFG-003、WP-CODEXCONFIG-005。Docs 基于远端 main `3e1de6bcd`，原分叉且 dirty 的 Docs 工作区完整保留。已读项目入口/AGENTS、BDOC-03-002/005/006、oceanway-devops 2.4.5 开发交付/测试/运行步骤。

1. 真实 Codex CLI 0.176.0-alpha.10 会优先将 `structuredContent` 转为文字，忽略同时返回的图片块；本机首次复现与 [上游 #10334](https://github.com/openai/codex/issues/10334) 一致。带图响应现仅提供标准 MCP `content`：PNG Base64 图片块在前，完整任务 JSON 文字块在后。无图片响应保留 structuredContent。所有原有任务字段和错误证据保留。
2. 内存预览只保留两张，manifest 恢复时预览为空；现在从受控原文件校验并按需生成预览，覆盖额外 outputs。每次最多四张，previewDelivery 明确已返回位置、剩余数量和局部错误。普通查询去重，refresh_previews=true 可重新展示。
3. MCP 描述、结果和托管规则要求 Codex 用本地绝对路径内嵌原图，继续分页并复用原任务；不因缺预览再生成。

修改范围：原生图片模块、托管图片规则、MCP 集成测试、原 CI 中新增三平台的 stdio 回传恢复测试步骤及本记录。Platform、远程媒体 MCP、资金、供应商协议、已有 manifest 格式和用户配置不变。

## 本机验证（macOS arm64）

| 用例／范围 | 结果及原始证据 |
| --- | --- |
| TC-CFG-PREVIEW-01～06 v1.0 | `preview_recovery.rs` 3 个实际 stdio 子进程用例通过：六图超过内存缓存及四图分页限制、普通查询去重、同会话显式恢复、移除 Key 后重启恢复、单请求额外输出、篡改/缺失/符号链接拒绝；生成 POST 数保持原次数 |
| 原生图片/视频/持久化/MCP 全部 harness | 136 PASS，0 FAIL，0 ignored（126 单元＋1 自定义地址＋3 恢复＋6 stdio）；见 `full-harness-compatible-green.log` |
| TC-CFG-PREVIEW-07 v1.0，实际 Codex + harness | PASS，首次查询及 resume 原线程均接收到图片输入，并返回内嵌绝对路径 Markdown；见 `codex-host-compatible.log` |
| TC-CFG-PREVIEW-07，实际 Codex + 完整 Config binary | PASS，同一流程通过完整应用的 `--image-mcp-stdio`；见 `codex-native-app.log`。一张本地夹具先生成，随后删除 provider 配置，两次 Codex 进程均只恢复原图；共 1 次本地 generation POST |
| Config 配置与规则集成 | `app-tests-recheck.log`：28 PASS，原有 1 项真实 Console Key 人工 smoke ignored；不将其算通过。最终原生 Oceanway 扩展回归 178 PASS、0 FAIL、3 原有人工/真实下载 ignored，见 `native-oceanway-final.log`；该统计与 harness 有重叠，不相加 |
| 原生应用构建 | `native-build.log`：完整 debug binary 构建成功，200 MiB；SHA256 `fb9a770c304bb9ab56108bf475009367cb6beaa16d01929ff1ce3021499be074` |
| TypeScript / renderer | `typecheck-recheck.log` 退出 0；`renderer-build.log` 构建通过，既有 bundle 大小警告保留 |

宿主验证运行的是实际 Codex 可执行文件及实际 Config MCP；文本模型和图片供应商均为隔离 loopback 夹具，未使用真实 Key、未收费生成。`image_inputs: 3` 是两次模型请求所见图片总数（resume 包含历史图片），不是三次生成。验证覆盖宿主协议转换和持久会话，**不替代真实模型的自然语言选择评测、客户原环境的 GUI 截图验收或三平台签名发行验收**。原任务 task_piiYNKbLzXdXhwZjZpDYgzcNZ9qb4iiL 未重新提交；其过期供应结果不在本机恢复范围。

## 复跑

```sh
cargo test --locked --manifest-path apps/desktop/src-tauri/src/oceanway_images/test-harness/Cargo.toml
cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --lib oceanway -- --test-threads=1
cargo build --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --bin oceanway-config
python3 docs/verification/image-preview-recovery-20261211/codex_host_fixture.py --codex /absolute/path/to/codex --mcp /absolute/path/to/oceanway-config
```

脚本使用全新 CODEX_HOME、OCEANWAY_CONFIG_HOME 和中文/空格工作目录，清除继承的 API Key/代理环境变量；默认清理临时目录，`--keep` 仅供保留夹具证据。MCP JSON 接收者应从 content 的 text 块读取任务 JSON，不假定块位置或带图时有 structuredContent。

## 尝试记录与交付边界

- `red.log`：原实现的两个恢复/分页用例失败；`red-build.log` 是测试自身的初始编译错误，不能作为产品缺陷证据。
- `full-harness.log` 保留新增展示元数据后原精确 JSON 断言失败；迁移后仍逐字段保留原任务及错误证据断言。
- `codex-host-recheck.log` 是模型夹具未按当前 namespace 调用导致的失败；修正夹具后 `codex-host-green.log` 真实复现结构化内容遮蔽图片（文件名不是 PASS 标记）。`codex-host-compatible.log` 与 `codex-native-app.log` 才是最终 PASS。
- 初始 pnpm 启动器引用缺失文件；Docs 完整依赖安装遇 ENOSPC。已删除本轮失败依赖，使用既有 pnpm 10.12.3、精确脚本及 yaml 依赖。中断的应用打包/typecheck 保留日志，不算成功；实际重跑结果见上表。
- 本轮交付源码及验证证据。用户已安装的 0.1.4 不会自动包含修复，仍需后续合并及发布更新包。未改真实宿主配置、未替换正在使用的 Config、未发布正式安装包。
