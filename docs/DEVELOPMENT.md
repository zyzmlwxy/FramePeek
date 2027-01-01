# 云端开发与构建

## 从干净检出开始

推荐使用 Ubuntu 24.04 x64 云端主机。用普通用户在仓库根目录执行脚本，系统包安装需要 root 或 sudo。首次安装需要访问 Ubuntu 软件源、Node.js、npm、Rust 和 crates.io，Android 还需要 Google、Gradle 和 Maven 仓库。

```bash
git clone --branch main https://github.com/zyzmlwxy/FramePeek.git
cd FramePeek
git switch -c task/my-change
bash scripts/setup-cloud.sh
source scripts/env.sh
```

`setup-cloud.sh` 可重复运行。它调用 [Linux 依赖脚本](../scripts/install-linux-deps.sh) 安装编译工具、WebKitGTK 4.1、OpenSSL、AppIndicator 等组件，复用 Node.js 24 或下载经 SHA-256 校验的 Linux x64 包，安装 `package.json` 指定的 pnpm 11.25.0、Rust stable、rustfmt 和 Clippy。前端使用 `pnpm install --frozen-lockfile`，Rust 使用 `cargo fetch --locked`。Tauri 2 CLI 来自项目依赖，无需全局安装。缺少系统 Chrome 或 Chromium 且未指定 `CHROME_PATH` 时，脚本会下载 Playwright 的无头 Chromium 供离线回归使用。

- 新终端只需再次执行 `source scripts/env.sh`。脚本不修改登录配置，Node 和 pnpm 的安装位置在用户目录下。
- 镜像已有系统包时可加 `--skip-system`。缺少 sudo 和 WebKitGTK 时，可在宿主机用该参数开发前端，在有系统包的 Ubuntu 容器或 Actions 的 Rust 任务中跑原生检查。`pkg-config --modversion webkit2gtk-4.1` 可确认环境。
- 运行 `pnpm dev` 在浏览器中体验内置示例。桌面联调用 `pnpm tauri dev --features local-fixtures`，需要图形会话。此特性禁用公网摘要、截图和 GitHub 更新请求。用 `pnpm portable` 和 `pnpm test:portable` 在模拟 IPC 下验证截图授权与更新交互，见[测试指南](TESTING.md)。交付构建使用默认特性。
- 保留 `pnpm-lock.yaml` 和 `src-tauri/Cargo.lock`。升级依赖时检查实际锁文件差异，重新验证网页、Windows 和 Android。Rust stable 会滚动更新，Runner 与 SDK 补丁也可能变化，排查时记录日志中的工具版本。

## 平台构建

### 网页

`pnpm build` 输出嵌入客户端的 `dist/`。运行 `pnpm portable` 后只需分发 `portable/index.html`，同目录的 `open.js` 仅供源码首页跳转。运行 `pnpm test:portable` 检查单文件在断网状态下的行为。

### Windows 10/11 x64

优先使用 Windows Runner。自行在 Windows 云主机复现时需安装 Visual Studio C++ Build Tools、Windows SDK、WebView2、Rust stable MSVC、Node.js 24 和 pnpm 11.25.0。先安装锁定的前端依赖，再运行以下命令。

```powershell
pnpm install --frozen-lockfile
pnpm tauri build --ci --no-bundle --target x86_64-pc-windows-msvc -- --locked
```

输出为 `src-tauri/target/x86_64-pc-windows-msvc/release/framepeek.exe`。已有 `CARGO_TARGET_DIR` 时从该目录查找目标三元组。Tauri 在编译前运行 `pnpm build`，前端嵌入 EXE，无需分发 `dist/` 或生成安装器。

### Android ARM64

```bash
bash scripts/setup-cloud.sh --android
source scripts/env.sh --android
pnpm tauri android init --ci --skip-targets-install
bash scripts/build-android.sh
find src-tauri/gen/android/app/build/outputs/apk -name '*-debug.apk' -type f
```

- 使用带 `javac` 的 JDK 21。环境脚本依次检查 `JAVA_HOME`、PATH 和发行版安装的 JDK 21。找不到合适的编译器时，脚本下载并校验 Temurin 21，安装到用户目录，使用 `--skip-system` 时也可运行。
- [Android 脚本](../scripts/setup-android.sh) 复用 `ANDROID_HOME`，默认为 `$HOME/Android/Sdk`。缺少命令行工具时下载并校验 Google 官方 Linux 包。首次运行按提示阅读并接受 SDK 许可，CI 自动处理所需组件的许可。
- Tauri 2.13.1 的库和应用模板分别使用 API 36 和 37。安装 Platform 36、37.0，Build Tools 36.0.0、37.0.0，platform-tools、NDK r29（29.0.14206865）和 Rust 目标 `aarch64-linux-android`。环境脚本设置 `NDK_HOME`。
- 首次检出或重新生成工程时运行 `android init`，之后用 `bash scripts/build-android.sh` 构建。对上面找到的 APK 执行 `bash scripts/verify-apk.sh 文件路径.apk`。不提交 `src-tauri/gen/`、Gradle 缓存、密钥或本机配置。
- [验收包构建脚本](../scripts/build-android.sh)临时加入调试清单、安装桥接类和 FileProvider 配置，构建结束后清理。已有同名文件时停止，避免覆盖。直接运行 Tauri 构建命令会缺少这些配置。
- 验收包仅声明 `INTERNET` 和 `REQUEST_INSTALL_PACKAGES` 两项系统权限，禁用明文网络流量。后者用于请求系统安装更新，仍需用户确认。FileProvider 只允许共享应用内部缓存的 `updates/` 子目录。
- 在 Windows 上交叉构建 Android 时，如 NDK 链接报 `cannot find version script` 并出现乱码，改用纯英文的仓库和编译缓存路径，或为该 PowerShell 会话指定英文路径的 `CARGO_TARGET_DIR`。

