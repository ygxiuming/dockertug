# dockertug v1.1.0

> **把容器镜像搬到没有网络的机器上去 —— 现在有图形界面了。** v1.1.0 在原有单文件 CLI 之外新增 **Tauri 2 桌面版**：深色霓虹界面、平台下拉选择、实时逐层进度。两个版本共用同一套下载/校验/打包核心，产物完全兼容。全部平台一律绿色版，不提供安装包。

<p align="center">
  <img src="https://raw.githubusercontent.com/ygxiuming/dockertug/v1.1.0/docs/assets/gui-preview.svg" alt="dockertug GUI 界面预览" width="820">
</p>

## ✨ Highlights

- **首次带来 GUI 版本**：Tauri 2（Rust 后端 + 系统 WebView），不打包 Chromium —— Windows 版仅 12.6 MB、内存占用低，界面为深色霓虹 + 玻璃拟态风格，支持亮色主题。
- **平台下拉选择**：默认 `linux/amd64`，预置 8 种常用平台；点「解析」后还可从镜像实际支持的平台里直接点选，无需记 `os/arch/variant` 写法。
- **可视化实时进度**：总进度 + 每层进度条、速率与剩余时间、阶段日志实时推送到界面，下载过程一目了然。
- **配置管理可视化**：代理、镜像源、账号密码、并发数等直接在界面里改，不必手写 `dockertug.toml`。
- **CLI 完全不回归**：核心代码抽成共享库后，CLI 的输出、参数与中断行为保持不变；无监听器时进度事件总线是零开销空操作。
- **双语文档 + 配图**：`README.md` / `README.en.md` 中英对照，4 张 SVG 图（GUI 预览、终端效果、端到端流程、架构）图文并茂。
- **跨平台绿色版**：CLI 8 个目标、GUI 3 大平台，全部为裸二进制/压缩包，双击即用（macOS/Linux 需 `chmod +x`）。

## 🚀 New Features

| 能力 | 说明 |
|---|---|
| `gui` 可执行文件 | 下载对应平台单个文件直接运行：填镜像 → 选平台 → 点「解析」（可选）→ 点「开始拉取」 |
| 平台下拉框 | 默认 `linux/amd64`，含 `linux/arm64`、`linux/arm/v7`、`linux/386`、`linux/ppc64le` 等 8 种 |
| 镜像解析 | 解析镜像支持的平台列表，点击即可选中；自动过滤 attestation 噪声 |
| 进度事件总线 | `src/events.rs` 广播 banner / stage / panel / total / layer / log / summary / error / finished |
| 共享核心库 | `src/lib.rs` 暴露 `pull` / `inspect` / `list_tags`，CLI 与 GUI 零重复代码 |
| GUI 配置面板 | 图形化编辑代理、镜像源、认证与并发设置 |
| 亮/暗双主题 | 界面右上角一键切换 |

## 🏗️ Architecture

<p align="center">
  <img src="https://raw.githubusercontent.com/ygxiuming/dockertug/v1.1.0/docs/assets/architecture.svg" alt="CLI 与 GUI 共享核心库架构" width="760">
</p>

CLI 与 GUI 都调用同一份 `src/lib.rs`；下载、sha256 校验、docker-save / OCI 打包逻辑只有一份实现。CLI 的终端 UI 与 GUI 的界面只是两套「事件消费者」，因此两个版本产出的镜像包字节级一致。

## 📦 Installation

下载下方 Assets 中对应平台的产物，并用 `.sha256` 文件校验：

```bash
# GUI 绿色版（裸二进制）—— Linux / macOS
sha256sum -c dockertug-gui-v1.1.0-linux-x86_64.sha256
chmod +x dockertug-gui-v1.1.0-linux-x86_64 && ./dockertug-gui-v1.1.0-linux-x86_64

# CLI 压缩包 —— Linux / macOS
sha256sum -c dockertug-cli-v1.1.0-linux-x86_64.tar.gz.sha256
tar -xzf dockertug-cli-v1.1.0-linux-x86_64.tar.gz

# Windows (PowerShell)
Get-FileHash .\dockertug-gui-v1.1.0-windows-x86_64.exe -Algorithm SHA256
```

### GUI 版（绿色版，无安装）

| 平台 | Asset | 大小 |
|---|---|---|
| Windows x86_64 | `dockertug-gui-v1.1.0-windows-x86_64.exe` | 12.6 MB |
| macOS Apple Silicon | `dockertug-gui-v1.1.0-macos-aarch64` | 13.8 MB |
| Linux x86_64 | `dockertug-gui-v1.1.0-linux-x86_64` | 15.9 MB |

