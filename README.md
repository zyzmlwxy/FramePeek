# FramePeek · 帧览

面向 Windows 和 Android 的磁力链接与 BT 种子预览工具。目标是先看文件目录，再按需查看图片或选定时间的单帧画面。

**v0.1.0 是离线界面原型。** 可以读取本地种子目录。示例中的山湖画面由 Canvas 绘制，当前版本没有接入 BT 节点、下载器或视频解码器。

![帧览桌面端的文件树和时间轴示例](docs/desktop.png)

## 试用界面

已有离线版时，直接双击 `portable/index.html` 即可。这个文件可以单独复制，使用时无需启动服务器。首次下载源码后，先按下方说明安装依赖并运行 `pnpm portable`。生成后，双击项目根目录的 `index.html` 也会自动打开离线版。修改源码后请重新构建，或用 `pnpm dev` 实时预览。

- 选择示例视频后，点击时间轴或拖动后松开，查看所选位置的画面。点击百分比刻度可以直接跳转。
- 点击「前后 5 秒」切换模拟取帧范围，可选前后各 2、5、15 秒。首尾位置会自动截断。
- 点击示例照片查看图片，使用预览区右上角的按钮放大或切换文件。
- 使用「打开种子」选择本地 `.torrent` 文件，也可以在电脑上拖入。支持文件名搜索、按类型筛选和折叠目录。
- 粘贴磁力链接只会在本机识别名称和哈希。没有向第三方查询资源的功能。

<details>
<summary>手机布局</summary>

<img src="docs/mobile.png" width="360" alt="手机宽度的界面预览">

</details>

## 本地数据

只读取用户选中的种子元数据，单文件上限为 8 MiB。优先解析 v1 文件列表，也支持混合种子和基本的 v2 文件树。文件名按 UTF-8 解码，无法安全显示的路径可能会被跳过。目录信息不能用来判断种子是否完整或资源是否可用。

应用只在本机保存主题和模拟取帧范围。输入的链接和目录不写入使用历史。

## 运行与构建

前端使用 Vue 3、TypeScript 和 Vite。Windows 与 Android 共用 Rust 和 Tauri 2 入口。准备 Node.js 24、pnpm 11 及目标平台的 [Tauri 工具链](https://v2.tauri.app/start/prerequisites/)。

```sh
pnpm install --frozen-lockfile
pnpm test
pnpm dev
```

| 目标 | 命令 | 输出 |
| --- | --- | --- |
| 单文件离线界面 | `pnpm portable` | `portable/index.html` |
| Windows 开发 | `pnpm tauri dev` | 本机窗口 |
| Windows 可执行文件 | `pnpm tauri build --no-bundle` | `src-tauri/target/release/framepeek.exe` |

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

1. 接入磁力元数据解析，验证浏览目录和打开视频时均未请求媒体分片。
2. 接入图片按需读取与缩略图缓存。
3. 用有时间码的测试视频验证按时长定位、分段取帧、取消请求和流量上限。

前端组件许可见 [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt)。
