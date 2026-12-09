# Oceanway Config 更新服务

对应 WP-CODEXCONFIG-004 / F08，采用 PRD DEV-X-07-001 v1.8、FS DEV-X-07-002 v1.9。

## 发布路径

1. 合并代码并递增桌面版本；main 合并不会向用户发布更新。
2. 手动执行 `release.yml`，审核三平台签名制品和更新说明，再正式发布 Release 并设为 latest。
3. Console 下载服务器每 5 分钟读 GitHub latest Release。只处理稳定版，校验 SHA256 和三平台更新签名，放入独立版本目录，最后切换 `current` 与 `latest.json`。
4. 新客户端从 Oceanway 获取清单和更新包。旧 0.1.4 仍从 GitHub 获得过渡版本；GitHub 清单保留原下载地址。

## 服务器布局

已接入现有 Console 主机 `ssh oceanway`。Agent 安装包使用的 `ow-main` 不承担本服务。

| 对象 | 路径 |
| --- | --- |
| 发布脚本和公钥 | `/usr/local/lib/oceanway-config-updates/` |
| 已签名更新包 | `/var/lib/oceanway-config-updates/v<version>/` |
| 当前版本 | `/var/lib/oceanway-config-updates/current` |
| 对外清单 | `https://console.oceanway.tech/docs/get-started/downloads/updates/latest.json` |
| Nginx 路由 | `/etc/nginx/snippets/oceanway-config-updates.conf` |
| 定时任务 | `oceanway-config-updates.timer` / `.service` |

运行账户 `oceanway-updates` 只能写更新目录。目录独立于网站每次构建目录。Console HTTPS server 块引用 Nginx snippet，具体内容在 `scripts/updates/oceanway-config-updates.nginx.conf`。

网站原有 Windows EXE、两种 Mac ZIP 和 SHA256SUMS 固定下载地址映射到 `current`，保留原链接。清单及固定下载入口使用 `Cache-Control: no-cache`；版本目录使用长期缓存。重建网站时保留该 include。

## 安装和维护

部署依赖 Python 3、systemd、Nginx、minisign。2026-12-09 使用官方 minisign 2.0.1 Linux x86_64，官方归档 SHA256 为 `a6e6f0eb5affcd13b730fcd04acc0537c9260ef03eee0b510af2c35255c4273d`；下载时与 GitHub 官方 Release asset digest 核对后安装到 `/usr/local/bin/minisign`。

客户端公钥由 Tauri 配置 `plugins.updater.pubkey` 解码保存为 `update.pub`。服务器不持有签名私钥。更新同步脚本和 service/timer 从 `scripts/updates/` 安装；service 的只写目录及运行账户需与本机一致。

```sh
sudo systemctl enable --now oceanway-config-updates.timer
sudo systemctl start oceanway-config-updates.service
sudo systemctl list-timers oceanway-config-updates.timer
sudo journalctl -u oceanway-config-updates.service -n 40 --no-pager
python3 /usr/local/lib/oceanway-config-updates/verify-mirror.py \
  --public-key /usr/local/lib/oceanway-config-updates/update.pub
```

`verify-mirror.py` 从公开 HTTPS 地址下载五个文件，核对校验和、三个更新包签名与网站固定地址 Range 响应。验证目录为临时目录，结束自动清理。

同步失败保留当前清单和旧版本。日志记录失败原因；补齐正式 Release 资产后手动启动 service 重试。定时任务与手动同步共用文件锁。同版本不同字节或元数据不允许覆盖，修复需增加版本号。部署前执行 `python3 scripts/updates/test_sync_release.py -v`。

## 回退与旧包

停用自动同步使用 `sudo systemctl disable --now oceanway-config-updates.timer`。恢复旧版时由运维先停用定时任务，核对已发布版本目录中的签名与校验和，再原子替换 `current` 和 `latest.json`；客户端不会自动降级到比本地旧的版本。

本轮 Nginx 原配置备份位于 `/etc/nginx/backups/console.oceanway.tech.before-config-updates-20261209T154907Z`。撤销本服务时移除该 include，执行 `nginx -t` 后 reload，原网站安装包文件仍在原目录。已发布版本目录保持可访问，正在下载的用户仍使用对应版本 URL。
