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
| DHT | `discovery.rs` 模拟引导和查询节点，分别覆盖首轮成功、第二轮成功、两轮均无分享者及无响应。无响应测试确认引导节点实际收到了两轮请求。`magnet.rs` 核对诊断文案 |
| Tracker 与地址策略 | `tracker.rs`、`net.rs` 检查 HTTP 和 UDP 回环交互、响应上限、拒绝重定向、事务 ID、DNS 禁用和地址过滤。未覆盖真实 HTTPS 证书链 |
| 节点协议 | `src-tauri/src/tests.rs` 检查握手、乱序元数据块、哈希不符、超限、取消后断开、同链接重试和过期取消。模拟节点逐帧断言只请求元数据，额外请求使测试失败 |
| 离线与交互 | `tests/portable.mjs` 只复制一个 HTML 到空目录，断网后从文件启动。检查 1230×830 双栏、360×800 单栏、示例时间轴、离线磁力摘要、本地种子与真实文件占位。模拟 Windows IPC 检查直连默认关闭、提交复位、取消与重试 |
| Windows 网卡 | `direct.rs` 只在 Windows 编译。默认检查物理和虚拟网卡筛选。真实网卡绑定检查默认忽略，需可用的物理 Wi-Fi 或以太网及 IPv4 默认路由 |

原生测试和回环集成测试都包含在 `cargo test --lib`。同一套源码在 Windows 比 Linux 多运行一个网卡筛选测试，另有一个忽略项。需要单独验证 Windows 套接字绑定时可在具备条件的 Windows 测试机执行下列命令，它只检查本地路由与套接字，不连接公网节点。

```powershell
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib binds_physical_interface_without_connecting -- --ignored
```

## 网络与平台限制

- Rust 单测自动关闭公网查找。联调客户端时使用 `pnpm tauri dev --features local-fixtures`，仅使用字面回环 IP。交付构建保持默认特性。禁止将用户资源标识、链接或 Tracker 凭据写入测试、日志和问题报告。
- DHT 回环测试需要绑定 `127.0.0.1` 和 `127.0.0.2` 的 UDP 端口。遇到权限拒绝或超时先记录平台、错误和可用的回环地址，换到允许回环的 Runner 复查。公网 UDP、P2P 连通性与本地协议测试分别判断，不用真实用户链接探测。
- Windows 产物检查 PE 签名和 AMD64 机器类型。Android 由 `scripts/verify-apk.sh` 检查 APK 签名、ZIP 文件完整性、清单、DEX、原生库及 ELF64 AArch64，并输出 SHA-256。构建检查不覆盖 Windows TUN、真机交互或 Android 安装兼容性。
- 平台手测时先离线打开合成种子，核对搜索、筛选、折叠、切换主题、手机窄屏及旋转。选择真实文件只应出现文件信息或定位提示，示例画面只在内置示例中出现。记录平台、提交和实际结果。未经明确授权不做公网 BT 测试。
