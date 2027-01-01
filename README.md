# FramePeek · 帧览

**v0.2.0** 支持在 Windows 和 Android 上获取磁力链接的真实文件目录，也可以离线打开本地 `.torrent`。当前仅请求目录元数据，图片预览和视频取帧仍使用内置的山湖示例。

![通过本地测试节点读取的磁力目录和分类统计](docs/directory.png)

## 获取试用版

登录 GitHub 后打开 [FramePeek CI](https://github.com/zyzmlwxy/FramePeek/actions/workflows/ci.yml)，选择对应提交的成功运行，在页面底部的 **Artifacts** 下载并解压。请核对分支和提交，只运行可信来源的构建。产物保留 14 天，不会自动发布 Release。

| 产物 | 使用方式 |
| --- | --- |
| `FramePeek-v0.2.0-windows-x64.exe` | 在 Windows 10/11 x64 直接运行，系统需要 [WebView2 运行时](https://developer.microsoft.com/microsoft-edge/webview2/) |
| `FramePeek-v0.2.0-android-arm64-debug.apk` | 仅供 ARM64 设备调试，使用临时调试签名，跨次构建可能无法覆盖安装 |
| `FramePeek-v0.2.0-offline.html` | 单独保存并用浏览器打开，可查看本地种子和体验内置示例 |

## 查看文件目录

1. 在客户端粘贴 `magnet:?` 链接，点击「解析链接」。也可以点击「打开种子」或拖入本地种子文件。
2. 解析时可以查看已发现的节点数和元数据接收进度。获取目录后，程序会结束此次查找并关闭节点连接。可随时取消、重试或切换资源。
3. 展开文件夹，按名称搜索或按类型筛选。电脑上可以点击「目录概览」里的分类，查看该类文件。点击文件只显示名称、路径和大小。

没有活跃节点、网络限制 UDP/TCP 或节点不提供元数据时，目录可能无法获取。可尝试本地种子文件。解析最多等待 60 秒。

### 如何看查找结果

只含 `xt=urn:btih:…` 的链接也可以解析。这类链接没有附带 Tracker 或分享者地址，程序依靠 DHT 查找分享者。首次 DHT 查找没有取得可用地址时，会重新引导并再查一轮，每轮最多 12 秒。程序不会自动把标识提交给额外的公共 Tracker 或第三方索引网站。

- **引导节点未响应**或**后续查询没有回复**时，可检查网络是否允许 UDP，稍后重试。
- **DHT 有回复，但未找到分享者**表示查到的节点没有提供可用地址。回复次数与在线人数无关。可以向发布者索取带 Tracker 的磁力链接或本地种子文件。
- **已有候选分享者，但连接失败**时，可能是对方已离线、连接受限或对方不提供元数据。Windows 用户还可尝试下方的直连选项。

### Windows 上使用代理或 VPN

默认沿用系统路由。即使关闭了 Windows 系统代理，TUN 仍可能接管 BT 连接。如果已发现节点却取不到目录，可以在输入框下勾选「仅本次直连」，再点击「解析链接」或「重试」。

- 直连时，提供目录的 BT 节点可能看到你的宽带出口 IP 和资源标识。需要隐藏宽带 IP 时，请保持关闭。
- 选项只对一次提交有效，重试需重新勾选。程序从有 IPv4 默认路由的物理 Wi-Fi 和以太网卡中选择路由成本最低的一张，只绑定此次连接 BT 节点的 TCP 套接字。无法直连时不会自动改用其他出口。程序不改系统路由或代理配置。
- DNS、DHT 和 Tracker 仍走系统路由。如果连节点都找不到，直连选项可能无效。Android 继续使用系统路由。

**历史验证范围**  Windows 客户端使用 [Arch Linux 官方磁力链接](https://archlinux.org/download/) 进行了公网测试。在测试网络中，TUN 代理路径上的 BT 握手失败。保留 TUN 开启并勾选「仅本次直连」后，客户端通过 DHT 找到节点，成功校验并展示了 ISO 文件目录，没有请求 ISO 分片。不同资源和网络的结果可能不同。

本地 Tracker 和 WebTorrent 协议节点测试覆盖了目录读取、取消、重试和请求类型检查。Android ARM64 调试包已完成构建和签名检查，尚未在真机验证。

## 离线网页和交互示例

**双击 HTML 或使用 `pnpm dev` 打开的网页只在本机识别磁力名称和哈希。** 联网获取目录请运行 Windows 或 Android 客户端。网页也可离线加载本地种子。

![文件树和示例时间轴](docs/desktop.png)

已有离线版时，直接双击 `portable/index.html` 即可。这个文件可以单独复制，使用时无需启动服务器。首次下载源码后，先按下方说明安装依赖并运行 `pnpm portable`。生成后，双击项目根目录的 `index.html` 也会自动打开离线版。修改源码后请重新构建，或用 `pnpm dev` 实时预览。

- 选择示例视频后，点击时间轴或拖动后松开，查看所选位置的画面。点击百分比刻度可以直接跳转。
- 点击「前后 5 秒」切换模拟取帧范围，可选前后各 2、5、15 秒。首尾位置会自动截断。
- 点击示例照片查看图片，使用预览区右上角的按钮放大或切换文件。

<details>
<summary>手机布局</summary>

<img src="docs/mobile-directory.png" width="332" alt="手机宽度的文件列表">
<img src="docs/mobile.png" width="360" alt="手机宽度的界面预览">

</details>

## 支持范围和隐私

- 磁力链接支持 v1 的 40 位十六进制或 32 位 Base32 `btih`，以及包含 `btih` 的混合链接。纯 v2 磁力链接暂不支持。链接上限 16 KiB。
- 点击解析后才联网。客户端通过 IPv4 只读 DHT、链接内最多 12 个 HTTP(S) / UDP Tracker 及最多 8 个 `x.pe` IPv4 地址发现节点。对端可能看到出口 IP 和资源标识。程序不读取系统 HTTP 代理设置，系统 VPN 或 TUN 仍可能影响连接。
- 搜索不调用第三方磁力索引服务。DHT 只查询，不发送 `announce_peer`。Tracker 会收到一次常规 announce 查询，可能临时记录客户端。程序不监听入站连接，不做种，不发送媒体分片请求。
- Rust 端通过 TCP 协商 [BEP 10](https://www.bittorrent.org/beps/bep_0010.html) 和 [BEP 9](https://www.bittorrent.org/beps/bep_0009.html)，校验完整 info 字典的 SHA-1 后再交给前端解析。元数据上限 8 MiB，进度按单个来源计算。发现节点、并发尝试和重试会产生额外流量。
- 本地种子不联网。支持 v1、混合种子和基本的 v2 文件树，上限 8 MiB。文件名按 UTF-8 解码，无法安全显示的路径可能会被跳过。能列出目录并不保证资源可下载。
- 应用只保存主题和模拟取帧范围。链接和目录不写入历史。取消或失败后，链接仅在内存中保留以供重试。

## 从源码运行

只体验网页时，使用 Node.js 24 和 pnpm 11.25.0，在仓库根目录执行以下命令。开发服务器默认使用端口 1420。构建可单独复制的 HTML 请运行 `pnpm portable`。

```sh
pnpm install --frozen-lockfile
pnpm dev
```

Windows 和 Android 共用 Rust、Tauri 2 与 Vue 3 前端。云端开发从 [开发指南](docs/DEVELOPMENT.md) 开始，按 [测试指南](docs/TESTING.md) 使用合成数据和回环网络验证改动。

- [架构与模块职责](docs/ARCHITECTURE.md) · [后续计划](docs/ROADMAP.md) · [变更记录](CHANGELOG.md)
- [开发约定](AGENTS.md) · [前端第三方组件许可](THIRD_PARTY_NOTICES.txt)
