# 更新入口与自有服务器验证

批次开始：2026-12-09；收尾：2026-12-10（Asia/Shanghai）。工作包 WP-CODEXCONFIG-004，基线 main `0ba625f16c0f1f79229762f21d39dbbc0d50dc66`。

## 已执行

| 项目 | 实际结果 |
| --- | --- |
| 前端类型检查 | `pnpm --dir apps/desktop typecheck` 通过 |
| 更新及导航组件 | SoftwareUpdate 7、AboutSection 7、SidebarToday 17、OceanwayApp 3，合计 34 项通过 |
| 全量前端回归 | 首轮 3592/3593 通过；会话时间分组夹具取“当前时间减一小时”，午夜运行跨到昨天而失败。固定测试时钟到本地中午后，该文件 21/21 通过，与数据库下载入口、侧栏合计复验 41/41。会话业务代码未变 |
| 更新清单 | `node --test apps/desktop/scripts/create-updater-manifest.test.mjs`，3 项通过 |
| 服务器发布脚本 | Ubuntu 22.04 / Python 3.10.12，7 项通过；覆盖损坏包、签名失败、缺平台、不可变版本、重复发布与禁止降级 |
| 前端生产构建 | `pnpm --dir apps/desktop build:renderer` 通过；保留既有 Browserslist/分包提示 |
| 可见交互 | 本地明确标识的 fixture：启动出现横幅、稍后隐藏、侧栏进入独立更新页、确认安装提示、错误反馈、重新加载再次提示，均按实际界面核对 |
| 本机网络 | `curl --noproxy '*'` 访问 Oceanway 更新清单 HTTP 200；完整下载 Windows 包 13616484 字节且 SHA256 一致，平均约 0.82 MB/s，无重定向；临时安装包已清理 |
| 服务器公开下载 | `verify-mirror.py` 完整读取五个文件并匹配 SHA256，三个更新包 minisign 验签成功；无跳转 GitHub |
| 网站固定下载链接 | Windows 与两种 Mac 地址均返回 Range 206，字节与已校验版本包一致 |
| 定时任务 | 已启用；连续运行日志为 `Already serving 0.1.4`，不重复下载当前版本 |
| Docs 检查 | redirects、registry、check、WP close 通过；docs:test 54/56，既有 Windows 保留字符路径和 CRLF 两项失败，未修改治理脚本 |

模拟界面不会执行原生安装，点击后会明确显示“界面预览不能安装更新”。组件测试的安装事件和服务发布单元测试的签名调用使用测试替身；公开下载检查使用真实文件与 minisign。Windows/Mac 新版本安装、退出重启、配置保留需在新的签名发行包上验收，本批未将模拟算为原地升级通过。本机没有 Cargo，Rust 变动仅为下载页跳转与移除无效便携 ZIP 地址，原生编译交由 PR CI。

## 真实镜像 0.1.4

服务地址为 `console.oceanway.tech/docs/get-started/downloads/updates/`，服务端存放 `/var/lib/oceanway-config-updates/v0.1.4`。

| 文件 | 字节 | SHA256 |
| --- | ---: | --- |
| Windows EXE | 13616484 | `6e5b43195a89f5705f83f12a97e1efec46aac2bd03527ced28a2e559a3be6b45` |
| Mac arm64 app.tar.gz | 19350327 | `25e2088fea710bae08f8c5ac0c2b6abd7f0ba2939fb9169206448d252b361ef7` |
| Mac Intel app.tar.gz | 19753049 | `46ea7becdb44697ea08a81071257d4b465ec740130cedb421f753aa81ebf85ed` |
| Mac arm64 ZIP | 18728932 | `3a57621c6d6b609d4830ebfe93cef4fb19777b946efa18f50e25c4d3cc2573fd` |
| Mac Intel ZIP | 19325899 | `4d23892ef772054eca21a67b71370009c985ba43cfd3063dc0da9aaf5ddfe6fd` |

当前公开镜像和已安装客户端均为正式 0.1.4。此次没有增加发布版本或触发签名 Release，新增界面需后续发布才到达用户端。GitHub 原清单继续服务旧客户端，Oceanway 清单服务本轮及以后的客户端。
