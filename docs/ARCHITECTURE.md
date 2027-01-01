# FramePeek 技术架构

Windows 10/11 x64 和 Android ARM64 共用 Vue 3 界面和 Rust 原生核心。Tauri 2 提供 WebView、命令调用和进度通道。普通浏览器和离线 HTML 运行同一套前端，无法调用 Rust 的 BT 解析命令。

## 从输入到文件树

| 入口 | 处理路径 | 结果 |
| --- | --- | --- |
| 本地 `.torrent` | `App.vue` 用 File API 读取，`torrent.ts` 的 `parseTorrent` 解析顶层字典中的 `info` | 离线目录，不访问种子内的 Tracker |
| 客户端磁力链接 | `media.ts` 初检 → `magnet.ts` 调用 Rust → `parseMetadata` 解析已校验的原始 `info` 字节 | 真实目录 |
| 网页磁力链接 | `media.ts` 的 `inspectMagnet` 在本地读取显示名和标识 | 仅显示摘要，不查询 BT 网络 |
| 内置示例 | `media.ts` 的 `sample` 提供虚构文件和时长，`scene.ts` 绘制 Canvas 插画 | 模拟图片与时间轴取帧 |

两种目录入口共用 `src/torrent.ts` 的文件和路径检查，输入各限 8 MiB。优先读 v1 多文件列表或单文件长度，缺少这两项时读取基本的 v2 文件树。解析器限制嵌套、条目数量和路径长度，拒绝危险根名称并跳过不安全的文件路径。输出只保留集合名称、文件相对路径和大小，不能据此判断文件是否可下载。

`src/App.vue` 管理资源切换、搜索、筛选、折叠和选中项。`media.ts` 的 `rows` 生成展开的目录行，界面每次加载 200 行。`DirectorySummary.vue` 汇总分类，`PreviewPane.vue` 显示文件信息和示例。`style.css` 在宽度不超过 780 px 时改用单列，未选中文件时优先展示列表。主题、模拟取帧范围和「失败后尝试直连」设置保存在 `localStorage`，链接和目录只保留在内存中。

## 原生磁力解析

`src-tauri/src/main.rs` 调用 `lib.rs` 的 `run`，移动端也使用这个入口。前端通过 `supports_peer_fallback` 查询平台能力，通过 `resolve_magnet` 传入链接、请求 ID、进度通道与是否允许直连重试的 `fallbackPeers` 参数。

1. `magnet.rs` 独立检查 16 KiB 上限，选择首个有效的 v1 `btih`，支持十六进制和 Base32。含 `btih` 的混合链接可用，纯 v2 链接只能在前端识别标识。
2. 先加入链接中的最多 8 个 `x.pe` 地址，再并发查询只读 IPv4 DHT 与链接内最多 12 个 HTTP(S) 或 UDP Tracker。候选地址经通道送入解析器，边发现边连接。
3. `magnet.rs` 在所有来源和两轮查找之间按地址去重，最多尝试 128 个不同地址，同时最多 8 个节点任务、2 个元数据传输。`peer.rs` 通过 TCP 和 BEP 10 协商 BEP 9 的 `ut_metadata`，按 16 KiB 分块请求。各来源独立组装，限制大小并校验块索引、长度和完整 `info` 的 SHA-1。首个校验成功的结果由 Tauri 以二进制返回。
4. 整次解析最多等待 60 秒。成功、取消或超时会结束查找并关闭连接。客户端不发送媒体分片请求、不监听入站连接、不做种。

如果扩展握手给出了有效的 `ut_metadata` 编号但缺少 `metadata_size`，`peer.rs` 先只请求第 0 个元数据块。响应中的 `total_size` 必须在 1 字节到 8 MiB 之间。验证块编号和长度后直接复用首块，只请求剩余块，仍须通过完整 SHA-1 校验。已声明但无效的大小直接拒绝。

`magnet.ts` 接收 `discovering`、`connecting`、`metadata` 三阶段进度，`MagnetPanel.vue` 显示轮次、回复数、候选数和接收进度。100% 只在校验成功后上报。进度按单个来源的元数据计算，不含节点发现、并发重试等流量。

