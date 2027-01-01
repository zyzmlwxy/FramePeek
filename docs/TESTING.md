# 测试指南

## 默认检查

按 [开发指南](DEVELOPMENT.md) 初始化，在仓库根目录执行。只使用合成数据和本地回环节点，不需要真实磁力或种子。依赖安装和平台工具下载需要联网。

```bash
pnpm install --frozen-lockfile
pnpm typecheck
pnpm test
pnpm build
pnpm portable
pnpm test:portable
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --locked --manifest-path src-tauri/Cargo.toml --lib --tests -- -D warnings
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib
git diff --check
```

`pnpm test` 运行 Node 单测。`pnpm test:portable` 在生成 HTML 后单独执行，需要 Chrome 或 Chromium。可用 `CHROME_PATH` 指定可执行文件，Linux 缺少系统浏览器时可运行 `pnpm exec playwright-core install --only-shell chromium`。浏览器策略若禁止 `file://`，记录拦截原因并在 Actions 检查启动结果。通过 HTTP 加载无法证明文件可直接打开。

## 覆盖范围

| 验证点 | 对应测试与预期 |
| --- | --- |
| 磁力输入 | `tests/media.test.mjs`、`magnet.rs` 检查十六进制、Base32、混合、无效和超长输入。纯 v2 可以显示标识，原生解析拒绝 |
| 本地种子和磁力元数据 | `tests/torrent.test.mjs` 检查单文件、多文件、中文、混合与 v2 文件树、危险路径、畸形输入和资源上限 |
| DHT | `discovery.rs` 模拟引导和查询节点，分别覆盖首轮成功、第二轮成功、两轮均无分享者及无响应。无响应测试确认引导节点实际收到了两轮请求 |
| Tracker 与地址策略 | `tracker.rs`、`net.rs` 检查 HTTP 和 UDP 回环交互、响应上限、拒绝重定向、事务 ID、DNS 禁用和地址过滤。未覆盖真实 HTTPS 证书链 |
| 节点协议 | `src-tauri/src/tests.rs` 检查握手、乱序元数据块、哈希不符、超限、取消后断开、同链接重试和过期取消。模拟节点逐帧断言只请求元数据，额外请求使测试失败 |
| 失败后重试 | `src-tauri/src/tests.rs` 为 `resolve_with` 注入模拟路由，两个阶段都使用回环地址。覆盖未授权、无候选、部分节点失败但其他节点成功、复用候选、无可用直连网络、重试哈希不符和重试中取消 |
| 离线与交互 | `tests/portable.mjs` 只复制一个 HTML 到空目录，断网后从文件启动。检查 1230×830 双栏、360×800 单栏、示例时间轴、离线磁力摘要、本地种子与真实文件占位。模拟客户端 IPC 检查路由选择、取消与重试 |
| Windows 网卡 | `direct.rs` 只在 Windows 编译。默认检查物理和虚拟网卡筛选。真实网卡绑定检查默认忽略，需可用的物理 Wi-Fi 或以太网及 IPv4 默认路由 |
| Android 网络 | `android_direct.rs` 用合成网络状态检查底层网络选择，包括多网络冲突、蜂窝网络和无效句柄。JNI、VPN 策略与套接字绑定需真机验证 |

原生测试和回环集成测试都包含在 `cargo test --lib`。需要单独验证 Windows 套接字绑定时可在具备条件的 Windows 测试机执行下列命令，它只检查本地路由与套接字，不连接公网节点。

```powershell
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib binds_physical_interface_without_connecting -- --ignored
```

## 目录获取回归

使用合成 `info` 字典、回环 DHT、Tracker 和 TCP 节点，检查一次解析中的请求顺序与诊断。

