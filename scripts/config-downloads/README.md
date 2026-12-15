# Config 下载目录

对应 WP-CODEXCONFIG-009、DEV-X-07-002 的 CFG-A76、CFG-A77。公开入口是 [Config 下载页](https://download.oceanway.tech/index.html) 和 [应用选包页](https://download.oceanway.tech/downloads/agents/index.html)。专用域名只读私有对象，根路径不提供目录列表。两个页面的源码分别为本目录的 `index.html` 与 [应用选包页源码](../agent-downloads/index.html)。仅在页面变化时分别发布到 `/index.html` 和 `/downloads/agents/index.html`。

## 准备稳定版本

现有 Console 同步任务只维护兼容入口。GitHub 稳定版发布需单独授权。发布后在仓库根使用已授权的 GitHub CLI、Python 3 和 minisign，替换示例中的版本号。命令只生成本地暂存目录。无需 TOS 密钥或签名私钥。

```sh
release_tag=v0.1.6
release_stage="$(mktemp -d)"
gh release download "$release_tag" --repo Oceanway-AI/codex-config --dir "$release_stage/assets"
python3 scripts/config-downloads/stage.py "$release_tag" "$release_stage/assets" "$release_stage/bucket"
```

脚本核对正式版、十个文件的发行摘要、平台和版本，使用客户端公钥验证三个更新签名。保留 GitHub 原文件，在新目录重写清单的包地址并重算 SHA-256 清单。固定下载目录与版本目录共用该版完整校验表。

## 同步和验证

1. 检查当前公网版本、同名目录和并发发布，保存当前可变对象。禁止覆盖不同内容的同名版本目录。下述路径相对私有下载桶根目录，保持对象私有。按文件上传，避免上传本地工作目录。
2. 先上传 `docs/get-started/downloads/updates/vX.Y.Z/` 的十个文件。通过加速域名下载全部对象，核对该目录的 `SHA256SUMS.txt`、三个签名和分段。确认清单只含同域同版本地址。切换前若发生新发布，重新确认目标版本。
3. 再上传 `docs/get-started/downloads/` 下三个固定安装包和校验表，刷新对应缓存并复验。最后写入 `docs/get-started/downloads/updates/latest.json`。勿整目录覆盖。逐项对比签名、摘要、HTTP 状态、缓存命中和版本。Console 兼容清单的 CDN 地址替换仅匹配已验收版本，后续版本另行核验并扩展。不要将新版本的包地址提前改到尚未同步的目录。
4. 更新第三方应用时，按经审核的清单先核对来源、文件名、长度和 SHA-256。应用包和校验表置于 `downloads/agents/`，刷新变动包并测非零偏移及末尾分段，最后发布 `manifest.json`。核对跨版本同名包和在途下载，保留可恢复副本。缺少对象须直接报错，禁止重新启用 OW 镜像回源。
5. 核验官网三个下载按钮、独立下载页和选包页。官网在独立部署的快速上手指南中，重新部署时保留三个指向 `https://download.oceanway.tech/docs/get-started/downloads/` 的绝对链接。旧版本内置地址只会随软件升级变化。

如新目录校验失败，不切换清单。可变入口已切换时，恢复原先验证过的清单、安装包、校验表和页面并刷新，保留在途请求使用的版本目录。客户端按版本检查更新，切回清单不会自动降级。出现签名错误应中止发布，保留原密钥和验签流程。
