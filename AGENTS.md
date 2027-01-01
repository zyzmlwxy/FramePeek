# FramePeek 开发约定

本文件适用于整个仓库。用简体中文沟通、编写界面文案和维护项目文档。

## 开始任务

- 以 [GitHub 仓库](https://github.com/zyzmlwxy/FramePeek) 为准。核对远端 `main`、当前分支、工作区改动和最近提交，保留已有修改。首次接手时通读 [README](README.md)、目录结构、依赖配置及源码。
- 在云端开发，使用任务分支和面向 `main` 的 Pull Request。不要强推或覆盖主分支，不依赖个人电脑、固定路径、代理端口或私有环境变量。
- 按 [开发指南](docs/DEVELOPMENT.md) 初始化。使用 Rust stable、Node.js 24 和 `package.json` 指定的 pnpm，保留 `pnpm-lock.yaml` 和 `src-tauri/Cargo.lock`。只在有意调整依赖或版本时更新锁文件。

## 实现边界

- 优先在 Rust 中实现 Windows x64 和 Android ARM64 共用的核心逻辑。平台差异隔离在小模块内。保留 Tauri 2、Vue 3、TypeScript、Vite 架构、中文界面风格和离线模式，避免无关重构。
- Windows 和 Android 只在用户主动查询、选择截图或重试时通过 HTTPS 请求 whatslink.info 的固定接口。不得自研 BT 解析、访问节点、读取或上传种子文件。普通网页和离线 HTML 只展示内置示例。
- 提交前说明服务商可见资源标识和出口 IP。查询摘要时只发送规范化的 v1 `btih` 最小磁力链接，不附带名称、Tracker、指定节点或凭据。保留证书校验、超时和响应大小限制。禁止跳转、自动重试、访问用户输入的网址或执行远程脚本。
- 截图仅限当前摘要返回的同站 HTTPS 图片，由 Rust 按[架构说明](docs/ARCHITECTURE.md#按需截图)检查地址、格式、大小和尺寸。前端按序号请求，不接收远程地址、不预加载、不写盘。
- 在线摘要注明来源和未校验状态，不生成文件树。示例与真实结果分开。支持取消和清除结果，过期请求不得覆盖新结果。
- 不记录用户链接、资源标识或在线响应。产品接入授权不涵盖开发测试。自动化测试只用合成数据、模拟 IPC 和回环服务。真实对外查询、扩大数据范围或新增服务商需单独授权。涉及隐私、付费服务、重大架构变更和正式发布时先征求项目负责人意见。

## 验证和交付

- 按 [测试指南](docs/TESTING.md) 运行前端、生产构建、单文件 HTML、Rust 格式、Clippy 和单元测试。客户端联调用 `local-fixtures`，交付包使用默认特性。平台构建交给 GitHub Actions。
- 检查实际 Git 差异和待提交文件，执行 `git diff --check`。不要提交个人信息、密钥、令牌、真实种子、构建产物、缓存或生成的 Android 工程。CI 使用最小权限，只上传指定产物，不自动发布 Release。
- 在 PR 中列出变更、实际测试结果、产物和未验证项。区分平台或网络限制与代码故障，区分构建验证与真机验证。
- 随变更更新相应的使用说明、[架构](docs/ARCHITECTURE.md)、开发及测试指南、[路线图](docs/ROADMAP.md) 和 [变更记录](CHANGELOG.md)。未发布内容记入 Unreleased。调整版本时核对前端、Cargo、Tauri 配置、界面版本和产物命名。
