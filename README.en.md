<div align="center">

# dockertug

[![CI](https://github.com/ygxiuming/dockertug/actions/workflows/ci.yml/badge.svg)](https://github.com/ygxiuming/dockertug/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/ygxiuming/dockertug?color=22d3ee&label=release)](https://github.com/ygxiuming/dockertug/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.74%2B-orange.svg)](https://www.rust-lang.org/)
[![GUI](https://img.shields.io/badge/GUI-Tauri%202-24d3ee.svg)](gui/)

**Move container images to machines with no network. Download, verify and package them — no Docker required.**

> **Two editions, pick your favorite**: 🖥️ **GUI** (Tauri, a single double-clickable exe, low memory, live progress panel) — see the [GUI guide](gui/README.md); ⌨️ **CLI** (single-file binary, script/CI friendly) — see Quickstart below. Both share the same download/verify/package core, and produce fully compatible artifacts.

[中文](README.md) · [GUI guide](gui/README.md) · [Quickstart](#quickstart) · [Usage](#usage) · [How it works](#how-it-works) · [Installation](#installation)

</div>

<p align="center">
  <img src="docs/assets/gui-preview.svg" alt="dockertug GUI: pull configuration and platform dropdown on the left, live progress, layers and event log on the right" width="960">
</p>
<p align="center">
  <sub>🖥️ GUI edition · dark neon interface, platform defaults to linux/amd64 and is switchable via dropdown, progress and logs live</sub>
</p>

<p align="center">
  <img src="docs/assets/terminal.svg" alt="dockertug terminal output: brand banner, download list, per-layer progress bars, speed and completion summary" width="900">
</p>
<p align="center">
  <sub>⌨️ CLI edition · same core, per-layer progress, speed and ETA at a glance</sub>
</p>

---

## Overview

<p align="center">
  <img src="docs/assets/flow.svg" alt="End-to-end flow: pull and package an image on a connected machine with GUI or CLI, copy one archive, then docker load on the offline machine" width="1000">
</p>

`dockertug` is an offline image-migration tool written in Rust. It talks directly to the registry HTTP API, fetches manifests and layers, and packages them in a format `docker load` understands — no Docker needs to be installed on the download machine.

It fits these scenarios:

- Intranet / air-gapped deployment: prepare image archives on a connected machine
- Batch offline installation on edge devices and industrial PCs
- Caching image layers in CI to avoid repeated upstream pulls
- Needing multi-arch (amd64 / arm64 / arm/v7) images without a matching local Docker

## Highlights

| | Feature | Details |
|---|---|---|
| 🎯 | **Real progress** | Overall + per-layer progress bars, live speed (EMA) and ETA; `-q` for quiet, auto-hidden when not a TTY |
| 🪞 | **Registry mirrors** | Docker-style `registry-mirrors`: per-host/prefix config, ordered fallback, official endpoint last |
| 🌐 | **Proxy** | CLI / env var / config file precedence, supports `http(s)://`, `socks5://`, `no_proxy` |
| ⚙️ | **Config on disk** | Config file next to the exe; `config init --from-cli` writes current flags into config |
| 🔁 | **Resumable** | `Range: bytes=N-` + `.part` retention + sha256; rerun the same command to continue |
| ✅ | **Content verification** | Layer digest + `rootfs.diff_ids` double check; rename to final file only after verification |
| 📦 | **Two output formats** | `docker-save` by default (legacy Docker compatible), optional OCI image layout (zero decompression) |
| 🛡️ | **Safe interrupt** | Ctrl+C only sets a flag; all downloaded bytes are kept, never a half-written artifact |

## GUI quickstart

The portable build needs **no installation**: download a single `dockertug-gui-*` executable and double-click it (on Windows, just run the exe). Three steps per migration:

| Step | Action | UI feedback |
|---|---|---|
| ① Image | Enter `nginx:alpine`; platform defaults to `linux/amd64`, switchable among 8 options incl. arm64 / arm/v7 | See the "Live status" panel on the right |
| ② (Optional) Inspect | Click "解析 ↗" to read the platforms the image actually supports, pick one in the dialog and "Apply" | Platform auto-filled, no typos |
| ③ Pull | Click "开始拉取"; overall progress, per-layer progress, speed, ETA and event log refresh live | On completion a result card shows the artifact path, with one-click open folder / copy CLI command |

Mirrors, proxy, private-registry auth, concurrency and compression are all configurable in the same window; advanced options are folded under "Advanced". Dark neon / light theme toggle included.

> Full details in the [GUI guide](gui/README.md).

## Quickstart

```bash
# Run the release binary directly (no args prints help)
./dockertug --help

# Pull an image, write the artifact to the current directory
./dockertug influxdb:1.8.3

# Specify output path and platform
./dockertug -o /data/images/nginx-arm.tar.gz --platform linux/arm64 nginx:alpine

# Load it on the offline machine
docker load -i /data/images/nginx-arm.tar.gz
```

Or install from source:

```bash
cargo install --git https://github.com/ygxiuming/dockertug.git --locked
```

## Usage

### Image references

```bash
dockertug alpine                                    # defaults to latest
dockertug influxdb:1.8.3
dockertug ghcr.io/foo/bar:1.0
dockertug registry.internal:5000/ns/app@sha256:...
dockertug -r m.daocloud.io alpine:3.19               # explicit registry
```

### Multi-arch and manifest

```bash
dockertug --platform linux/amd64 nginx:alpine
dockertug --platform linux/arm/v7 nginx:alpine
dockertug manifest alpine:3.20        # list all platforms the image supports
dockertug --print-manifest alpine:3.20 # print manifest JSON only, clean stdout for piping
```

### Mirrors

```bash
# One-off (repeatable, tried in order)
dockertug --mirror https://docker.1panel.live --mirror https://docker.m.daocloud.io alpine:3.19

# Persist to dockertug.toml
dockertug config add-mirror docker.io https://docker.1panel.live
dockertug config add-mirror ghcr.io https://ghcr.nju.edu.cn
```

Candidate order: **mirror 1 → mirror 2 → official endpoint**. Any 4xx/5xx or network error falls back to the next one.

### Proxy

```bash
# Precedence: CLI > DOCKERTUG_PROXY > dockertug.toml > ALL_PROXY/HTTPS_PROXY/HTTP_PROXY
dockertug --proxy http://127.0.0.1:7890 alpine:3.19
dockertug --proxy socks5://127.0.0.1:7891 alpine:3.19

DOCKERTUG_PROXY=http://127.0.0.1:7890 dockertug alpine:3.19
```

`no_proxy` is supported from both the config file and the system `NO_PROXY` env var, matched by suffix.

### Private registries / tags

```bash
dockertug --username "$REGISTRY_USER" --password "$REGISTRY_PASS" registry.internal/ns/app:1.0
dockertug tag alpine --limit 200 --max-pages 10
```

### Resuming

After an interrupt or failure, just rerun the same command — no extra flags needed:

```bash
dockertug -o /data/images/big.tar.gz postgres:16-alpine
# Ctrl+C
dockertug -o /data/images/big.tar.gz postgres:16-alpine   # continue from .part
```

The cache lives by default in `.dockertug-cache/blobs/sha256/` **next to the exe**; use `--cache-dir` or `[general].cache_dir` to move it to a larger disk.

## Configuration

Config file name is `dockertug.toml`, by default next to the executable; override with `--config` or `DOCKERTUG_CONFIG`.

**Precedence**: CLI flags > `DOCKERTUG_*` env vars > config file > built-in defaults.

```bash
dockertug config init                 # generate a commented template
dockertug config init --from-cli      # write current CLI flags into config
dockertug config path                 # effective config path
dockertug config show                 # effective values (TOML)
dockertug config show --json          # effective values (JSON, script-friendly)
dockertug config set jobs 8
dockertug config set network.proxy http://127.0.0.1:7890
```

```toml
[general]
platform = "linux/amd64"
jobs = 4                 # concurrent layers
retries = 3              # retries per layer
retry_backoff_ms = 500   # exponential backoff base
timeout_secs = 30
format = "docker-save"   # or "oci"
compress = true          # emit .tar.gz
decompress_layers = true # uncompressed layer.tar for legacy Docker in docker-save mode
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
  <img src="docs/assets/architecture.svg" alt="dockertug architecture: registry fallback, manifest arch selection, concurrent layer download with resume, verify and package" width="1000">
</p>

1. **Parse reference**: `host/repo:tag@digest`, auto-prefix `library/`.
2. **Pick endpoint**: mirrors + official URL form a candidate chain; `GET /v2/` probes the auth challenge.
3. **Authenticate**: parse `WWW-Authenticate`, request a Bearer token; auto-renew on 401.
4. **Select platform**: match `os/arch[/variant]` in index/manifest list; attestation entries filtered out.
5. **Download layers**: N-way concurrent; `.part` + `Range` resume; exponential backoff on 429/5xx; delete and redownload on sha256 mismatch.
6. **Package**: docker-save streams tar (decompress layers and verify DiffID) or OCI layout (layers copied as-is).

## Output formats

| Format | Flag | Artifact layout | Best for |
|---|---|---|---|
| docker-save (default) | `--format docker-save` | `<id>/layer.tar`, `manifest.json`, `repositories`, optional outer gzip | All Docker versions / podman / nerdctl |
| OCI image layout | `--format oci` | `oci-layout`, `index.json`, `blobs/sha256/*` | Docker 25+, podman, skopeo, ctr; no decompression, fastest |

```bash
docker load -i image.tar.gz
skopeo copy oci-archive:image.tar docker-daemon:IMAGE:TAG
```

## Why dockertug

| Dimension | Traditional (install Docker locally, then save) | dockertug |
|---|---|---|
| Download-side dependency | Docker daemon + root | Single binary, no daemon |
| Mirrors | Edit daemon.json and restart service | Config or `--mirror`, automatic multi-source fallback |
| Progress feedback | Docker's own output | Per-layer progress, speed, ETA; quietable / scriptable |
| Resuming | Varies by tool | `.part` + HTTP Range, persisted only after verification |
| Integrity | Depends on upper-layer tools | Layer digest + DiffID double verification |
| Multi-arch | Requires buildx / manifest ops | `--platform` selects directly |

## Installation

### Which edition?

| | 🖥️ GUI | ⌨️ CLI |
|---|---|---|
| Best for | Desktop point-and-click, visual progress, platform dropdown | Scripts, CI, servers, batch jobs, remote SSH |
| Tech | Tauri 2 (Rust + system WebView), no bundled Chromium | Pure Rust single file |
| Form | **Single executable, double-click to run, no install** | **Single executable, invoked from CLI** |
| Size | ~12 MB (uses system WebView) | ~3 MB |
| Memory | Low (reuses system WebView process) | Extremely low |
| Artifact compatibility | ✅ identical to CLI | ✅ identical to GUI |

**Artifact names follow** `dockertug-{version}-{cli|gui}-{platform}-{arch}`: platform is always `windows` / `macos` / `linux`, arch is always `x86_64` / `aarch64` / `armv7`, consistent across editions and toolchains — no `apple` / `darwin` / `osx` aliases. Rust target triples are used for compilation only and never appear in artifact names.

**GUI download (portable, no installer)**: grab the single executable for your platform from [Releases](https://github.com/ygxiuming/dockertug/releases) and run it:

| Platform / arch | Download file |
|---|---|
| Windows x86_64 | `dockertug-gui-<version>-windows-x86_64.exe` |
| macOS aarch64 (Apple Silicon) | `dockertug-gui-<version>-macos-aarch64` |
| Linux x86_64 | `dockertug-gui-<version>-linux-x86_64` |

> On macOS / Linux, grant execute permission first: `chmod +x dockertug-gui-*`. No msi / dmg / deb installers are provided on any platform — the portable form is consistent everywhere.

**CLI download**: on the same page find `dockertug-cli-<version>-<platform>-<arch>` archives, extract and run.

Every release asset has a `.sha256` sidecar. Verify after download:

```bash
# GUI portable (raw binary) — Linux / macOS
sha256sum -c dockertug-gui-<version>-linux-x86_64.sha256
chmod +x dockertug-gui-<version>-linux-x86_64 && ./dockertug-gui-<version>-linux-x86_64

# CLI archive — Linux / macOS
sha256sum -c dockertug-cli-<version>-macos-aarch64.tar.gz.sha256
tar -xzf dockertug-cli-<version>-macos-aarch64.tar.gz

# Windows (PowerShell)
Get-FileHash .\dockertug-gui-<version>-windows-x86_64.exe -Algorithm SHA256
```

### CLI artifact matrix

| Platform | Arch | Artifact filename | Compile target (internal only) |
|---|---|---|---|
| Linux | x86_64 | `dockertug-cli-<version>-linux-x86_64.tar.gz` | `x86_64-unknown-linux-gnu` |
| Linux | x86_64-musl | `dockertug-cli-<version>-linux-x86_64-musl.tar.gz` | `x86_64-unknown-linux-musl` |
| Linux | aarch64 | `dockertug-cli-<version>-linux-aarch64.tar.gz` | `aarch64-unknown-linux-gnu` |
| Linux | armv7 | `dockertug-cli-<version>-linux-armv7.tar.gz` | `armv7-unknown-linux-gnueabihf` |
| Windows | x86_64 | `dockertug-cli-<version>-windows-x86_64.zip` | `x86_64-pc-windows-msvc` |
| Windows | aarch64 | `dockertug-cli-<version>-windows-aarch64.zip` | `aarch64-pc-windows-msvc` |
| macOS | x86_64 | `dockertug-cli-<version>-macos-x86_64.tar.gz` | `x86_64-apple-darwin` |
| macOS | aarch64 | `dockertug-cli-<version>-macos-aarch64.tar.gz` | `aarch64-apple-darwin` |

<details>
<summary>Build from source</summary>

```bash
git clone https://github.com/ygxiuming/dockertug.git
cd dockertug
cargo build --release
./target/release/dockertug --help
```

On networks behind the Great Firewall, the repo's bundled `.cargo/config.toml` (rsproxy sparse index) helps.

</details>

## FAQ

**Q: No progress bar in CI logs?**
A: indicatif auto-hides when stdout is not a TTY to avoid log spam; logs and the final summary still print. Use `-q` for fully quiet.

**Q: Can I delete `.part` files?**
A: Yes, you only lose resume capability — the next run downloads from zero and verifies.

**Q: What if a mirror returns 404?**
A: It automatically falls back to the next source; if all fail, each source's specific error is listed.

**Q: Docker schema v1 images?**
A: Not supported — only OCI / Docker manifest v2; v1 produces an explicit error.

**Q: Format error when loading the artifact?**
A: Use the default `docker-save` format for older Docker; OCI format needs Docker 25+ or podman/skopeo.

## Contributing

Issues and PRs welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) and [Code of Conduct](CODE_OF_CONDUCT.md) first.

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt -- --check
```

Report security issues per [SECURITY.md](SECURITY.md).

## License

MIT © dockertug contributors. See [LICENSE](LICENSE).

<div align="center">

Made with Rust · Star the repo if it saved you a trip to the air-gapped room ⭐

</div>
