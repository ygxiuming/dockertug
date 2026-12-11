# dockertug v1.0.0

> **把容器镜像搬到没有网络的机器上去。** 这是 dockertug 的首个公开版本：一个不需要 Docker daemon 的单文件 Rust 工具，直接从 registry 拉取镜像层并打包成可离线 `docker load` 的产物。

## ✨ Highlights

- **真正可用的进度反馈**：总进度 + 每层进度条，实时速率（EMA 采样）与剩余时间；重定向到日志时自动隐藏，不会刷屏。
- **Docker 风格镜像源**：按主机名或前缀配置多个 mirror，按顺序尝试并在失败时自动回落官方 registry。
- **三级代理配置**：命令行 > `DOCKERTUG_*` 环境变量 > `dockertug.toml`，支持 http/https/socks5 与 `no_proxy`（含系统环境变量）。
- **断点续下**：`.part` 按 digest 跨次复用，`Range: bytes=N-` 续传；sha256 校验通过才提升为正式 blob。
- **双产物格式**：默认 `docker-save` 兼容各版本 Docker；`--format oci` 输出 OCI image layout，层零解压。
- **跨平台**：一次构建覆盖 Linux（GNU/musl/armv7/aarch64）、Windows（x64/arm64）、macOS（Intel/Apple Silicon）。

## 🚀 New Features

| 能力 | 说明 |
|---|---|
| `config init` | 在可执行文件同目录生成带中文注释的 `dockertug.toml` |
| `config init --from-cli` | 把当前命令行参数（platform、proxy、jobs、mirror…）直接落盘 |
| `config set` / `add-mirror` / `show --json` | 定点修改配置，JSON 输出便于脚本消费 |
| `tag` 子命令 | 跟随 `Link: rel="next"` 分页列出全部 tag |
| `manifest` 子命令 | 列出镜像支持的所有平台，自动过滤 attestation 噪声 |
| `--print-manifest` | manifest JSON 走 stdout，进度与日志走 stderr，可直接 pipe |
| `--platform` | 按 `os/arch[/variant]` 选择多架构镜像 |
| Ctrl+C 安全中断 | 原子标志位停止下载，已写入字节保留，重跑同命令续传 |

## 🐛 Fixes over the reference implementation

- 修复断点续传伪实现：旧逻辑用 `O_TRUNC` 打开 `.part`，实际每次都从头下载；现在真正使用 HTTP Range。
- 新增层 digest 与 `rootfs.diff_ids` 双重校验；旧实现没有内容校验。
- 解压失败不再被吞掉后仍然 rename 成正常层。
- 并发层下载结果写入独立槽位，消除 goroutine 写外层 `err` 的数据竞争。
- 临时文件名净化，解决仓库名含 `/`、tag 含 `:` 在 Windows 上非法的问题。
- 401 自动重新鉴权；foreign layer 遍历全部 `urls`；tag 列表完整翻页。
- manifest 请求合并为单个逗号分隔的 `Accept` 头，避免部分镜像源只读首行导致 OCI manifest 被拒。

## 📦 Installation

下载下方 Assets 中对应平台的压缩包，并校验 `.sha256`：

```bash
# Linux / macOS
sha256sum -c dockertug-v1.0.0-x86_64-unknown-linux-musl.tar.gz.sha256
tar -xzf dockertug-v1.0.0-x86_64-unknown-linux-musl.tar.gz

# Windows (PowerShell)
Get-FileHash .\dockertug-v1.0.0-x86_64-pc-windows-msvc.zip -Algorithm SHA256
```

| 平台 | Asset |
|---|---|
| Linux x86_64 (GNU) | `dockertug-v1.0.0-x86_64-unknown-linux-gnu.tar.gz` |
| Linux x86_64 (musl, 静态) | `dockertug-v1.0.0-x86_64-unknown-linux-musl.tar.gz` |
| Linux aarch64 | `dockertug-v1.0.0-aarch64-unknown-linux-gnu.tar.gz` |
| Linux armv7 | `dockertug-v1.0.0-armv7-unknown-linux-gnueabihf.tar.gz` |
| Windows x64 | `dockertug-v1.0.0-x86_64-pc-windows-msvc.zip` |
| Windows arm64 | `dockertug-v1.0.0-aarch64-pc-windows-msvc.zip` |
| macOS Intel | `dockertug-v1.0.0-x86_64-apple-darwin.tar.gz` |
| macOS Apple Silicon | `dockertug-v1.0.0-aarch64-apple-darwin.tar.gz` |

快速开始：

```bash
dockertug alpine:3.19
docker load -i alpine-3.19.tar.gz
```

