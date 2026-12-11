<div align="center">

# dockertug

[![CI](https://github.com/ygxiuming/dockertug/actions/workflows/ci.yml/badge.svg)](https://github.com/ygxiuming/dockertug/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/ygxiuming/dockertug?color=22d3ee&label=release)](https://github.com/ygxiuming/dockertug/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.74%2B-orange.svg)](https://www.rust-lang.org/)

**把容器镜像搬到没有网络的机器上去。不装 Docker，也能下载、校验、打包。**

[English](#english) · [快速开始](#quickstart) · [使用文档](#usage) · [工作原理](#how-it-works) · [下载](#installation)

</div>

<p align="center">
  <img src="docs/assets/terminal.svg" alt="dockertug 终端输出：品牌横幅、下载清单、逐层进度条、速率与完成汇总" width="900">
</p>

---

## Overview

`dockertug` 是一个 Rust 编写的离线镜像搬运工具。它直接和 registry 的 HTTP API 对话，拉取 manifest 与层，按 `docker load` 可识别的格式打包；下载侧机器上不需要安装 Docker。

它适合这些场景：

- 内网 / 气隙环境部署，需要先在有网机器准备镜像包
- 边缘设备、工控机批量离线装镜像
- CI 里缓存镜像层，避免反复从上游拉取
- 需要多架构（amd64 / arm64 / arm/v7）镜像，但本机没有对应 Docker

> 文档结构参考 Google 开源项目 README 模板：Overview → Quickstart → How it works → Configuration → Contributing → License。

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

每个 release 均附带校验文件（`.sha256`）。下载后校验：

```bash
# Linux / macOS
sha256sum -c dockertug-<target>.tar.gz.sha256
tar -xzf dockertug-<target>.tar.gz

# Windows (PowerShell)
Get-FileHash .\dockertug-x86_64-pc-windows-msvc.zip -Algorithm SHA256
```

| 平台 | target | 产物 |
|---|---|---|
| Linux x86_64 (GNU) | `x86_64-unknown-linux-gnu` | `.tar.gz` |
| Linux x86_64 (musl, 静态) | `x86_64-unknown-linux-musl` | `.tar.gz` |
| Linux aarch64 | `aarch64-unknown-linux-gnu` | `.tar.gz` |
| Linux armv7 | `armv7-unknown-linux-gnueabihf` | `.tar.gz` |
| Windows x86_64 | `x86_64-pc-windows-msvc` | `.zip` |
| Windows aarch64 | `aarch64-pc-windows-msvc` | `.zip` |
| macOS x86_64 | `x86_64-apple-darwin` | `.tar.gz` |
| macOS Apple Silicon | `aarch64-apple-darwin` | `.tar.gz` |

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

<a name="english"></a>
## English

`dockertug` is a single-binary Rust tool that downloads container image layers directly from a registry and packs them into an offline-loadable archive. No Docker daemon required on the download side. Features: per-layer progress with speed/ETA, Docker-style registry mirrors, proxy configuration, resumable downloads with sha256 verification, docker-save and OCI output formats, and cross-platform releases.

<div align="center">

Made with Rust · Star the repo if it saved you a trip to the air-gapped room ⭐

</div>
