# FramePeek · 帧览

**v0.2.7（未发布）** 帧览在 Windows 和 Android 上通过 [whatslink.info](https://whatslink.info/) 查询磁力链接的资源摘要。应用内显示名称、总大小、文件数量和类型。服务不提供逐文件目录，帧览也不连接 BT 节点、读取或上传种子文件。

## 查询摘要

1. 在客户端粘贴磁力链接。支持含有效 v1 `btih` 的链接，包括混合链接。标识可用 40 位十六进制或 32 位 Base32 表示。暂不支持纯 v2 链接。
2. 点击「查询」。仅粘贴不会发起请求。单次查询最多等待 15 秒，可以取消。
3. 查看标有来源的在线摘要。**摘要未经种子校验，不能证明资源可下载。** 即使服务只报告一个文件，资源名也可能是文件夹名。
4. 使用「清除结果」关闭摘要。查询失败或取消后，可手动重试。服务可能未收录资源，也有匿名查询配额。

### 隐私与安全

每次查询只向固定的 HTTPS 接口发送包含 v1 资源标识的最小磁力链接。**服务商可见资源标识和出口 IP，可能保留查询记录**，详见[服务商隐私政策](https://whatslink.info/privacy-policy)。取消和清除无法撤回已发送的请求。

帧览不发送链接中的显示名、Tracker、指定节点或凭据，不跟随重定向，不加载在线截图或媒体。查询记录不写入本机历史。应用只保存主题和示例取帧范围。

![桌面端的查询入口和内置示例](docs/desktop.png)

<details>
<summary>查看手机端的在线摘要和内置示例（合成数据）</summary>

<img src="docs/mobile-summary.png" alt="在线摘要" width="320"> <img src="docs/mobile.png" alt="内置示例" width="320">

</details>

## 获取试用版

登录 GitHub，打开 [FramePeek CI](https://github.com/zyzmlwxy/FramePeek/actions/workflows/ci.yml)，选择对应提交的成功运行，在页面底部的 **Artifacts** 下载并解压。请核对分支和提交，只运行可信来源的构建。产物保留 14 天，不会自动发布 Release。

| 产物 | 使用方式 |
| --- | --- |
| `FramePeek-v0.2.7-windows-x64.exe` | 在 Windows 10/11 x64 直接运行，系统需要 [WebView2 运行时](https://developer.microsoft.com/microsoft-edge/webview2/) |
| `FramePeek-v0.2.7-android-arm64-debug.apk` | 仅供 ARM64 设备调试，使用临时调试签名，跨次构建可能无法覆盖安装 |
| `FramePeek-v0.2.7-offline.html` | 单独保存并用浏览器打开，仅体验内置示例 |

## 内置示例

客户端和离线 HTML 都包含山湖示例。可以展开文件夹、搜索文件、按类型筛选，选择示例照片查看插画，或点击示例视频的时间轴切换画面。设置中的模拟取帧范围仅用于演示。

**真实查询不会生成示例文件树、缩略图或视频帧。** 离线 HTML 和普通浏览器中的开发页面只展示示例，没有磁力查询或本地文件入口。

## 从源码运行

网页开发需要 Node.js 24 和 pnpm 11.25.0。在仓库根目录运行以下命令，开发服务器默认使用端口 1420。

```sh
pnpm install --frozen-lockfile
pnpm dev
```

运行 `pnpm portable` 可生成单文件 `portable/index.html`，可单独复制并双击打开。客户端共用 Rust、Tauri 2 和 Vue 3 前端，具体配置见[开发指南](docs/DEVELOPMENT.md)。

- [架构与模块职责](docs/ARCHITECTURE.md) · [测试指南](docs/TESTING.md) · [后续计划](docs/ROADMAP.md)
- [开发约定](AGENTS.md) · [变更记录](CHANGELOG.md) · [前端第三方组件许可](THIRD_PARTY_NOTICES.txt)
