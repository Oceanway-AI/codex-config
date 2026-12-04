# 应用内更新验证

2026-12-04，WP-CODEXCONFIG-002。基线 main `f922e38`，实现 `bd33fd8`，安装包文件名兼容修正 `09d13ad`。采用 DEV-X-07-001 v1.6 / CFG-R09、DEV-X-07-002 v1.7 / F08、CFG-A59～63。Docs 初始修订提交 `397859b5f`。

## 已执行

| 验证 | 结果与范围 |
| --- | --- |
| TypeScript `tsc --noEmit` | 通过 |
| `vitest run tests/components/AboutSection.test.tsx` | 7/7，通过手动检查、版本说明、取消确认、进度、重试、便携模式及切页恢复的组件与 Context 集成，更新服务和安装命令为模拟 |
| `node --test scripts/create-updater-manifest.test.mjs` | 3/3，通过三平台清单和缺项、无签名、空文件、预发布版拒绝 |
| 全前端 `vitest run --maxWorkers=2 --minWorkers=1 --testTimeout=15000 --hookTimeout=15000` | 3,573/3,580 首次通过，AppsPage 1 项及 PiProviderForm 6 项超时；同一源码将两个文件单独以 1 worker 重跑，122/122 通过 |
| `cargo test --locked --lib commands::settings::tests -- --test-threads=1` | 13/13 通过，含用户确认版本变化拦截、真实 updater 下载测试；以测试专用密钥签名的文件通过，篡改文件被拒绝 |
| `vite build` | 通过，保留既有 chunk 大小及 browserslist 提示 |
| `actionlint` v1.7.12 | build.yml、release.yml 均通过 |
| 完整界面预览 | 通过设置 → 关于进入，看见检查更新按钮；预览未实现 updater IPC，点击显示失败和可执行下载入口 |
| Docs 四项检查 | 对应脚本按顺序通过，56 项文档测试通过，索引同步；保留已有超长正文提示 |

原生测试前两次构建受本机磁盘耗尽影响失败。清理本轮生成的 target 后，最终以 `CARGO_BUILD_JOBS=2 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0` 成功执行。首次全前端测试与原生编译并行造成高负载，超时文件单独重测通过。Docs 的 pnpm 自动依赖检查尝试重装共享依赖，本轮使用 package.json 中对应 node 命令顺序验证。

## 签名与发布

客户端内置公钥与 Oceanway Releases 更新地址。仓库已配置 `TAURI_SIGNING_PRIVATE_KEY`，本机私钥放在用户受限配置目录，由发布负责人保管。私钥不进入源码、测试夹具或发布资产。测试公钥及签名属于独立一次性测试密钥。

PR #14 针对 main。签名发布流程已实现，预定生成 0.1.4 草稿。2026-12-04 用户要求“暂时不打包，还有其他功能在修改”，本轮已请求取消 PR 打包运行 `47246468756` 和签名打包运行 `47246469902`。尚未生成 0.1.4 Release 草稿。统一集成后再核对版本并执行打包，正式发布另按授权执行。现行已发布 0.1.3 没有更新入口，客户首次需手动安装具备更新功能的版本。

## 验证限制

本机验证没有覆盖用户当前安装的应用。三平台原地替换、系统安装器、实际重启后 Key／模型／宿主配置／历史／生成文件和图片任务保留仍需对应隔离环境验收。签名下载测试使用真实 updater 的下载与验证路径，安装重启的界面回归使用模拟命令。

本轮远端旧提交运行 `47244876411`、`47245296321`、`47245896065`、`47245897231` 已取消。当前提交的两个运行取消结果以 GitHub Actions 状态核对。
