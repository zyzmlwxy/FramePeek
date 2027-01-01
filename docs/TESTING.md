# 测试指南

## 默认检查

按 [开发指南](DEVELOPMENT.md) 初始化，在仓库根目录执行。只使用合成数据、模拟 IPC 和本地回环 HTTP 服务，不向在线服务发送任何标识。依赖安装和平台工具下载需要联网。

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

## 回归场景

| 验证点 | 方法和预期 |
| --- | --- |
| 输入校验 | 使用合成的十六进制和 Base32 标识，覆盖含 v1 标识的混合链接、纯 v2、无效值和超长输入。无效输入不能触发查询 |
| 请求范围 | 在模拟 IPC 下粘贴含 `dn`、`tr`、`x.pe` 的合成链接。提交前不查询，提交后只向 `lookup_online` 传标识和请求 ID。检查 HTTP 查询参数只含规范化的 v1 最小磁力链接 |
| 响应安全 | 模拟文件夹、单文件、缺失字段、异常数值、控制字符和包含 HTML 的名称。按文本展示，不能生成目录、执行脚本或自动加载截图 |
| 失败与流量限制 | 回环服务模拟未收录、限流、跳转、非 JSON 响应、异常 JSON、停滞及超长响应。验证 15 秒超时和摘要 128 KiB 上限，不跟随重定向，不自动重试，错误提示不泄露请求地址或原文 |
| 截图地址与内容 | 混合同站、异站、重复、明文和无效地址，验证只保留前 12 个合规且不重复的地址。检查图片格式、2 MiB 限制和[像素上限](ARCHITECTURE.md#按需截图)。拒绝跳转、SVG 和伪造的图片类型 |
| 按需加载 | 用模拟 IPC 返回截图数量。点击编号前无图片请求，点击后按索引加载。检查放大、关闭、收起和缓存复用。无截图或图片损坏时仍能查看有效摘要 |
| 截图取消与重试 | 快速切换截图、取消、重试或开始新查询。迟到的图片不得覆盖当前结果，旧的查询 ID 和越界索引不能发起图片请求 |
| 取消与清除 | 取消查询后主动重试，确保请求 ID 更新。较早的结果不得覆盖当前结果。清除结果和切换示例后不显示上次查询内容 |
| 升级与隐私 | 模拟旧版 BT 和直连设置，确认既无相关入口也不触发旧命令。检查拖入文件不会读取、上传或跳转。查询前后比较浏览器存储，确认未保存链接、标识和结果 |
| 示例与离线 | 桌面和手机宽度下断网打开单文件 HTML，检查文件树、搜索、筛选、时间轴和主题。页面没有真实查询或本地文件入口，不产生额外网络请求 |

## 测试边界

- `tests/media.test.mjs` 检查输入和示例逻辑。`tests/portable.mjs` 在断网浏览器中分别检查离线页面和模拟原生 IPC。模拟接口无法证明某条资源已收录、截图存在或图片地址仍有效。
- `cargo test --lib` 覆盖原生请求构造、响应过滤、超时和取消。回环测试使用本地 HTTP 服务，生产查询必须使用固定 HTTPS 接口。回环测试无法验证实际公网证书链和服务可用性。
- `pnpm tauri dev --features local-fixtures` 禁用公网摘要查询和截图加载。仅在单独授权后才可进行真实服务测试，按授权范围和次数执行。测试、日志、问题报告和截图不得包含用户的真实资源信息。
- Windows 构建检查 PE 文件及 x64 机器类型。Android 的 `scripts/verify-apk.sh` 校验签名、ZIP 完整性、权限、DEX 和 ELF64 AArch64，并输出 SHA-256。平台构建通过不代表已验证真机安装、操作和网络表现。

手动验收时记录平台、版本、触发步骤和脱敏后的实际结果。遇到回环绑定权限、浏览器策略或云端网络限制时，记录环境限制并在允许该操作的环境复查。
