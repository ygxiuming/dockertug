# dockertug 重构：问题定位与改进清单

分析对象是 `D:\Desktop\demo\dget` 里的 Go 实现（下称"参考实现"）。本文件只做技术拆解，代码与产物全部属于 dockertug。

证据编号对应参考实现的具体代码位置；"修复位置"对应 `D:/Desktop/demo/dockertug/src/` 下的 Rust 代码。

---

## 一、你直接提出的 5 个问题

### 1. 下载没有进度条、速度和进度

- **证据 E1**：参考实现 `install.go:349-359` 只有 `[3/12]第3层下载完成` 这种离散里程碑，层内 `io.Copy` 期间无任何反馈。
- **修复**：`src/ui.rs:38` 总进度条、`src/ui.rs:76` 每层独立进度条（含 digest 前 12 位）、`src/ui.rs:124` 速率 EMA + ETA，`src/download.rs:230` 每 128 KiB 写盘后更新。进度写 stderr，stdout 留给机器可读输出；非 TTY 自动隐藏，不污染 CI 日志。
- **状态**：已实现。非 TTY 环境下看不到动态条是正常的，真实终端可见。

### 2. 不能像 docker 一样配置镜像源

- **证据 E2**：参考实现 `cmd/dget/main.go:24` 只有单个 `-registry` 字符串，`install.go:91` 直接硬编码 `https://<registry>/v2/`；换源即完全替换，无多源顺序回落。
- **修复**：`src/config.rs:15` 的 `[mirrors]`（按主机名）与 `[[registries]]`（按前缀），`src/registry.rs:452` 生成"镜像源 1 → 镜像源 2 → 官方地址"的候选链，任一环节失败自动回落；`--mirror URL` 可重复，临时覆盖配置。
- **实测**：`config add-mirror docker.io https://docker.1panel.live` 后，直接 `dockertug alpine:3.20` 走镜像源成功。

### 3. 代理必须写在命令后面

- **证据 E3**：参考实现 `cmd/dget/main.go:56-66` 仅解析 `-proxy`，且只支持 `http` 代理，不读环境变量，无 `no_proxy`。
- **修复**：`src/registry.rs:109` / `src/registry.rs:129` / `src/registry.rs:148`：优先级为 `--proxy` > `DOCKERTUG_PROXY` > `[network].proxy` > `ALL_PROXY/HTTPS_PROXY/http_proxy`；支持 `http://`、`https://`、`socks5://`、`socks5h://`；按 host 后缀匹配 `no_proxy`；连接/读/写超时独立配置。
- **状态**：已实现；本机因沙箱代理封锁 docker.io，实测改走镜像源完成。

### 4. 参数要能在可执行文件旁生成配置文件

- **证据 E4**：参考实现无任何配置文件读写。
- **修复**：`src/config.rs:13` 固定文件名 `dockertug.toml`（原文笔误见下），`src/config.rs:183` 自动探测"exe 同目录 → cwd"，`src/config.rs:219` 生成带完整中文注释的模板；`src/main.rs:428` 的 `config init --from-cli` 把当前生效参数（含 `--platform/-j/--retries/--mirror/--proxy`）落盘；`config set`、`config add-mirror`、`config show --json` 支持定点修改与脚本消费。
- **实测**：`dockertug --platform linux/arm64 -j 8 --retries 5 --mirror https://docker.1panel.live config init --from-cli --path out/from-cli.toml --force` 生成的文件中四项值全部正确。

> 配置文件名更正：实际为 `dockertug.toml`，环境变量前缀为 `DOCKERTUG_`。

### 5. 下载失败的层无法断点续下

- **证据 E5**：参考实现 `install.go:534` 用 `os.OpenFile(..., O_CREATE|O_TRUNC|O_WRONLY)` 打开 `.part`，每次都截断；`install.go:502-507` 请求里根本没有 `Range` 头。所谓"缓存"仅判断 `layer.tar` 是否存在。
- **修复**：`src/download.rs:37` `.part` 路径按 digest 命名并跨次复用；`src/download.rs:230` 以 append 方式打开，带 `Range: bytes=N-`；`src/registry.rs:397` 识别 206/200 并读取 `Content-Range`；服务端不支持 Range 时自动从头重下；`src/download.rs:139` 校验 sha256 通过后才 rename 成正式 blob。
- **实测**：本地保留 2,244,599 字节 `.part`，重跑输出
  `调试: 层 17a39c0ba978 断点续传：本地已有 2244599 字节，服务端返回 HTTP 206`，
  续传后打包成功，`docker load` 通过。

---

## 二、读代码时额外发现的问题（均已处理或明确标注）

### 6. 完全没有内容校验

- **E6**：参考实现全文没有对层 digest 做任何 sha256 比对；下载内容错误、被镜像源篡改、截断都可能被静默打包。
- **修复**：`src/download.rs:150` 附近逐层校验 sha256，不符则删 `.part` 重试；`src/pack.rs:159` 解压时计算 DiffID 并与 `config.rootfs.diff_ids` 对账，不一致会给出警告。
- **状态**：已实现。