完整使用说明见 [README](https://github.com/ygxiuming/dockertug/blob/main/README.md)。

## ✅ Verification

- `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test` 全部通过。
- 真实 registry 下载验证：alpine、python:3.12-slim（4 层并发）。
- 产物验证：docker 29.10.1 `docker load` 成功加载 `docker-save` 与 OCI 两种格式。
- 续传验证：2,244,599 字节 `.part` 触发 HTTP 206，续传后 sha256 校验通过。
- 8 个 target 均由 GitHub Actions 独立构建成功，每个产物附 `.sha256`。

## ⚠️ Known limitations

- 只支持 OCI / Docker manifest v2，不支持 schema v1。
- 没有实现 `~/.docker/config.json` credential helper；私有仓库使用 `--username/--password` 或环境变量。
- 自签名 CA / 私有 CA registry 尚未支持自定义根证书。
- 断点续传依赖服务端支持 HTTP Range；不支持时自动从头下载。

## 🔄 Changes

- 首次公开发布，无历史版本。

## 🙏 Thanks

感谢所有提交 issue、反馈下载场景和验证离线安装的同学。欢迎继续在 [Issues](https://github.com/ygxiuming/dockertug/issues) 反馈。

**Full Changelog**: https://github.com/ygxiuming/dockertug/commits/v1.0.0

---

## 🧩 Assets 逐项说明（全部 16 个文件）

每个平台压缩包内都包含 `dockertug` 可执行文件、`README.md` 与 `LICENSE`；文件名以 `.sha256` 结尾的是对应压缩包的 SHA-256 校验文件，用于确认下载内容未被篡改。

| # | 文件 | 类型 | 适用平台 / 用途 |
|---|---|---|---|
| 1 | `dockertug-v1.0.0-x86_64-unknown-linux-gnu.tar.gz` | 压缩包 | 通用 Linux x86_64，链接 glibc，适合 CentOS/Ubuntu/Debian 等常规服务器 |
| 2 | `dockertug-v1.0.0-x86_64-unknown-linux-gnu.tar.gz.sha256` | 校验文件 | 校验第 1 项：`sha256sum -c <文件名>` |
| 3 | `dockertug-v1.0.0-x86_64-unknown-linux-musl.tar.gz` | 压缩包 | Linux x86_64 静态链接 musl，适合 Alpine、容器、最小化系统 |
| 4 | `dockertug-v1.0.0-x86_64-unknown-linux-musl.tar.gz.sha256` | 校验文件 | 校验第 3 项 |
| 5 | `dockertug-v1.0.0-aarch64-unknown-linux-gnu.tar.gz` | 压缩包 | Linux ARM64 / aarch64，链接 glibc，适合 ARM 服务器与国产架构主机 |
| 6 | `dockertug-v1.0.0-aarch64-unknown-linux-gnu.tar.gz.sha256` | 校验文件 | 校验第 5 项 |
| 7 | `dockertug-v1.0.0-armv7-unknown-linux-gnueabihf.tar.gz` | 压缩包 | Linux ARMv7 硬浮点，适合树莓派 2/3/4（32 位系统）与嵌入式设备 |
| 8 | `dockertug-v1.0.0-armv7-unknown-linux-gnueabihf.tar.gz.sha256` | 校验文件 | 校验第 7 项 |
| 9 | `dockertug-v1.0.0-x86_64-pc-windows-msvc.zip` | 压缩包 | Windows 10/11 x64，MSVC 构建，解压后直接运行 `dockertug.exe` |
| 10 | `dockertug-v1.0.0-x86_64-pc-windows-msvc.zip.sha256` | 校验文件 | 校验第 9 项：`Get-FileHash <文件名> -Algorithm SHA256` |
| 11 | `dockertug-v1.0.0-aarch64-pc-windows-msvc.zip` | 压缩包 | Windows on ARM64（Surface、骁龙本、ARM 云主机） |
| 12 | `dockertug-v1.0.0-aarch64-pc-windows-msvc.zip.sha256` | 校验文件 | 校验第 11 项 |
| 13 | `dockertug-v1.0.0-x86_64-apple-darwin.tar.gz` | 压缩包 | macOS Intel（x86_64），适用于 Intel 芯片 Mac |
| 14 | `dockertug-v1.0.0-x86_64-apple-darwin.tar.gz.sha256` | 校验文件 | 校验第 13 项 |
| 15 | `dockertug-v1.0.0-aarch64-apple-darwin.tar.gz` | 压缩包 | macOS Apple Silicon（M1/M2/M3/M4）原生 arm64 构建 |
| 16 | `dockertug-v1.0.0-aarch64-apple-darwin.tar.gz.sha256` | 校验文件 | 校验第 15 项 |

> Gitee Release 由 GitHub Actions 自动镜像同一批资产；若 Gitee 附件尚未出现，等待 `Sync release to Gitee` 工作流完成即可。
