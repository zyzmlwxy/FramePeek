# FramePeek 技术架构

Windows 10/11 x64 和 Android ARM64 共用 Vue 3 界面与 Rust 后端。Tauri 2 加载应用自带的前端资源，通过 IPC 分别管理在线查询和应用更新。应用不嵌入第三方网页，也不实现 BT 网络协议和种子文件解析。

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

1. `src-tauri/src/online/screenshots.rs` 从 `screenshots[].screenshot` 读取地址，按顺序去重后保留前 12 个有效地址。同站仅接受 whatslink.info 的 HTTPS 路径 `/image` 或 `/image/…`，支持根相对地址和查询参数。外站仅接受 whatslink.link 的 HTTPS 路径 `/image/单个标识`，不带查询参数或片段。
2. Rust 向前端返回数量 `screenshotCount`、外站索引 `externalScreenshots` 和无图原因 `screenshotIssue`，不传地址。`src/OnlineScreenshots.vue` 按查询 ID 挂载，有图时自动选择索引 0。首次加载外站图片前提示域名和访问风险。用户同意后，本次查询的外站请求才带 `allowExternal: true`。Rust 根据 `load_screenshot` 的查询 ID 和从零开始的索引查找地址，缺少授权时拒绝访问外站。切换或取消时按独立请求 ID 调用 `cancel_screenshot`。
3. Rust 检查响应类型、文件头和图片尺寸。仅支持静态 JPEG、PNG、WebP，每张限 2 MiB，宽高各不超过 4096 像素，总像素不超过 8,388,608。通过 IPC 返回内联图片数据，WebView 不直接访问远程图片。
4. 组件缓存当前查询最近查看的 3 张图。收起或放大不会重复下载。其余截图只在用户点击编号后加载。失败时保留摘要，用户可以重试。服务的 `time` 字段单位未明确，界面不换算时间。

### 请求生命周期

每次主动查询或重试使用新的请求 ID。Rust 端的 `Active` 只保留当前查询及其截图地址，最多同时加载一张图。新查询替换旧查询，`cancel_magnet(id)` 释放匹配查询的地址并取消未完成请求。前端忽略过期结果。取消只会停止等待，无法撤回服务端已经收到的查询。

提交时清空输入框。失败或取消后，重试只保留资源标识。清除结果、切换到示例或开始新查询时，前端丢弃旧摘要、截图缓存和外站授权。应用不写入查询历史。客户端只在 `localStorage` 保存主题和示例取帧范围。旧版的解析方式和直连设置不再影响请求。

## 应用更新

`src/UpdatePanel.vue` 在设置中提供两个手动检查入口。检查、下载、安装均需用户主动触发。`src-tauri/src/updates.rs` 串行处理操作并持有选中的发布包。前端不能指定下载地址、摘要值、文件名或安装路径，更新请求不携带资源查询信息。

| 入口 | 渠道 | GitHub 接口与筛选规则 |
| --- | --- | --- |
| 检查更新 | `stable` | [最新正式版](https://api.github.com/repos/zyzmlwxy/FramePeek/releases/latest)，只接受非草稿、非预发布的 `vX.Y.Z` |
| 检查测试版 | `beta` | [发布列表](https://api.github.com/repos/zyzmlwxy/FramePeek/releases?per_page=30)，从首页至多 30 条记录中筛选非草稿、标记为预发布且标签为 `vX.Y.Z-beta` 的条目，选择数字版本最高的一条 |

1. `check_update` 由 `updates/release.rs` 按渠道检查，限时 15 秒，响应上限 512 KiB。比较数字版本 `X.Y.Z`，只允许升级到更高版本。所选渠道无发布、没有更高版本、缺少[匹配平台的附件](DEVELOPMENT.md#更新包要求)分别提示。最新包缺失或未通过校验时不回退到旧包。重新检查会清除上次选择。
2. `download_update` 核对渠道和版本，从项目的 HTTPS Release 地址下载，最多允许一次跳转至代码列明的 GitHub 附件域名。通过 IPC 通道报告进度。检查或下载时可按请求 ID 调用 `cancel_update`。下载写入应用缓存下的 `updates/download-<进程号>.part`，上限 128 MiB。取消或失败时尝试删除临时文件。字节数和 SHA-256 均与 GitHub API 一致后才改名。
3. `install_update` 只接受本次已通过校验且渠道、版本均匹配的包，重新检查文件类型、大小和摘要后进入平台安装流程。

| 平台 | 安装流程 |
| --- | --- |
| Windows x64 | `updates/windows.rs` 在当前程序目录创建独立备份目录，复制并检查新版的 PE32+、x64 可执行标志和 SHA-256。将旧版移为 `previous.exe`，按原路径替换、复验并启动新版，再退出旧进程。替换或创建进程失败时尝试回滚。成功启动后保留备份，不监测后续崩溃 |
| Android ARM64 | `updates/android.rs` 经 JNI 调用 `src-tauri/android/UpdateInstaller.kt`。核对包名、与发布版本一致的 `versionName`、递增的 `versionCode` 和与已安装应用完全相同的签名证书集合。必要时引导用户授权安装来源。通过 FileProvider 临时授予安装器读取该 APK 的权限，由系统确认安装 |

## 示例与离线页面

`src/media.ts` 提供示例文件与目录行。示例支持折叠、搜索、分类筛选和文件切换。`src/PreviewPane.vue` 管理预览交互，`src/scene.ts` 通过 Canvas 绘制山湖插画。时间轴使用示例时长和模拟取帧范围。在线摘要不会传入示例预览流程。

`vite.config.ts` 将客户端资源写入 `dist/`，`src-tauri/tauri.conf.json` 定义窗口、资源路径和内容安全策略。普通浏览器只运行示例。离线构建将脚本、样式和资源内联到 `portable/index.html`。分发该文件无需附带 `open.js`。构建命令见[开发指南](DEVELOPMENT.md)。