### 7. 解压错误被吞掉，坏层照样 rename

- **E7**：参考实现 `install.go:539-548`：`io.Copy(dst, greader)` 的返回值赋给 `err` 后没有在 rename 前判断，损坏的 gzip 会被当成正常层。
- **修复**：`src/pack.rs:159` 用 `std::io::copy` 并检查错误，失败直接返回；`src/util.rs:138` 预读 gzip 魔数。
- **状态**：已实现。

### 8. goroutine 写外层 err，数据竞争

- **E8**：参考实现 `install.go:336-345`：并发 goroutine 里 `err = er` 写的是捕获的外层变量，同时 `logrus.Errorf(..., err)` 读的也是它；失败判断完全不可靠。
- **修复**：`src/download.rs:66` 每个 worker 的结果写进 `Mutex<Vec<Option<Result<PathBuf>>>>` 的独立槽位，主流程汇总，`std::thread::scope` 保证生命周期。
- **状态**：已实现。

### 9. 临时目录名在 Windows 非法

- **E9**：参考实现 `install.go:279` 用 `tmp_%s_%s`（repo 含 `/`、tag 含 `:`），Windows 下会生成嵌套目录且冒号非法。
- **修复**：`src/reference.rs:89` 输出名用 `sanitize_component` 统一替换 `/ \ : * ? " < > |` 和控制字符；缓存按 digest 十六进制扁平存放。
- **状态**：已实现。

### 10. tag 列表不翻页；库函数里 os.Exit

- **E10**：参考实现 `install.go:125-148` 只取第一页 tag 且只打印；`install.go:182`、`213` 在库函数里直接 `os.Exit(1/0)`，调用方无法处理错误。
- **修复**：`src/registry.rs:420` 支持 `n`/`last` 游标与 `Link: rel="next"`；`src/main.rs` 所有错误经 `anyhow` 返回，main 统一设置退出码。
- **实测**：`dockertug tag alpine --limit 8 --max-pages 1` 输出 8 个 tag 并统计。

### 11. token 不过期刷新；foreign layer 只试一个 URL

- **E11**：参考实现 token 只取一次；`install.go:509-527` 只尝试 `layer.Urls[0]`，失败即 fatally 退出。
- **修复**：`src/registry.rs:346` 收到 401 自动重新鉴权并重试一次；`src/download.rs:319` 遍历所有 `urls`，网络错误也触发 foreign 源回落。

### 12. Ctrl+C 与打包过程不可控

- **E12**：参考实现 `writeDirToTarGz` 直接写目标文件，中断会留半截产物；每次打包都要把层解压到磁盘再读一遍。
- **修复**：`src/ui.rs:22` Ctrl+C 只置原子标志，下载循环每 64 KiB 检查，已下载字节全部保留；产物先写到目标路径，失败时 `_part` 文件不会伪装成完成品；`src/pack.rs:196` 流式写 tar，临时解压文件可以复用。

### 13. 多架构列表噪声

- **E13**：OCI index 中 attestation 条目会显示成 `unknown/unknown`（实测 alpine:3.20 有 16 项，其中 8 项是噪声）。
- **修复**：`src/registry.rs` 展示平台时过滤 `unknown/unknown`，实测输出 8 个真实平台。

---

## 三、未覆盖项 / 后续可加

| 项 | 现状 | 说明 |
|---|---|---|
| 自签名/私有 CA registry | 未实现 | 当前用 rustls 默认根；需要 `--ca-file` 或 `--insecure` 时再接 `rustls` 自定义 verifier |
| `~/.docker/config.json` 与 credential helper | 未实现 | 目前用 `--username/--password` 或 `DOCKERTUG_*`；企业私有仓库建议接 helper |
| schema v1 镜像 | 明确报错 | 只支持 OCI/Docker manifest v2；遇到 `v1+prettyjws` 会提示不支持 |
| `--insecure-registry` HTTP 源 | 未实现 | 镜像源 URL 目前强制 `https://`；需要裸 HTTP 时改 `normalize_base` 并透传 |
| 速率限制/409 的 Retry-After 头 | 部分实现 | 429/5xx 会按指数退避重试，但未解析 `Retry-After` 精确等待 |
| 磁盘空间预检 | 未实现 | 大镜像可在下载前按 `sum(layer.size)` 检查可用空间 |
| 机器可读进度 | 未实现 | 已有 `config show --json`；可再加 `--progress=json` 供 CI 消费 |

## 四、验证覆盖清单

- 已执行：编译（0 warning）、无参数帮助、配置生成/回读/参数落盘、镜像源下载、docker-save 产物 `docker load`、OCI 产物 `docker load`、4 层并发下载、HTTP 206 断点续传、tag 分页、manifest 平台列表。
- 未执行：HTTPS 代理链实测（沙箱代理封锁 docker.io）、私有仓库 Basic Auth、socks5 代理、schema v1、foreign layer 回落。这几项代码路径存在，但未在本机拿到真实服务端回显，按待验证处理。