### 取消和重试

`App.vue` 以递增的 `epoch` 标记异步操作，切换资源或取消后忽略过期的文件读取、进度和结果。`lib.rs` 的 `Active` 只保存一个请求 ID 和一次性信号发送端。新请求替换旧发送端，`cancel_magnet` 只清除 ID 匹配的请求。失败或取消后，前端在内存中保留原链接供重试，重试创建新请求。

## 网络边界与故障定位

- `discovery.rs` 使用带只读标志的随机目标 `find_node` 引导，再以 `get_peers` 查找分享者，不发送 `announce_peer`。首轮没有可用地址时重新引导。首轮有地址但所有候选在系统路由下均失败时，若时间和地址额度允许，也会补查新节点。两种情况共用最多两轮的限制，每轮最多 12 秒，补查不再向 Tracker 发送 announce。
- `tracker.rs` 对给定 Tracker 执行一次 announce，验证地址并过滤返回的节点。HTTP(S) 客户端禁用应用层代理和重定向，固定已验证的目标地址。UDP 校验事务 ID。`bencode.rs` 只解析有上限的网络控制消息，与前端目录解析分开。
- `net.rs` 过滤不可信 IPv4 目的地址，仅对 DNS 结果保留 TUN 的 `198.18.0.0/16` 映射例外。测试和 `local-fixtures` 只允许回环目的地址，关闭公网 DHT 和 Tracker 域名解析。

`diagnostics.rs` 汇总本次 DHT 轮次和回复数、Tracker 有效回复数和链接中的可用 Tracker 数、去重后的候选地址数。系统路由和直连按原因分别统计连接、握手、接收和校验等失败次数。有效回复可能不含分享者，不能据此推断在线人数。失败时 `magnet.ts` 检查计数格式，交给 `MagnetPanel.vue` 展示。诊断不记录资源标识、地址、Tracker 凭据或对端提供的错误文本。

### BT 节点路由

Windows 和 Android 每次解析或重试都先走系统路由，包括系统 VPN 或 TUN。客户端没有显式 HTTP 或 SOCKS5 代理配置。「失败后尝试直连」默认关闭，开启后跨提交、重试和重启保留。前端在提交或手动重试时读取设置，修改设置不改变进行中的请求。进度消息的 `direct` 表示当前阶段是否正在直连。

开启直连重试后，已有候选地址但尚未开始传输元数据时，系统阶段最多用 45 秒。已开始的传输可继续使用剩余时间。系统阶段失败且仍有时间时，只对已尝试的地址直连重试一轮，最多 15 秒，不超过 60 秒总时限。取消会结束整次请求。

直连重试只绑定 BT 节点 TCP 套接字。绑定失败不换出口。DNS、DHT 和 Tracker 始终使用系统路由，直连重试不再执行节点发现。

- Windows 的 `direct.rs` 读取 IPv4 默认路由，按路由和接口成本选择物理 Wi-Fi 或以太网卡，用 `IP_UNICAST_IF` 和源地址绑定。
- Android 的 `android_direct.rs` 通过 JNI 读取 `ConnectivityManager`。仅当默认网络为 VPN 时，才筛选系统允许使用且通过联网验证的非 VPN 网络。优先选非计费网络，只有 VPN 单独报告蜂窝传输时才考虑移动网络。无法确定合适的网络时放弃直连。连接前用 `android_setsocknetwork` 绑定单个套接字，不请求新网络，不更改进程默认网络。

## 构建入口

`vite.config.ts` 将生产前端写到 `dist/`，`src-tauri/tauri.conf.json` 指定前端构建命令、资源路径、窗口和内容安全策略。离线模式将脚本、样式与资源内联到 `portable/index.html`。`portable/open.js` 仅供双击源码根目录的 `index.html` 时跳转，分发单文件无需附带。具体命令见 [开发指南](DEVELOPMENT.md)。
