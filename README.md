# FramePeek · 帧览

**v0.2.12（测试版）** 帧览在 Windows 和 Android 上通过 [whatslink.info](https://whatslink.info/) 查询磁力链接的资源摘要。应用内显示名称、总大小、文件数量和类型，默认预览服务提供的首张截图。服务不提供逐文件目录，帧览也不连接 BT 节点、读取或上传种子文件。

## 查询摘要和查看截图

1. 在客户端粘贴磁力链接。支持含有效 v1 `btih` 的链接，包括混合链接。标识可用 40 位十六进制或 32 位 Base32 表示。暂不支持纯 v2 链接。
2. 点击「查询」。仅粘贴不会发起请求。单次查询最多等待 15 秒，可以取消。
3. 查看标有来源的在线摘要。**摘要未经种子校验，不能证明资源可下载。** 即使服务只报告一个文件，资源名也可能是文件夹名。
4. 有截图时，帧览自动预览第一张，无需点编号。首次访问 **whatslink.link** 前会提示域名，点「允许并加载」后直接出图。授权仅本次查询有效。取消后保留摘要，想看时可以再点编号。
5. 点击图片放大，点击下方编号切换。其他图片不会提前下载。最多列出 12 张，每张限 2 MiB。**序号仅代表展示顺序，不能指定视频时间取帧。** 若没有可用截图，摘要下方会提示服务未提供、地址被拦截或格式异常。
6. 点击「清除结果」关闭摘要，清除截图缓存和本次授权。查询或图片加载失败时可手动重试。服务可能未收录资源，也有匿名查询配额。

### 隐私与安全

每次查询通过 HTTPS 发送仅含 v1 标识的磁力链接，省略显示名、Tracker、指定节点和凭据。**服务商可见资源标识和出口 IP，可能保留请求记录。** 可从 [Whatslink 首页](https://whatslink.info/) 进入 Privacy Policy。取消和清除无法撤回已发送的请求。

截图网站可见出口 IP 和图片路径，可能保留访问记录。帧览不跟随图片跳转，只在内存中缓存当前查询最近查看的 3 张截图，不下载原文件，不保存查询历史。

![桌面端首图自动预览（合成示例）](docs/desktop-summary.png)

<details>
<summary>查看手机端截图预览与双端内置示例（合成数据）</summary>

<img src="docs/mobile-summary.png" alt="在线摘要和截图预览" width="320"> <img src="docs/mobile.png" alt="内置示例" width="320">

![桌面端的查询入口和内置示例](docs/desktop.png)

</details>

## 获取试用版

**v0.2.12-beta** · [Android ARM64 安装包](https://github.com/zyzmlwxy/FramePeek/releases/download/v0.2.12-beta/FramePeek-v0.2.12-android-arm64-debug.apk) · [Windows x64 便携版](https://github.com/zyzmlwxy/FramePeek/releases/download/v0.2.12-beta/FramePeek-v0.2.12-windows-x64.exe) · [预发布说明](https://github.com/zyzmlwxy/FramePeek/releases/tag/v0.2.12-beta)

应用内更新使用[本项目的 GitHub Releases](https://github.com/zyzmlwxy/FramePeek/releases)。首次安装或从 v0.2.10 及更早版本启用测试版更新，需要手动安装带「检查测试版」入口的客户端。**Android 用户如需连续覆盖安装，请选择与已装测试包签名一致的 APK。**

如需验证某次构建，可登录 GitHub，打开 [FramePeek CI](https://github.com/zyzmlwxy/FramePeek/actions/workflows/ci.yml)，在对应提交的成功运行底部找到 **Artifacts**，下载并解压。请核对分支和提交，只运行可信来源的构建。产物保留 14 天，不会自动进入应用更新渠道。

| 产物 | 使用方式 |
| --- | --- |
| `FramePeek-v0.2.12-windows-x64.exe` | 在 Windows 10/11 x64 直接运行，系统需要 [WebView2 运行时](https://developer.microsoft.com/microsoft-edge/webview2/) |
| `FramePeek-v0.2.12-android-arm64-debug.apk` | 仅供 ARM64 设备调试。不同 Actions 运行使用的临时签名不同，无法相互覆盖安装 |
| `FramePeek-v0.2.12-offline.html` | 单独保存并用浏览器打开，仅体验内置示例 |

## 在客户端更新

打开「设置 → 应用更新」，按需选择渠道。每次都需手动检查。

| 渠道 | 检查和下载 | Android | Windows |
| --- | --- | --- | --- |
| 测试版 | 检查测试版 → 下载测试版 | 安装测试版 | 安装测试版并重启 |
| 正式版 | 检查更新 → 下载更新 | 安装更新 | 安装并重启 |

测试版可能不稳定。**两个渠道都只安装更高版本**，从测试版切回正式版需等待版本号更高的正式包。同版本不能互换，也不会自动降级。若所选渠道尚无公开版本，或缺少当前平台的安装包，帧览会提示原因。

确认渠道、版本和大小后再下载。检查和下载都可取消。更新包上限 128 MiB，通过大小和 SHA-256 校验后才可安装。仅在手动检查和下载时访问 GitHub，GitHub 可见出口 IP 和应用版本，不会收到磁力链接或资源标识。

- **Android** 如系统要求允许帧览安装应用，可授权后返回再点一次安装，最后在系统安装界面确认。包名、版本或签名不匹配时帧览会停止安装。
- **Windows** 请将便携 EXE 放在自己可写的目录。帧览会保留原文件名，在同目录的 `FramePeek-backup-*` 文件夹备份旧版。若替换或启动失败，帧览会尝试恢复。需要手动恢复时，关闭帧览，将备份中的 `previous.exe` 复制回原目录并还原文件名。

<details>
<summary>查看手机端的截图授权和应用更新入口（合成数据）</summary>

<img src="docs/mobile-consent.png" alt="首次访问 whatslink.link 时的授权提示" width="320"> <img src="docs/mobile-settings.png" alt="设置中的应用更新入口" width="320">

</details>

## 内置示例

客户端和离线 HTML 都包含山湖示例。可以展开文件夹、搜索文件、按类型筛选，选择示例照片查看插画，或点击示例视频的时间轴切换画面。设置中的模拟取帧范围仅用于演示。

离线 HTML 和普通浏览器中的开发页面只展示示例，没有磁力查询或本地文件入口。

## 从源码运行

网页开发需要 Node.js 24 和 pnpm 11.25.0。在仓库根目录运行以下命令，开发服务器默认使用端口 1420。

```sh
pnpm install --frozen-lockfile
pnpm dev
```

运行 `pnpm portable` 可生成单文件 `portable/index.html`，可单独复制并双击打开。客户端共用 Rust、Tauri 2 和 Vue 3 前端，具体配置见[开发指南](docs/DEVELOPMENT.md)。

- [架构与模块职责](docs/ARCHITECTURE.md) · [测试指南](docs/TESTING.md) · [后续计划](docs/ROADMAP.md)
- [开发约定](AGENTS.md) · [变更记录](CHANGELOG.md) · [前端第三方组件许可](THIRD_PARTY_NOTICES.txt)
