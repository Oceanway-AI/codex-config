# 从网站导入当前站点

官网密钥页的「用 Oceanway Config 打开」只传入当前环境的完整 HTTPS API 地址及用户所选 Key。沿用 New API 使用自定义协议启动客户端的方式，不使用 CC Switch 的单应用选择协议，不增加票据、配对码或服务端兑换接口。

```ts
const params = new URLSearchParams({ resource: "provider", endpoint, apiKey });
const href = `oceanway://v1/import?${params}`;
```

- 网站只在用户点击时构造链接，不预取模型，不带 `app`、`model`、`enabled` 或 MCP 配置；完整链接及 Key 不进入日志、分析、剪贴板或可分享的地址。测试域不向生产发送 Key。
- 桌面使用和手填相同的地址规则：根地址补 `/v1`，自定义路径保留。导入只接受一个地址，用户看到目标后确认才请求 `{endpoint}/models`；取消不请求、不写入。旧草稿提供的应用、模型及启用提示均忽略，不改变应用范围。
- 目录由 Key 决定；公开能力数据只解释已有型号。在桌面端选择应用、文本默认模型和可选媒体能力，最后点击「一键配置」写入。图片使用既有 `oceanway_images`；正式 Console 的视频需站点能力及用户勾选，不另注册服务。
- 原版 `ccswitch://` 仍属于 CC Switch；没有网站按钮的第三方 New API 可手动连接。旧安装包不会因为网页修改而自动获得新协议，发布与各系统安装后的协议唤醒另行验证。