### CLI 版（压缩包）

| 平台 | Asset |
|---|---|
| Linux x86_64 (GNU) | `dockertug-cli-v1.1.0-linux-x86_64.tar.gz` |
| Linux x86_64 (musl, 静态) | `dockertug-cli-v1.1.0-linux-x86_64-musl.tar.gz` |
| Linux aarch64 | `dockertug-cli-v1.1.0-linux-aarch64.tar.gz` |
| Linux armv7 | `dockertug-cli-v1.1.0-linux-armv7.tar.gz` |
| Windows x86_64 | `dockertug-cli-v1.1.0-windows-x86_64.zip` |
| Windows aarch64 | `dockertug-cli-v1.1.0-windows-aarch64.zip` |
| macOS Intel | `dockertug-cli-v1.1.0-macos-x86_64.tar.gz` |
| macOS Apple Silicon | `dockertug-cli-v1.1.0-macos-aarch64.tar.gz` |

快速开始：

```bash
# CLI
dockertug alpine:3.19
docker load -i alpine-3.19.tar.gz

# GUI：下载单个文件直接运行 → 填镜像引用 → 选平台 → 点「开始拉取」
```

完整说明见 [中文 README](https://github.com/ygxiuming/dockertug/blob/main/README.md) / [English README](https://github.com/ygxiuming/dockertug/blob/main/README.en.md) / [GUI 指南](https://github.com/ygxiuming/dockertug/blob/main/gui/README.md)。

<p align="center">
  <img src="https://raw.githubusercontent.com/ygxiuming/dockertug/v1.1.0/docs/assets/flow.svg" alt="端到端流程：有网机器打包 → 离线机器 docker load" width="860">
</p>

## ✅ Verification

- `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test` 全部通过（CLI 与 GUI 后端各自独立检查）。
- GUI 可执行文件本机实测启动无崩溃：WebView 加载、前端脚本、事件监听初始化均正常。
- CI run `48843758709`：Linux 缺 GTK/WebKit 依赖导致 clippy 失败 → 补齐 Tauri 官方依赖列表后 run `48843758709` 全绿。
- Release run `48845628401`：**11 个 job**（CLI 8 目标 + GUI 3 平台）全部构建成功，产出 22 个资产，每个附 `.sha256`。
- 全部资产走 GitHub Actions 独立构建，产物命名统一为 `dockertug-{cli|gui}-v1.1.0-{平台}-{架构}`。

## ⚠️ Known limitations

- GUI 版依赖系统 WebView：Windows 需 WebView2（Win10/11 通常已内置），Linux 需 WebKitGTK 4.1。
- GUI 目前只覆盖三大平台的主流架构（Windows/macOS/Linux 各一个）；更多架构请选 CLI 版。
- 仅支持 OCI / Docker manifest v2，不支持 schema v1。
- 未实现 `~/.docker/config.json` credential helper；私有仓库用 `--username/--password` 或 GUI 配置面板。
- 自签名 CA / 私有 CA registry 尚未支持自定义根证书。
- 断点续传依赖服务端支持 HTTP Range；不支持时自动从头下载。

## 🔄 Changes since v1.0.0

- 🆕 新增 Tauri 2 GUI 版本（深色霓虹界面、平台下拉、实时进度、配置面板、双主题）。
- ♻️ 核心逻辑抽成共享库 `src/lib.rs` + 进度事件总线 `src/events.rs`，CLI 与 GUI 代码零重复。
- 📚 新增完整英文文档 `README.en.md`，README 图文并茂（4 张 SVG）。
- 📦 发布流水线改为 CLI（8 目标）+ GUI（3 平台）双版本统一发布，产物名统一为 `dockertug-{cli|gui}-{版本}-{平台}-{架构}`。
- 🔧 修复 CI 在 Linux 上因缺 GTK/WebKit 系统库导致的 GUI clippy 失败；release 依赖列表同步更新。
- 🌐 仓库同步推送 GitHub 与 Gitee。

## 🙏 Thanks

感谢所有提交 issue、反馈下载场景和验证离线安装的同学。欢迎继续在 [Issues](https://github.com/ygxiuming/dockertug/issues) 反馈。

**Full Changelog**: https://github.com/ygxiuming/dockertug/commits/v1.1.0

---

## 🧩 Assets 逐项说明（全部 22 个文件）

每个 CLI 压缩包内含 `dockertug` 可执行文件、`README.md` 与 `LICENSE`；GUI 资产是单个可执行文件，下载后直接运行（macOS/Linux 需先 `chmod +x`）。文件名以 `.sha256` 结尾的是对应产物的 SHA-256 校验文件，用于确认下载内容未被篡改。

### GUI 版（6 个文件）

| # | 文件 | 类型 | 适用平台 / 用途 |
|---|---|---|---|
| 1 | `dockertug-gui-v1.1.0-windows-x86_64.exe` | 可执行文件 | Windows 10/11 x64，双击即用（需 WebView2，系统通常已内置） |
| 2 | `dockertug-gui-v1.1.0-windows-x86_64.exe.sha256` | 校验文件 | 校验第 1 项：`Get-FileHash <文件名> -Algorithm SHA256` |
| 3 | `dockertug-gui-v1.1.0-macos-aarch64` | 可执行文件 | macOS Apple Silicon（M1/M2/M3/M4）原生 arm64，需 `chmod +x` |
| 4 | `dockertug-gui-v1.1.0-macos-aarch64.sha256` | 校验文件 | 校验第 3 项 |
| 5 | `dockertug-gui-v1.1.0-linux-x86_64` | 可执行文件 | Linux x86_64 桌面，需 WebKitGTK 4.1，需 `chmod +x` |
| 6 | `dockertug-gui-v1.1.0-linux-x86_64.sha256` | 校验文件 | 校验第 5 项 |

### CLI 版（16 个文件）

| # | 文件 | 类型 | 适用平台 / 用途 |
|---|---|---|---|
| 7 | `dockertug-cli-v1.1.0-linux-x86_64.tar.gz` | 压缩包 | 通用 Linux x86_64，链接 glibc，适合 CentOS/Ubuntu/Debian 服务器 |
| 8 | `dockertug-cli-v1.1.0-linux-x86_64.tar.gz.sha256` | 校验文件 | 校验第 7 项 |
| 9 | `dockertug-cli-v1.1.0-linux-x86_64-musl.tar.gz` | 压缩包 | Linux x86_64 静态链接 musl，适合 Alpine、容器、最小化系统 |
| 10 | `dockertug-cli-v1.1.0-linux-x86_64-musl.tar.gz.sha256` | 校验文件 | 校验第 9 项 |
| 11 | `dockertug-cli-v1.1.0-linux-aarch64.tar.gz` | 压缩包 | Linux ARM64，适合 ARM 服务器与国产架构主机 |
| 12 | `dockertug-cli-v1.1.0-linux-aarch64.tar.gz.sha256` | 校验文件 | 校验第 11 项 |
| 13 | `dockertug-cli-v1.1.0-linux-armv7.tar.gz` | 压缩包 | Linux ARMv7 硬浮点，适合树莓派 2/3/4（32 位）与嵌入式设备 |
| 14 | `dockertug-cli-v1.1.0-linux-armv7.tar.gz.sha256` | 校验文件 | 校验第 13 项 |
| 15 | `dockertug-cli-v1.1.0-windows-x86_64.zip` | 压缩包 | Windows 10/11 x64，解压后运行 `dockertug.exe` |
| 16 | `dockertug-cli-v1.1.0-windows-x86_64.zip.sha256` | 校验文件 | 校验第 15 项：`Get-FileHash <文件名> -Algorithm SHA256` |
| 17 | `dockertug-cli-v1.1.0-windows-aarch64.zip` | 压缩包 | Windows on ARM64（Surface、骁龙本、ARM 云主机） |
| 18 | `dockertug-cli-v1.1.0-windows-aarch64.zip.sha256` | 校验文件 | 校验第 17 项 |
| 19 | `dockertug-cli-v1.1.0-macos-x86_64.tar.gz` | 压缩包 | macOS Intel（x86_64），Intel 芯片 Mac |
| 20 | `dockertug-cli-v1.1.0-macos-x86_64.tar.gz.sha256` | 校验文件 | 校验第 19 项 |
| 21 | `dockertug-cli-v1.1.0-macos-aarch64.tar.gz` | 压缩包 | macOS Apple Silicon 原生 arm64 |
| 22 | `dockertug-cli-v1.1.0-macos-aarch64.tar.gz.sha256` | 校验文件 | 校验第 21 项 |