1. 让首轮返回无法完成握手的候选，第二轮同时返回旧地址和可用的新地址。验证系统路由只连接新地址并取得校验通过的目录，Tracker 只收到一次 announce。若首轮已成功或用户取消，不应继续补查。
2. 让节点声明有效 `ut_metadata` 但省略 `metadata_size`。确认客户端先只请求第 0 个元数据块，复用该块并完成校验。再模拟错误块号、缺失或超限的 `total_size` 及哈希不符，确认不接受错误目录、不请求媒体分片。
3. 分别模拟有效空回复、无响应、连接失败和校验失败。核对 DHT 轮次及回复数、Tracker 有效回复数与总数、跨轮去重后的候选地址数，以及系统路由和直连各自的失败原因计数。诊断文本不得回显链接、哈希、地址或 Tracker 凭据。
4. 在 `src-tauri/src/tests/recovery.rs` 模拟两轮都只有同一个地址、系统握手中断、直连只返回第 1 块（从 0 编号）。确认客户端在原连接上只补发第 0 块请求，收到后正常校验并关闭连接。
5. `src-tauri/src/peer/tests.rs` 使用实际计时验证静默节点最多收到一次补发，区分大小未知、大小已知和已有完整块三种超时。分段发送长度字段或帧体，跨过 4 秒仍应读完原帧。验证补发使用更新后的扩展编号，过多、冲突或未补发的重复块被拒绝。
6. 模拟元数据传输中断。分别验证保留乱序块后重连、首块前断线、扩展编号变化、声明大小冲突、重连等待中取消和双路由共用一次机会。恢复只能串行请求缺少的块。通过模拟 IPC 检查重连时保留 0 块、多块及无效字段的展示。
7. 在单个 DHT `values` 列表项中拼接多个 IPv4 地址。确认不拆分 18 字节及其倍数的歧义数据，不截取残缺项，仍过滤私网、重复地址和零端口。

## 直连验收

用 `cargo test --lib` 中的合成链接和回环节点验证重试逻辑，用浏览器模拟 IPC 验证设置。`local-fixtures` 隐藏直连选项并禁止绑定真实网卡，实际出口需在受控测试设备另行验证。不要使用用户链接，不要把标识交给第三方服务。

1. 两端「失败后尝试直连」默认关闭。开启后分别提交新链接、取消再重试、重启客户端，确认设置保留。取消勾选后重新启动应保持关闭。切换设置只影响新请求。
2. 两端输入框下均无手动直连入口。即使开启「失败后尝试直连」，提交新链接和点击「重试」也应先走系统路由。离线网页不提供直连设置。
3. 首次成功、没有候选地址、未开启设置或取消时，确认不进入直连重试。开启且系统路由失败时，只对已尝试地址再试一轮，检查直连阶段没有 DHT 或 Tracker 查询，没有媒体请求。直连重试最多 15 秒，总计不超过 60 秒。直连中取消应关闭连接，后续回调不得改变新请求的状态。
4. 在 Windows TUN 和 Android VPN 测试机上核对实际网络出口与进度。Android 分别检查未启用 VPN、系统允许直连、系统禁止绕过 VPN 和底层网络不可用的行为。绑定失败时应结束直连，不得改用其他出口。保留系统网络设置，记录平台、网络类型和脱敏结果。

## 网络与平台限制

- Rust 单测自动关闭公网查找。联调客户端时使用 `pnpm tauri dev --features local-fixtures`，仅使用字面回环 IP。交付构建保持默认特性。禁止将用户资源标识、链接或 Tracker 凭据写入测试、日志和问题报告。
- DHT 回环测试需要绑定 `127.0.0.1` 和 `127.0.0.2` 的 UDP 端口。遇到权限拒绝或超时先记录平台、错误和可用的回环地址，换到允许回环的 Runner 复查。公网 UDP、P2P 连通性与本地协议测试分别判断，不用真实用户链接探测。
- Windows 产物检查 PE 签名和 AMD64 机器类型。Android 由 `scripts/verify-apk.sh` 检查 APK 签名、ZIP 文件完整性、清单中的 `INTERNET` 和 `ACCESS_NETWORK_STATE` 权限、DEX、原生库及 ELF64 AArch64，并输出 SHA-256。构建检查不覆盖 Windows TUN、真机交互或 Android 安装兼容性。
- 平台手测时先离线打开合成种子，核对搜索、筛选、折叠、切换主题、手机窄屏及旋转。选择真实文件只应出现文件信息或定位提示，示例画面只在内置示例中出现。记录平台、提交和实际结果。未经明确授权不做公网 BT 测试。
