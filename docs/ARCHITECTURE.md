# FramePeek 技术架构

Windows 10/11 x64 和 Android ARM64 共用 Vue 3 界面与 Rust 后端。Tauri 2 加载应用自带的前端资源，通过 IPC 发起或取消在线查询。真实资源信息全部由 whatslink.info 提供，应用不嵌入第三方网页，也不实现 BT 网络协议和种子文件解析。

## 在线查询

| 阶段 | 模块 | 职责 |
| --- | --- | --- |
| 用户提交 | `src/App.vue`、`src/media.ts` | 按 UTF-8 检查 16 KiB 输入上限，从 `xt` 中提取首个有效的 v1 标识，忽略显示名、Tracker 和指定节点 |
| 原生调用 | `src/magnet.ts`、`src-tauri/src/lib.rs` | 调用 `lookup_online(hash, id)`。本地请求 ID 用于取消和区分新旧结果 |
| 请求构造 | `src-tauri/src/online.rs` | 再次校验标识，将十六进制或 Base32 统一为小写十六进制，构造仅含 `xt=urn:btih:…` 的磁力链接 |
| 结果显示 | `src/OnlinePanel.vue` | 展示服务来源、未校验提示、名称、总大小、文件数量与类型。缺失字段不推断，不生成逐文件目录 |

### 网络边界

- 摘要查询的目标固定为 `https://whatslink.info/api/v1/link`。HTTPS GET 的 `url` 参数只包含重新构造的最小磁力链接。用户输入不能指定请求目标，原始链接和本地请求 ID 不发给服务。
- 保持 TLS 证书校验。每个请求限时 15 秒，摘要响应体上限 128 KiB。禁止跳转、自动重试及切换到其他来源。没有 DHT、Tracker、节点连接或直连重试。
- 摘要只接受标注为 `application/json` 的响应，提取展示所需的字段，检查字段类型、名称和数值范围。前端按文本显示名称，不执行响应内容。错误采用本地文案，不回显原始响应或请求地址。
- Android 的查询仅需 `INTERNET` 权限。客户端无需读取网络状态、选择物理网卡或修改系统网络配置。

### 按需截图

1. `src-tauri/src/online/screenshots.rs` 从 `screenshots[].screenshot` 读取地址，只接受 `https://whatslink.info` 的 `/image` 或 `/image/…` 路径。支持根相对地址，保留查询参数。按返回顺序去重，保留前 12 个有效地址。摘要只向前端返回截图数量 `screenshotCount`。
2. `src/OnlineScreenshots.vue` 按序号展示选项。点击后调用 `load_screenshot(queryId, index, id)`。Rust 根据当前查询 ID 和从零开始的索引查找地址。截图请求有独立 ID，切换或取消时使用 `cancel_screenshot(queryId, id)`。
3. Rust 检查响应类型、文件头和图片尺寸。仅支持静态 JPEG、PNG、WebP，每张限 2 MiB，宽高各不超过 4096 像素，总像素不超过 8,388,608。通过 IPC 返回内联图片数据，WebView 不直接访问远程图片。
4. 组件缓存当前查询最近查看的 3 张图。收起或放大不会重复下载。加载失败时保留摘要，用户可以重试。服务的 `time` 字段单位未明确，界面不换算时间。

### 请求生命周期

每次主动查询或重试使用新的请求 ID。Rust 端的 `Active` 只保留当前查询及其截图地址，最多同时加载一张图。新查询替换旧查询，`cancel_magnet(id)` 释放匹配查询的地址并取消未完成请求。前端忽略过期结果。取消只会停止等待，无法撤回服务端已经收到的查询。

提交时清空输入框。失败或取消后，重试只保留资源标识。清除结果、切换到示例或开始新查询时，前端丢弃旧摘要和截图缓存。应用不写入查询历史。客户端只在 `localStorage` 保存主题和示例取帧范围。旧版的解析方式和直连设置不再影响请求。

## 示例与离线页面

`src/media.ts` 提供示例文件与目录行。示例支持折叠、搜索、分类筛选和文件切换。`src/PreviewPane.vue` 管理预览交互，`src/scene.ts` 通过 Canvas 绘制山湖插画。时间轴使用示例时长和模拟取帧范围。在线摘要不会传入示例预览流程。

`vite.config.ts` 将客户端资源写入 `dist/`，`src-tauri/tauri.conf.json` 定义窗口、资源路径和内容安全策略。普通浏览器只运行示例。离线构建将脚本、样式和资源内联到 `portable/index.html`。分发该文件无需附带 `open.js`。构建命令见[开发指南](DEVELOPMENT.md)。