## 自动化交付

[FramePeek CI](../.github/workflows/ci.yml) 在向 `main` 提交 PR、更新 PR 和推送到 `main` 时运行。同一 PR 的新提交会取消旧运行。工作流进入默认分支后，可从 [Actions](https://github.com/zyzmlwxy/FramePeek/actions) 选择 **FramePeek CI → Run workflow** 和待验证分支。

四个任务并行运行。前端任务检查版本一致性、类型、单测、两种网页构建与离线交互。Linux 检查 Rust 格式、Clippy 和回环 HTTP 测试。Windows 额外运行平台单测并检查 x64 PE，Android 自动初始化工程并校验 APK。只读仓库内容，缓存 pnpm、Cargo 和 Gradle 依赖。每个构建任务只上传该平台的单个文件，下载方式见 [README](../README.md#获取试用版)。验证通过后按 PR 流程审查合并。

## 更新包要求

CI 只上传 Actions Artifacts，不创建 Release。维护者可按[项目约定](../AGENTS.md)手动预发布测试版。正式发布须单独确认。更新使用本仓库的 GitHub Releases，草稿对两个渠道均无效。

- **测试版** 使用 `vX.Y.Z-beta` 标签，在 GitHub 中标记为预发布（Pre-release）。
- **正式版** 使用 `vX.Y.Z` 标签，不勾选预发布。

只有测试版的 Git 标签带 `-beta`。前端、Cargo、Tauri、Android 的 `versionName` 和附件名统一使用数字版本 `X.Y.Z`。每次发布需递增版本，包括从测试版转为正式版。例如，测试版 `v0.3.1-beta` 的用户可以升级到 `v0.3.2`，不能覆盖安装 `v0.3.1`。附件直接上传单个文件，大小为 1 字节到 128 MiB。

| 平台 | 固定附件名 |
| --- | --- |
| Windows x64，两个渠道 | `FramePeek-vX.Y.Z-windows-x64.exe` |
| Android ARM64，测试版 | `FramePeek-vX.Y.Z-android-arm64-debug.apk` |
| Android ARM64，正式版 | 优先 `FramePeek-vX.Y.Z-android-arm64.apk`，该文件名不存在时才查找 `FramePeek-vX.Y.Z-android-arm64-debug.apk` |

GitHub API 必须返回上传完成的附件、匹配的下载地址、准确字节数和形如 `sha256:…` 的 `digest`。摘要可检查下载完整性，不能独立验证发布者身份。Windows 更新依赖 GitHub 仓库及发布权限安全。

Android 覆盖更新要求同包名、同签名且 `versionCode` 递增。测试版要沿用同一签名密钥，上传前执行 `bash scripts/verify-beta-apk.sh 已信任的旧版.apk FramePeek-vX.Y.Z-android-arm64-debug.apk`，检查证书集合、包名、架构以及递增的版本名和版本号。Actions 每次使用临时调试签名，不能直接拿来给已有测试用户升级。正式分发前需确定长期签名方案，并为正式构建加入与调试包等效的安装桥接和权限配置。密钥不得入库。

### 手动预发布测试版

在干净的云端检出中使用 GitHub CLI、jq、unzip、Node 和已配置的 Android 工具链。在仓库外准备已信任的上版测试 APK、从本次提交构建的同签名新版 APK、该提交成功运行的 Windows x64 Artifact 原始 ZIP 和面向用户的更新说明。使用对应的 Actions 运行 ID。

```sh
bash scripts/publish-beta.sh "$RUN_ID" "$PREVIOUS_APK" "$NEW_APK" "$WINDOWS_ZIP" "$NOTES"
```

默认仅校验，脚本会读取 GitHub 上的运行记录和归档摘要。核对内容后，根据环境选择一种方式。所有参数都沿用上面的命令，只在末尾追加选项。

- **云端分步上传**。先用 `--stage` 创建预发布草稿。脚本将已验签、允许公开的 APK 暂存为 GitHub 文件对象，核对对象 ID 后推送 `beta-draft/…` 临时分支。APK 不进入提交历史。仅限可公开的文件，绝不能上传密钥。等待[附件任务](../.github/workflows/attach-beta.yml)成功，在原提交上使用 `--finish` 再次核验并公开。确认发布完成后可清理本次临时分支。
- **本地直接上传**。在 GitHub CLI 可对 `uploads.github.com` 认证的环境下使用 `--publish`，一次完成草稿、附件和公开步骤。

附件任务只在维护者新建指定格式的分支时启动。它使用当前任务的 GitHub 令牌读取 CI 归档并写入预发布草稿，不检出或运行仓库代码，不公开草稿。常规 PR 检查仍为只读。Android 包需通过本地同签名校验，不能替换为临时签名的 CI 包。

脚本在公开前后检查附件名称、大小、地址、SHA-256 和上传状态。草稿可以使用 GitHub 临时路径，公开后必须使用版本标签地址。中断后先检查已有草稿和标签，不要覆盖标签或重复创建。发布后复核[测试版列表](https://api.github.com/repos/zyzmlwxy/FramePeek/releases?per_page=30)、两个下载地址及正式版渠道，确保只新增非 Latest 的 Pre-release。
