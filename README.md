<div align="center">

# dockertug

[![CI](https://github.com/ygxiuming/dockertug/actions/workflows/ci.yml/badge.svg)](https://github.com/ygxiuming/dockertug/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/ygxiuming/dockertug?color=22d3ee&label=release)](https://github.com/ygxiuming/dockertug/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.74%2B-orange.svg)](https://www.rust-lang.org/)
[![GUI](https://img.shields.io/badge/GUI-Tauri%202-24d3ee.svg)](gui/)

**把容器镜像搬到没有网络的机器上去。不装 Docker，也能下载、校验、打包。**

> **两个版本，按喜好选择**：🖥️ **GUI 图形界面**（Tauri，单个 exe 双击即用、内存低、实时进度面板）—— 见 [GUI 指南](gui/README.md)；⌨️ **CLI 命令行**（单文件二进制，脚本/CI 友好）—— 见下方快速开始。两者共用同一套下载/校验/打包核心，产物完全兼容。

[English](README.en.md) · [GUI 指南](gui/README.md) · [快速开始](#quickstart) · [使用文档](#usage) · [工作原理](#how-it-works) · [下载](#installation)

</div>

<p align="center">
  <img src="docs/assets/gui-preview.svg" alt="dockertug GUI 界面：左侧拉取配置与平台下拉，右侧实时进度、层进度与事件日志" width="960">
</p>
<p align="center">
  <sub>🖥️ GUI 版 · 深色霓虹界面，平台默认 linux/amd64 可下拉切换，进度与日志实时可视</sub>
</p>

<p align="center">
  <img src="docs/assets/terminal.svg" alt="dockertug 终端输出：品牌横幅、下载清单、逐层进度条、速率与完成汇总" width="900">
</p>
<p align="center">
  <sub>⌨️ CLI 版 · 同一套核心，逐层进度、速率与 ETA 一目了然</sub>
</p>

---

## Overview

<p align="center">
  <img src="docs/assets/flow.svg" alt="端到端流程：有网机器用 GUI 或 CLI 拉取打包成单个镜像包，拷贝到离线机器直接 docker load" width="1000">
</p>

`dockertug` 是一个 Rust 编写的离线镜像搬运工具。它直接和 registry 的 HTTP API 对话，拉取 manifest 与层，按 `docker load` 可识别的格式打包；下载侧机器上不需要安装 Docker。

它适合这些场景：

- 内网 / 气隙环境部署，需要先在有网机器准备镜像包
- 边缘设备、工控机批量离线装镜像
- CI 里缓存镜像层，避免反复从上游拉取
- 需要多架构（amd64 / arm64 / arm/v7）镜像，但本机没有对应 Docker

## Highlights

| | 能力 | 说明 |
|---|---|---|
| 🎯 | **真·进度** | 总进度 + 每层进度条，实时速率（EMA）与剩余时间；`-q` 静默，非 TTY 自动隐藏 |
| 🪞 | **镜像源** | 像 Docker 的 `registry-mirrors`：按主机/前缀配置，多源顺序回落，最后回落官方 |
| 🌐 | **代理** | 命令行 / 环境变量 / 配置文件三级覆盖，支持 `http(s)://`、`socks5://`、`no_proxy` |
| ⚙️ | **配置落盘** | 配置文件生成在 exe 同目录；`config init --from-cli` 把当前参数直接写成配置 |
| 🔁 | **断点续传** | `Range: bytes=N-` + `.part` 保留 + sha256 校验，失败重跑同一命令自动续 |
| ✅ | **内容校验** | 层 digest + `rootfs.diff_ids` 双重对账，校验通过才 rename 成正式文件 |
| 📦 | **双产物格式** | 默认 `docker-save`（兼容老 Docker），可选 OCI image layout（零解压） |
| 🛡️ | **安全中断** | Ctrl+C 只置标志位，已下载字节全部保留，不会留下半截产物 |

## GUI 上手

绿色版**无需安装**：下载单个 `dockertug-gui-*` 可执行文件，双击打开即可（Windows 直接双击 exe）。三步完成一次搬运：

| 步骤 | 操作 | 界面反馈 |
|---|---|---|
| ① 填镜像 | 输入 `nginx:alpine`，平台下拉默认 `linux/amd64`，可切换 arm64 / arm/v7 等 8 种 | 见右侧「实时状态」面板 |
| ② （可选）解析 | 点「解析 ↗」读取该镜像实际支持的平台，直接在弹窗里点选并「应用到配置」 | 平台自动填入，避免手输出错 |
| ③ 拉取 | 点「开始拉取」，总进度、每层进度、速率、ETA 与事件日志实时刷新 | 完成后弹出产物路径，可一键打开目录 / 复制等价 CLI 命令 |

镜像源、代理、私有仓库鉴权、并发数、压缩等都在同一界面里配置，高级选项折叠在「高级选项」下。深色霓虹 / 浅色主题一键切换。

> 完整说明见 [GUI 指南](gui/README.md)。

## Quickstart

```bash
# 下载 release 二进制后直接运行（无参数会打印帮助）
./dockertug --help

# 拉一个镜像，产物写到当前目录
./dockertug influxdb:1.8.3

# 指定输出路径与平台
./dockertug -o /data/images/nginx-arm.tar.gz --platform linux/arm64 nginx:alpine

# 到离线机器上加载
docker load -i /data/images/nginx-arm.tar.gz
```

也可以从源码安装：

```bash
cargo install --git https://github.com/ygxiuming/dockertug.git --locked
```

## Usage

### 镜像引用

```bash
dockertug alpine                                    # 默认 latest
dockertug influxdb:1.8.3
dockertug ghcr.io/foo/bar:1.0
dockertug registry.internal:5000/ns/app@sha256:...
dockertug -r m.daocloud.io alpine:3.19               # 指定 registry
```

### 多架构与 manifest

```bash
dockertug --platform linux/amd64 nginx:alpine
dockertug --platform linux/arm/v7 nginx:alpine
dockertug manifest alpine:3.20        # 列出该镜像支持的全部平台
dockertug --print-manifest alpine:3.20 # 只打印 manifest JSON，stdout 干净可 pipe
```

### 镜像源

```bash
# 临时指定（可重复，按顺序尝试）
dockertug --mirror https://docker.1panel.live --mirror https://docker.m.daocloud.io alpine:3.19

# 持久化到 dockertug.toml
dockertug config add-mirror docker.io https://docker.1panel.live
dockertug config add-mirror ghcr.io https://ghcr.nju.edu.cn
```

候选顺序：**镜像源 1 → 镜像源 2 → 官方地址**。任一环节 4xx/5xx/网络错误都会自动回落到下一个。

### 代理

```bash
# 优先级：命令行 > DOCKERTUG_PROXY > dockertug.toml > ALL_PROXY/HTTPS_PROXY/HTTP_PROXY
dockertug --proxy http://127.0.0.1:7890 alpine:3.19
dockertug --proxy socks5://127.0.0.1:7891 alpine:3.19

DOCKERTUG_PROXY=http://127.0.0.1:7890 dockertug alpine:3.19
```

`no_proxy` 支持配置文件与系统 `NO_PROXY` 环境变量，按后缀匹配。

### 私有仓库 / tag

```bash
dockertug --username "$REGISTRY_USER" --password "$REGISTRY_PASS" registry.internal/ns/app:1.0
dockertug tag alpine --limit 200 --max-pages 10
```

### 断点续传

中断或失败后不需要任何额外参数，重跑同一条命令即可：

```bash
dockertug -o /data/images/big.tar.gz postgres:16-alpine
# Ctrl+C
dockertug -o /data/images/big.tar.gz postgres:16-alpine   # 从 .part 继续
```

缓存默认位于 **exe 同目录** 的 `.dockertug-cache/blobs/sha256/`；用 `--cache-dir` 或 `[general].cache_dir` 改到大容量磁盘。

## Configuration

配置文件名 `dockertug.toml`，默认与可执行文件同目录；可用 `--config` 或 `DOCKERTUG_CONFIG` 指定。

**优先级**：命令行参数 > `DOCKERTUG_*` 环境变量 > 配置文件 > 内置默认值。

```bash
dockertug config init                 # 生成带中文注释的模板
dockertug config init --from-cli      # 把当前命令行参数写成配置
dockertug config path                 # 实际读取路径
dockertug config show                 # 当前生效值（TOML）
dockertug config show --json          # 当前生效值（JSON，便于脚本消费）
dockertug config set jobs 8
dockertug config set network.proxy http://127.0.0.1:7890
```

```toml
[general]
platform = "linux/amd64"
jobs = 4                 # 并发层数
retries = 3              # 每层重试次数
retry_backoff_ms = 500   # 指数退避基数
timeout_secs = 30
format = "docker-save"   # 或 "oci"
compress = true          # 输出 .tar.gz
decompress_layers = true # docker-save 下生成未压缩 layer.tar（老 Docker 兼容）
output_dir = "."
cache_dir = ".dockertug-cache"
delete_cache_after = false

[network]
proxy = ""               # http:// https:// socks5://
no_proxy = ["localhost", "127.0.0.1", "::1"]

[auth]
username = ""
password = ""

[mirrors]
"docker.io" = ["https://docker.1panel.live"]
"ghcr.io" = ["https://ghcr.nju.edu.cn"]

[[registries]]
prefix = "docker.io"
mirrors = ["https://docker.1panel.live"]
```

## How it works

<p align="center">
  <img src="docs/assets/architecture.svg" alt="dockertug 架构：registry 回落、manifest 选架构、并发层下载与续传、校验打包" width="1000">
</p>

1. **解析引用**：`host/repo:tag@digest`，自动补 `library/` 前缀。
2. **选 endpoint**：镜像源列表 + 官方地址组成候选链；`GET /v2/` 探测鉴权挑战。
3. **鉴权**：解析 `WWW-Authenticate`，请求 Bearer token；401 自动续签。
4. **选平台**：index/manifest list 中按 `os/arch[/variant]` 匹配，attestation 条目被过滤。
5. **下载层**：N 路并发；`.part` + `Range` 续传；429/5xx 指数退避；sha256 不符则删除重下。
6. **打包**：docker-save 流式写 tar（解压层并核对 DiffID）或 OCI layout（层按原样拷贝）。

## Output formats

| 格式 | 参数 | 产物结构 | 适用场景 |
|---|---|---|---|
| docker-save（默认） | `--format docker-save` | `<id>/layer.tar`、`manifest.json`、`repositories`，外层可 gzip | 各种版本的 Docker / podman / nerdctl |
| OCI image layout | `--format oci` | `oci-layout`、`index.json`、`blobs/sha256/*` | Docker 25+、podman、skopeo、ctr；不解压，最快 |

```bash
docker load -i image.tar.gz
skopeo copy oci-archive:image.tar docker-daemon:IMAGE:TAG
```

## Why dockertug

| 维度 | 传统做法（本机装 Docker 再 save） | dockertug |
|---|---|---|
| 下载端依赖 | 需要 Docker daemon 与 root 权限 | 单个二进制，无 daemon |
| 镜像源 | 改 daemon.json 后重启服务 | 配置项或 `--mirror`，多源自动回落 |
| 进度反馈 | Docker 自己的进度输出 | 逐层进度、速率、ETA，可静默/可脚本化 |
| 断点续传 | 各工具行为不一 | `.part` + HTTP Range，校验通过才落盘 |
| 完整性 | 依赖上层工具 | 层 digest 与 DiffID 双重校验 |
| 多架构 | 需要 buildx / manifest 操作 | `--platform` 直接选 |

## Installation

### 选哪个版本？

| | 🖥️ GUI 版 | ⌨️ CLI 版 |
|---|---|---|
| 适合 | 桌面点选操作、可视化进度、平台下拉选择 | 脚本集成、CI、服务器批量、远程 SSH |
| 技术 | Tauri 2（Rust + 系统 WebView），不打包 Chromium | 纯 Rust 单文件 |
| 形态 | **单个可执行文件，双击即用，无需安装** | **单个可执行文件，命令行调用** |
| 体积 | 约 12 MB（依赖系统 WebView） | 约 3 MB |
| 内存 | 低（复用系统 WebView 进程） | 极低 |
| 产物兼容 | ✅ 与 CLI 完全一致 | ✅ 与 GUI 完全一致 |

**产物命名统一为** `dockertug-{版本}-{cli|gui}-{平台}-{架构}`：平台固定 `windows` / `macos` / `linux`，架构固定 `x86_64` / `aarch64` / `armv7`，跨版本、跨语言工具链一致，不出现 `apple` / `darwin` / `osx` 等别名。Rust 的 target triple 只用于编译，不进产物文件名。

**GUI 版下载（绿色版，无安装）**：在 [Releases](https://github.com/ygxiuming/dockertug/releases) 页面下载对应平台的单个可执行文件，双击即用：

| 平台 / 架构 | 下载文件 |
|---|---|
| Windows x86_64 | `dockertug-gui-<版本>-windows-x86_64.exe` |
| macOS aarch64（Apple Silicon） | `dockertug-gui-<版本>-macos-aarch64` |
| Linux x86_64 | `dockertug-gui-<版本>-linux-x86_64` |

> macOS / Linux 下载后需先赋予可执行权限：`chmod +x dockertug-gui-*`。全部平台均不提供 msi / dmg / deb 安装包，保持绿色版形态一致。

**CLI 版下载**：同页面找 `dockertug-cli-<版本>-<平台>-<架构>` 压缩包，解压即用。

每个 release 资产均附带 `.sha256` 校验文件。下载后校验：

```bash
# GUI 绿色版（裸二进制）—— Linux / macOS
sha256sum -c dockertug-gui-<版本>-linux-x86_64.sha256
chmod +x dockertug-gui-<版本>-linux-x86_64 && ./dockertug-gui-<版本>-linux-x86_64

# CLI 压缩包 —— Linux / macOS
sha256sum -c dockertug-cli-<版本>-macos-aarch64.tar.gz.sha256
tar -xzf dockertug-cli-<版本>-macos-aarch64.tar.gz

# Windows (PowerShell)
Get-FileHash .\dockertug-gui-<版本>-windows-x86_64.exe -Algorithm SHA256
```

### CLI 产物矩阵

| 平台 | 架构 | 产物文件名 | 编译 target（仅内部使用） |
|---|---|---|---|
| Linux | x86_64 | `dockertug-cli-<版本>-linux-x86_64.tar.gz` | `x86_64-unknown-linux-gnu` |
| Linux | x86_64-musl | `dockertug-cli-<版本>-linux-x86_64-musl.tar.gz` | `x86_64-unknown-linux-musl` |
| Linux | aarch64 | `dockertug-cli-<版本>-linux-aarch64.tar.gz` | `aarch64-unknown-linux-gnu` |
| Linux | armv7 | `dockertug-cli-<版本>-linux-armv7.tar.gz` | `armv7-unknown-linux-gnueabihf` |
| Windows | x86_64 | `dockertug-cli-<版本>-windows-x86_64.zip` | `x86_64-pc-windows-msvc` |
| Windows | aarch64 | `dockertug-cli-<版本>-windows-aarch64.zip` | `aarch64-pc-windows-msvc` |
| macOS | x86_64 | `dockertug-cli-<版本>-macos-x86_64.tar.gz` | `x86_64-apple-darwin` |
| macOS | aarch64 | `dockertug-cli-<版本>-macos-aarch64.tar.gz` | `aarch64-apple-darwin` |

<details>
<summary>从源码构建</summary>

```bash
git clone https://github.com/ygxiuming/dockertug.git
cd dockertug
cargo build --release
./target/release/dockertug --help
```

国内网络可用仓库自带的 `.cargo/config.toml`（rsproxy 稀疏索引）。

</details>

## FAQ

**Q: 进度条在 CI 日志里没出现？**
A: 非 TTY 时 indicatif 自动隐藏，避免刷屏；日志与最终汇总仍然输出。需要静默用 `-q`。

**Q: `.part` 文件能删吗？**
A: 可以，删掉只是失去续传能力，下次会从 0 重新下载并校验。

**Q: 镜像源返回 404 会怎样？**
A: 自动回落到下一个源；全部失败时会列出每个源的具体错误。

**Q: 支持 Docker schema v1 镜像吗？**
A: 不支持，只处理 OCI / Docker manifest v2；遇到 v1 会明确报错。

**Q: 产物加载时报格式错误？**
A: 老版本 Docker 用默认 `docker-save` 格式；OCI 格式需要 Docker 25+ 或 podman/skopeo。

## Contributing

欢迎提交 issue 与 PR。开始前请阅读 [CONTRIBUTING.md](CONTRIBUTING.md) 与 [Code of Conduct](CODE_OF_CONDUCT.md)。

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt -- --check
```

安全相关问题请按 [SECURITY.md](SECURITY.md) 的方式反馈。

## License

MIT © dockertug contributors. See [LICENSE](LICENSE).

## English

完整英文文档见 [README.en.md](README.en.md) —— 同样图文并茂，涵盖全部章节（Overview / Highlights / GUI 上手 / Quickstart / Usage / Configuration / How it works / Installation / FAQ 等）。

`dockertug` is a single-binary Rust tool that downloads container image layers directly from a registry and packs them into an offline-loadable archive. No Docker daemon required on the download side. Features: per-layer progress with speed/ETA, Docker-style registry mirrors, proxy configuration, resumable downloads with sha256 verification, docker-save and OCI output formats, and cross-platform portable releases. See [README.en.md](README.en.md) for the full guide.

<div align="center">

Made with Rust · Star the repo if it saved you a trip to the air-gapped room ⭐

</div>
