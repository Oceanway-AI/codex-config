# Claude 安装与启动组件

Claude Code 终端版和 Desktop 内的 Code 组件分别维护。终端新安装采用官方 stable 完整二进制；已有可用 CLI 继续使用。Desktop 读取本机 `app.asar` 内固定的版本、平台、大小和 SHA256，在检测安装完成、一键配置和打开应用前准备组件。

Windows 写入 `%LOCALAPPDATA%/Claude-3p/claude-code/<version>/<sha256前12位>/`；Mac 写入 `~/Library/Application Support/Claude-3p/claude-code/<version>/<sha256前12位>/`。Windows 采用 `claude.exe.zst`，Mac 优先采用清单内 `claude.app.tar.zst`。保存 `.verified` 和 `.payload` 后由 Desktop 原有启动逻辑识别。原有配置、凭据、会话及其他版本组件继续保留。

客户端仅向 Oceanway 下载，先验证压缩文件大小和 SHA256，再解压至临时目录并整体落盘。完整缓存可离线复用。界面显示进度、取消、失败及重试。Desktop 升级后重新读本机清单，不把终端 CLI 的版本用作 Desktop 版本。

## 用户操作

- 未安装 Desktop：在 Oceanway 下载并完成系统安装，点击检测安装结果，软件自动准备启动组件；随后配置 API 并打开 Desktop。
- 已安装 Desktop：直接选择 Desktop 配置 API。软件识别已安装版本并自动补齐组件，完整组件直接复用。无需先安装终端版 Claude Code。
- 单独使用 Claude Code：选择 Claude Code 下载并安装，已有可用版本直接配置。终端安装包与 Desktop 内的组件各自匹配版本。

自动准备组件需要包含本修复的 Oceanway Config。只更新服务器安装文件不会给旧版 Config 增加组件检查步骤。首次下载显示进度；遇到失败在当前页面重试。进入 Desktop 后的欢迎页和工作目录授权按应用指引确认。

## 下载服务

服务器 `root@ow-main`，目录 `/opt/oceanway-agent-downloads`。组件地址为 `https://api.ocean-way.top/downloads/agents/claude-runtime/<version>/<platform>/<filename>`。

`scripts/agent-downloads/claude-runtime.caddy` 导入既有 Agent handler，在去掉 `/downloads/agents` 前缀之后使用。已预备文件直接返回；新版本由服务器从固定官方源读取，客户端不跳转到官方源。规则只接受数字版本、四种平台及对应组件文件名，客户端仍按 Desktop 清单校验。

预备 Desktop 组件：从未修改的安装包提取嵌入清单 JSON，保留来源版本，执行：

```sh
python3 scripts/agent-downloads/sync-claude.py --kind desktop --pin desktop-pin.json --output /opt/oceanway-agent-downloads/claude-runtime
```

更新终端安装包：

```sh
python3 scripts/agent-downloads/sync-claude.py --kind cli --output /opt/oceanway-agent-downloads/staging/claude-update
python3 scripts/agent-downloads/publish-claude.py --root /opt/oceanway-agent-downloads --staging /opt/oceanway-agent-downloads/staging/claude-update --name claude-update
```

每批使用新的 staging 和发布名称。脚本验证四种平台文件后切换 `current`，保留其他应用及旧文件。恢复时将 `current` 原子切回发布记录中的 previous 目录。Caddy 修改先 `caddy validate`，再 reload。

## 核验

```sh
cargo test --locked --manifest-path apps/desktop/src-tauri/src/claude_desktop_runtime/test-harness/Cargo.toml
cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --lib oceanway -- --test-threads=1
python scripts/agent-downloads/desktop-runtime-smoke.py --pin apps/desktop/src-tauri/src/claude_desktop_runtime/test-harness/fixtures/desktop-18.35363.2.json --platform win32-x64
```

Mac runner 分别使用 `darwin-arm64` 和 `darwin-x64`，额外验证官方 bundle 的代码签名。CI 先进行原生单元测试、真实组件下载和启动，再打包。以上 smoke 使用临时目录、`--version` 和公开安装元数据，不需要 API Key。

正式发布前对照 [本批验证](verification/claude-runtime-20261211/README.md)。需求沿 DEV-X-07-001 v1.9、DEV-X-07-002 v1.11、REV-CFG-004、WP-CODEXCONFIG-006 维护。
