# Oceanway Config

基于 CC Switch 的桌面应用。使用 [用户手册](docs/USER_GUIDE.md) 安装、连接 Agent、选择模型和使用图片工具。安装包按 [已发布版本](https://github.com/Oceanway-AI/codex-config/releases) 核对目标系统、来源和摘要。CI 附件只用于验证。

- 桌面应用在 `apps/desktop/`。配置写入、会话历史与更新见 [config.desktop](https://github.com/Oceanway-AI/oceanway-docs/blob/main/openspec/specs/config/desktop/spec.md)。
- 图片工具见 [config.multimodal](https://github.com/Oceanway-AI/oceanway-docs/blob/main/openspec/specs/config/multimodal/spec.md) 与 [原生模块](apps/desktop/src-tauri/src/oceanway_images/README.md)。
- 环境和检查见 [BUILD](BUILD.md)，历史结果见 [功能核验记录](docs/functional-verification.md)。历史版本的下载方式与验证范围只适用于当时的安装包。

## 开发

```sh
pnpm --dir apps/desktop install --frozen-lockfile
pnpm dev
pnpm typecheck
pnpm test:desktop
```

只预览界面时运行 `pnpm preview:desktop`，打开 `http://127.0.0.1:3012/fixture.html`。页面使用脱敏快照与模拟 IPC，保存和重启不会验证真实配置。应用根据当前 Key 获取模型。

## 来源

- 上游与修改记录：[UPSTREAM.md](apps/desktop/UPSTREAM.md)
- CC Switch MIT 许可证：[LICENSE](apps/desktop/LICENSE)
- 根目录原配置程序保留为旧版对照，使用 `dev:legacy` / `build:legacy` 命令。
