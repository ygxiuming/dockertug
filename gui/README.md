# dockertug GUI

dockertug 的图形界面版本。**和 CLI 共用同一套下载 / 校验 / 打包核心**，只是换了一层可视化外壳。

<p align="center">
  <img src="../docs/assets/gui-preview.svg" alt="dockertug GUI 界面：左侧拉取配置，右侧实时进度与日志" width="900">
</p>
<p align="center"><sub>绿色版单个可执行文件，双击即用；平台默认 linux/amd64，可下拉切换</sub></p>

<p align="center">
  <img src="../docs/assets/architecture.svg" alt="与 CLI 共用核心库" width="760">
</p>

---

## 为什么选 Tauri 2（技术栈选型）

需求是：**内存占用低、文件小、可打包各平台、界面好看炫酷**。把主流桌面方案逐条对比：

| 方案 | 安装包体积 | 运行时内存 | 跨三平台 | 界面表现力 | 复用现有 Rust 核心 |
|---|---|---|---|---|---|
| **Tauri 2** ✅ | **3–8 MB** | **低**（用系统 WebView） | ✅ Win/mac/Linux | ⭐⭐⭐⭐⭐（Web 技术，动画/渐变随心） | ✅ 直接调用 Rust 库 |
| Electron | 80–150 MB | 高（自带 Chromium） | ✅ | ⭐⭐⭐⭐⭐ | ❌ 要重写 Node 版核心 |
| egui / iced（纯 Rust） | 3–8 MB | 极低 | ✅ | ⭐⭐（偏工具风，做炫酷 UI 很费力） | ✅ |
| Flutter Desktop | 20–40 MB | 中 | ✅ | ⭐⭐⭐⭐ | ❌ 要重写 Dart 版核心 |
| PyQt / PySide | 40–100 MB | 中高 | ✅ | ⭐⭐⭐ | ❌ 要重写 Python 版核心 |

**结论：Tauri 2 是唯一同时满足「小 + 省内存 + 跨平台 + 炫酷 UI + 零重写核心」的方案。**

- 后端是 Rust → 直接 `dockertug` 库依赖，业务逻辑一字不改
- 前端是 Web → CSS 渐变 / 流光 / 玻璃拟态 / 动态网格，视觉上限最高
- 用系统 WebView（Windows WebView2 / macOS WKWebView / Linux WebKitGTK），不随包携带浏览器引擎 → 体积和内存都远低于 Electron

代价：Windows 7 等老系统没有 WebView2（Win10 1803+ / Win11 自带），这类用户用 CLI 版即可——这正是「双版本发布」的意义。

## 功能

- 镜像引用解析 + 一键「解析」拉取可选平台列表，点击 chip 直接选平台
- 实时总进度条 + 逐层进度条、速率、ETA
- 镜像源、代理、私有仓库账号、并发/重试/超时全部可视化配置
- docker-save / OCI 双格式切换，压缩、清缓存开关
- 完成卡片：产物路径、大小、耗时，一键打开目录 / 复制 `docker load` 命令
- 深色霓虹 + 亮色主题切换，纯 CSS 动画，无外部字体/图标请求
- 协作式取消：Ctrl+C 语义，已下载字节保留，重跑自动续传

## 目录结构

```
gui/
├── README.md                 # 本文件
├── icon.svg                  # 应用图标源（cargo tauri icon 的输入）
├── package.json              # 仅为了拿到 @tauri-apps/api 的 JS 文件
├── web/                      # 前端：零构建、纯静态
│   ├── index.html
│   ├── styles.css            # 全部视觉样式（深色霓虹 + 亮色主题）
│   ├── app.js                # 前端逻辑（Tauri command 调用 + 事件渲染）
│   └── vendor/               # @tauri-apps/api 的 core/event 模块（约 30 KB）
└── src-tauri/
    ├── Cargo.toml            # 依赖 dockertug 库（path = "../.."）
    ├── tauri.conf.json
    ├── capabilities/default.json
    ├── build.rs
    ├── icons/                # 由 icon.svg 生成的全平台图标
    └── src/
        ├── main.rs
        └── lib.rs            # Tauri commands + 事件桥（很薄，业务全在 dockertug 库）
```

## 本地开发

前置：Rust 1.74+、Node 18+（只为拿 `@tauri-apps/api`）、系统 WebView。

```bash
cd gui
npm install                       # 拉取 @tauri-apps/api；vendor/ 已随仓库提交，此步可跳过
cargo tauri dev                   # 启动开发窗口（热重载前端）
```

Windows 若提示缺 WebView2，装 [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)。
Linux 需 `libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev patchelf`（见 release.yml）。

## 打包

```bash
cd gui
cargo tauri build
```

产物在 `src-tauri/target/release/bundle/`：
- Windows → `msi/` 与 `nsis/` 下的 `.msi` / `.exe`
- macOS → `dmg/` 下的 `.dmg`（`.app` 在 `macos/`）
- Linux → `deb/` 下的 `.deb`、`appimage/` 下的 `.AppImage`

想换图标：改 `icon.svg` 后运行 `cargo tauri icon icon.svg -o src-tauri/icons`。

## 与 CLI 的关系（架构）

```
              ┌──────────────────────────────┐
              │   src/lib.rs（dockertug 库）  │
              │  pull / inspect / list_tags  │
              │  config · registry · download │
              │  pack · util · events 总线    │
              └───────┬──────────────┬───────┘
                      │              │
            ┌─────────┴──────┐  ┌────┴─────────────────┐
            │ CLI (main.rs)  │  │ GUI (src-tauri/lib.rs)│
            │ 终端进度条      │  │ 事件桥 → 前端渲染     │
            └────────────────┘  └──────────────────────┘
```

核心只写一次。CLI 的 `ui.rs` 画 indicatif 进度条；GUI 不画终端，而是注册 `events::set_listener`，把 `ProgressEvent` 转成前端 `dt-event` 事件。两套界面看到的进度数据完全一致。

## 发布

`git push tag v*` 触发 `.github/workflows/release.yml`：
- `build-cli` job：8 个目标的 CLI 压缩包
- `build-gui` job：Windows / macOS / Linux 三平台的 GUI 绿色版裸二进制（无安装包）
- `release` job：把两者合并到同一个 GitHub Release，用户自由选择

产物命名统一为 `dockertug-{cli|gui}-{版本}-{平台}-{架构}`：平台用 `windows` / `macos` / `linux`，架构用 `x86_64` / `aarch64` / `armv7`，不出现 `apple` / `darwin` 别名。Rust target triple 仅用于编译，不进产物名。打包阶段 `bundle.active=false`，因此不触发 WiX / NSIS 下载，构建更快。

详见 [../.github/workflows/release.yml](../.github/workflows/release.yml)。
