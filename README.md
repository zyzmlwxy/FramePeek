# FramePeek · 帧览

**v0.2.0** 支持在 Windows 和 Android 上获取磁力链接的真实文件目录，也可以离线打开本地 `.torrent`。当前仅请求目录元数据，图片预览和视频取帧仍使用内置的山湖示例。

![通过本地测试节点读取的磁力目录和分类统计](docs/directory.png)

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

**验证范围**  Windows 客户端使用 [Arch Linux 官方磁力链接](https://archlinux.org/download/) 进行了公网测试。在测试网络中，TUN 代理路径上的 BT 握手失败。保留 TUN 开启并勾选「仅本次直连」后，客户端通过 DHT 找到节点，成功校验并展示了 ISO 文件目录，没有请求 ISO 分片。不同资源和网络的结果可能不同。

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

## 运行与构建

前端使用 Vue 3、TypeScript 和 Vite。Windows 与 Android 共用 Rust 和 Tauri 2 入口。准备 Node.js 24、pnpm 11 及目标平台的 [Tauri 工具链](https://v2.tauri.app/start/prerequisites/)。

```sh
pnpm install --frozen-lockfile
pnpm test
pnpm build
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib
pnpm tauri dev
```

| 目标 | 命令 | 输出 |
| --- | --- | --- |
| 单文件离线界面 | `pnpm portable` | `portable/index.html` |
| Windows 开发 | `pnpm tauri dev` | 本机窗口 |
| Windows 可执行文件 | `pnpm tauri build --no-bundle` | `src-tauri/target/release/framepeek.exe` |

Rust 单元测试使用本地回环网络，覆盖节点发现、元数据分块、取消和哈希不符等情况。需要在客户端联调本地节点时可运行 `pnpm tauri dev --features local-fixtures`。该特性会关闭公网查询并仅允许回环地址，发布构建请保持默认配置。

在有线或 Wi-Fi 已连接的 Windows 上，可运行 `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib -- --include-ignored` 同时验证网卡绑定。该检查不连接公网节点。

Windows 运行时需要 Microsoft Edge WebView2。设置过 `CARGO_TARGET_DIR` 时，程序在相应目录的 `release` 下。

### Android ARM64

设置 `JAVA_HOME`、`ANDROID_HOME` 和 `NDK_HOME`。本版在 Windows 上使用 JDK 21、Android SDK Platform 36 和 37、Build Tools 36 和 37、NDK r29 构建。首次生成 Android 工程后，只需重复最后一步构建。

```sh
rustup target add aarch64-linux-android
pnpm tauri android init --ci --skip-targets-install
pnpm tauri android build --debug --apk --target aarch64
```

生成的调试包位于 `src-tauri/gen/android/app/build/outputs/apk/`。原生工程由锁定版本的 Tauri CLI 生成，不提交构建缓存、签名密钥或本机路径。

**Windows 中文路径提示**  如果 NDK 链接时报 `cannot find version script` 且路径出现乱码，建议把仓库和编译缓存放在纯英文路径。也可以在当前 PowerShell 窗口把 `$env:CARGO_TARGET_DIR` 设置为独立的英文路径，再运行构建命令。这个设置不会改变源文件位置。

## 下一步

1. 接入图片按需读取与缩略图缓存。
2. 用有时间码的测试视频验证按时长定位、分段取帧、取消请求和流量上限。

前端组件许可见 [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt)。
