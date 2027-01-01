# FramePeek 开发约定

本文件适用于整个仓库。用简体中文沟通、编写界面文案和维护项目文档。

## 开始任务

- 以 [GitHub 仓库](https://github.com/zyzmlwxy/FramePeek) 为准。核对远端 `main`、当前分支、工作区改动和最近提交，保留已有修改。首次接手时通读 [README](README.md)、目录结构、依赖配置及源码。
- 在云端开发，使用任务分支和面向 `main` 的 Pull Request。不要强推或覆盖主分支，不依赖个人电脑、固定路径、代理端口或私有环境变量。
- 按 [开发指南](docs/DEVELOPMENT.md) 初始化。使用 Rust stable、Node.js 24 和 `package.json` 指定的 pnpm，保留 `pnpm-lock.yaml` 和 `src-tauri/Cargo.lock`。只在有意调整依赖或版本时更新锁文件。

## 实现边界

- 优先在 Rust 中实现 Windows x64 和 Android ARM64 共用的核心逻辑。平台差异隔离在小模块内。保留 Tauri 2、Vue 3、TypeScript、Vite 架构、中文界面风格和离线模式，避免无关重构。
- 当前真实资源只获取目录元数据。保持本地种子离线、磁力链接手动提交、请求可取消、元数据校验后展示。示例画面与真实内容明确区分。任何新增媒体读取都应由用户操作触发，并限制流量。
- Windows 和 Android 每次解析或重试都先走系统路由。「失败后尝试直连」由用户在设置中开启，默认关闭，跨提交、重试和重启保留，变更只影响新请求。
- 失败后直连只重试已尝试过的 BT 节点 TCP 连接，取消后不得继续。DNS、DHT 和 Tracker 仍走系统路由。不要修改系统网络设置、静默切换出口或自动添加 Tracker。
- 不记录用户链接、资源标识、Tracker 凭据或目录历史。未经明确授权，不做公网 BT 测试，不向第三方服务提交资源标识，不接入 whatslink.info。涉及隐私、第三方服务、付费服务、重大架构变更和正式发布时先征求项目负责人意见。

## 验证和交付

- 按 [测试指南](docs/TESTING.md) 运行前端、生产构建、单文件 HTML、Rust 格式、Clippy 和单元测试。协议回归用合成数据和回环节点，客户端联调用 `local-fixtures`，交付包使用默认特性。平台构建交给 GitHub Actions。
- 检查实际 Git 差异和待提交文件，执行 `git diff --check`。不要提交个人信息、密钥、令牌、真实种子、构建产物、缓存或生成的 Android 工程。CI 使用最小权限，只上传指定产物，不自动发布 Release。
- 在 PR 中列出变更、实际测试结果、产物和未验证项。区分平台或网络限制与代码故障，区分构建验证与真机验证。
- 随变更更新相应的使用说明、[架构](docs/ARCHITECTURE.md)、开发及测试指南、[路线图](docs/ROADMAP.md) 和 [变更记录](CHANGELOG.md)。未发布内容记入 Unreleased。调整版本时核对前端、Cargo、Tauri 配置、界面版本、BT peer ID 前缀和产物命名。
