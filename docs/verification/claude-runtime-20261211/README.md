# Claude 组件准备验证

2026-12-11。基于 main `c1d9446636ddf0236c5fc086bc6c395a8fe34a61`，分支 `codex/claude-desktop-runtime`。采用 DEV-X-07-001 v1.9、DEV-X-07-002 v1.11、REV-CFG-004、WP-CODEXCONFIG-006，覆盖 CFG-A67～69、TC-CFG-CLAUDE-01～06 v1.0。

## 已执行

- 读取两代未修改的真实 Desktop ASAR：镜像安装包 4.4212.0 固定组件 2.1.309；本机 18.35363.2 固定组件 2.1.335。四种平台清单、Mac bundle 和 SHA256 见 harness fixtures；ASAR 原件不入库。
- 实际生产 Rust core 从 Oceanway 下载、校验并安装两个 Windows 版本，以及 Mac ARM/Intel bundle。组件目录、验证标记和解压后摘要见 `runtime-results.json`。
- Windows Desktop 18.35363.2 的原文件复制到任务目录，独立 LOCALAPPDATA、配置和临时网关。真实 GUI 从欢迎页 Continue 进入 Code，发送一次无工具请求，收到 `OCEANWAY_DESKTOP_RUNTIME_OK`。日志确认宿主使用预置的 `2.1.335/b4d854cb6e07/claude.exe` 并完成启动，见 `desktop-runtime-recognition.log`。使用 loopback Messages 夹具验证组件和协议，不记作真实 Oceanway 模型推理。
- Windows 终端 stable 2.1.332 完整包经 Oceanway 直连下载（禁用客户端 HTTP 代理），403083424 字节，SHA256 `e6652f9170a07df45f1db3e0520f1df0f7b385181ff74f70f49398a67b5fd320`；Authenticode Valid，签名主体 Anthropic, PBC。隔离进程 PATH 无 Node/Git，Messages 夹具回复成功，见 `cli-result.json`。
- Rust core 10/10 PASS：读版本、架构、校验、原子落盘、原数据保留、损坏恢复、离线复用、取消停滞连接、不跟随海外重定向。依赖直接版本已对齐主应用 Cargo.lock，独立 harness 不替代完整 Tauri 编译。
- TypeScript 检查通过；安装流程、并发下载、应用页、配置页、组件进度共 5 文件 40/40 PASS。
- 下载服务器 Caddy 验证及 reload 成功；两代共 8 个组件文件预备完成。未预备的官方 2.1.332 Windows 压缩组件 Range 请求经 Oceanway 返回 206，非法版本路径返回 404。

## 已修正的问题

原下载循环直接写入每个网络小块，在本次 Docker/Windows 绑定目录测试显著拖慢。改为 1 MiB 缓冲写入后，同一组件下载正常推进。取消从等待网络返回改为可主动中断；Mac 系统目录别名不再误判为组件目录链接。独立 GUI 首次测试的 USERPROFILE 重定向导致 Electron 无法取得 appData，调整为只隔离 LOCALAPPDATA 和显式数据目录后通过，不将夹具错误记作产品故障。

## 交付状态

下载服务器当前批次 `/opt/oceanway-agent-downloads/published/20261211-claude-runtime`，上一批 `/opt/oceanway-agent-downloads/published/20261103-1`。终端四平台改为 stable 2.1.332，其他应用安装包保留。操作与复跑见 [运行说明](../../claude-component-delivery.md)。

首轮 CI `48755188734` 的 Mac ARM64 全部通过，包含 3585 项前端测试、原生回归、真实组件执行、官方 bundle 签名核验、缓存复用及 Config 安装包构建。Mac Intel 也已完成全部功能测试、真实组件启动、签名和复用；其后续打包因验证脚本修正而取消，让修正提交接续。Windows 原生 Oceanway 测试 190 项通过，组件已执行到复用检查，但 Python 使用 cp1252 解码 Rust 的 UTF-8 中文进度日志失败。原始结果见 `ci-first-run.json`。

提交 `8e38e89a161f74823c4b544b366306d325720695` 明确使用 UTF-8。复验运行 `48759655780` 中，Windows 和 Mac ARM64 全部功能测试及真实组件启动/复用检查已通过，进入安装包构建；Mac Intel 正在原生编译与检查。采集时状态见 `ci-retry.json`，未完成的平台步骤不计作通过。该提交未更改产品 Rust/前端源码。

2026-12-11 10:14 UTC 再次关闭客户端 HTTP 代理核对公开入口：终端清单 200，四平台版本 2.1.332；Desktop 压缩组件 Range 请求 206，地址保持 Oceanway，无官方源跳转。见 `download-service.json`。Docs 已采用 PRD v1.9、FS v1.11，提交 `1c0a8ea12b1c9351533a917ee609134f6c4cc3fc`；后续执行记录沿 PROC-CFG-005 更新。

当前未发布新的 Oceanway Config 安装包。既有 Desktop 官方账号数据未改写；测试窗口及其子进程单独关闭。测试目录删除被自动审批策略拦截，原始临时文件仍在任务制品目录。
