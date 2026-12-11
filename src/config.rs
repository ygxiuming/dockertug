//! 配置文件：`dockertug.toml`，默认与可执行文件同目录。
//!
//! 优先级：命令行参数 > 环境变量 > 配置文件 > 内置默认值。
//! 内置默认值以带注释的 TOML 文本形式保存（`DEFAULT_TOML`），`dockertug config init`
//! 直接把它写到磁盘，用户拿到的是带注释的模板，而不是序列化出来的扁平结果。

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const CONFIG_NAME: &str = "dockertug.toml";

pub const DEFAULT_TOML: &str = r#"# dockertug 配置文件
# 与 dockertug 可执行文件放在同一目录即可自动生效；也可以用 --config 指定、DOCKERTUG_CONFIG 环境变量覆盖。
# 优先级：命令行参数 > 环境变量 > 本文件 > 内置默认值。改完直接生效，无需重新生成。

[general]
# 默认目标平台，等价于 --platform；格式 os/arch 或 os/arch/variant
platform = "linux/amd64"
# 并发下载层数。层多时调大（8~16），网络差时调小（2~4）
jobs = 4
# 单层/单请求最大重试次数（含首次，共 retries+1 次）
retries = 3
# 重试初始退避毫秒数，之后按 2 倍递增（500 -> 1000 -> 2000 ...）
retry_backoff_ms = 500
# 单次网络读写超时（秒）
timeout_secs = 30
# 产物格式：
#   docker-save -> 兼容 `docker load -i`，也兼容 podman load / nerdctl load
#   oci         -> OCI 镜像布局（oci-layout + index.json + blobs/sha256），不解压层，最快
format = "docker-save"
# 产物是否再用 gzip 压缩（.tar.gz / .tar）
compress = true
# docker-save 格式下是否把层解压成未压缩的 layer.tar。
# 旧版 docker（<20.10）只认未压缩层，保持 true 最稳；oci 格式忽略此项。
decompress_layers = true
# 产物输出目录
output_dir = "."
# 层缓存目录。断点续传、跨镜像复用、失败重试都依赖它；建议放在空间充足的盘
cache_dir = ".dockertug-cache"
# 打包成功后是否删除缓存里的层文件（默认保留，下次同镜像秒完成）
delete_cache_after = false

[network]
# 代理，支持 http:// https:// socks5:// socks5h://
# 例："http://127.0.0.1:7890"、"socks5://127.0.0.1:7891"
# 留空则自动读取 HTTP_PROXY / HTTPS_PROXY / ALL_PROXY 环境变量
proxy = ""
# 命中这些主机（后缀匹配）时不走代理
no_proxy = ["localhost", "127.0.0.1", "::1"]

[auth]
# 私有仓库账号；建议用 --username/--password 或 DOCKERTUG_USERNAME/DOCKERTUG_PASSWORD，不要写在共享机器上
username = ""
password = ""

# ---------------------------------------------------------------------------
# 镜像源，等价于 docker 的 registry-mirrors：
#   键 = registry 主机名，值 = 镜像源列表（按顺序尝试，全部失败自动回落官方地址）
# 镜像源上仓库路径保持不变（docker.m.daocloud.io/library/alpine 这种形态）
# ---------------------------------------------------------------------------
[mirrors]
"docker.io" = []
# 取消下面一行的注释即可启用国内加速：
# "docker.io" = ["https://docker.m.daocloud.io", "https://dockerproxy.net", "https://hub.rat.dev"]
# "ghcr.io"   = ["https://ghcr.nju.edu.cn"]
# "gcr.io"    = ["https://gcr.nju.edu.cn"]

# 更细的前缀规则（类似 containers-registries.conf 的 [[registry]]）
# prefix   : 匹配的仓库前缀
# mirrors  : 该前缀下的镜像源
# [[registries]]
# prefix = "docker.io"
# mirrors = ["https://docker.m.daocloud.io"]
"#;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub network: Network,
    pub auth: Auth,
    /// 主机名 -> 镜像源列表
    pub mirrors: BTreeMap<String, Vec<String>>,
    /// 前缀级镜像规则，优先于 mirrors 精确键匹配
    pub registries: Vec<RegistryRule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub platform: String,
    pub jobs: usize,
    pub retries: u32,
    pub retry_backoff_ms: u64,
    pub timeout_secs: u64,
    pub format: String,
    pub compress: bool,
    pub decompress_layers: bool,
    pub output_dir: String,
    pub cache_dir: String,
    pub delete_cache_after: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Network {
    pub proxy: String,
    pub no_proxy: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Auth {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RegistryRule {
    pub prefix: String,
    pub location: Option<String>,
    pub mirrors: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        // 注意：不能用 toml::from_str(DEFAULT_TOML) 来构造默认值。
        // 容器级 #[serde(default)] 在缺字段时会回调 Config::default()，那样会无限递归。
        Config {
            general: General::default(),
            network: Network::default(),
            auth: Auth::default(),
            mirrors: BTreeMap::new(),
            registries: Vec::new(),
        }
    }
}

impl Default for General {
    fn default() -> Self {
        General {
            platform: "linux/amd64".into(),
            jobs: 4,
            retries: 3,
            retry_backoff_ms: 500,
            timeout_secs: 30,
            format: "docker-save".into(),
            compress: true,
            decompress_layers: true,
            output_dir: ".".into(),
            cache_dir: ".dockertug-cache".into(),
            delete_cache_after: false,
        }
    }
}

impl Default for Network {
    fn default() -> Self {
        Network {
            proxy: String::new(),
            no_proxy: vec!["localhost".into(), "127.0.0.1".into(), "::1".into()],
        }
    }
}

/// 可执行文件所在目录。缓存、默认配置都放这里（"生成在当前可执行文件同目录"）。
pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|x| x.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn default_config_path() -> PathBuf {
    exe_dir().join(CONFIG_NAME)
}

fn env_config_path() -> Option<PathBuf> {
    std::env::var("DOCKERTUG_CONFIG")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
}

/// 自动探测顺序：exe 同目录 -> 当前工作目录。
fn auto_config_path() -> Option<PathBuf> {
    let cands = [exe_dir().join(CONFIG_NAME), PathBuf::from(CONFIG_NAME)];
    cands.into_iter().find(|p| p.exists())
}

impl Config {
    /// 加载配置，返回 (配置, 实际读取的路径)。
    pub fn load(explicit: Option<&Path>, no_config: bool) -> Result<(Config, Option<PathBuf>)> {
        if no_config {
            return Ok((Config::default(), None));
        }
        let path = explicit
            .map(|p| p.to_path_buf())
            .or_else(env_config_path)
            .or_else(auto_config_path);
        match path {
            Some(p) if p.exists() => {
                let text = fs::read_to_string(&p)
                    .with_context(|| format!("读取配置文件 {} 失败", p.display()))?;
                let cfg: Config = toml::from_str(&text)
                    .with_context(|| format!("解析配置文件 {} 失败（TOML 语法错误）", p.display()))?;
                Ok((cfg, Some(p)))
            }
            Some(p) => Ok((Config::default(), Some(p))), // 显式指定但不存在：用默认值，路径留给 init 用
            None => Ok((Config::default(), None)),
        }
    }

    /// 把带注释的模板写到目标路径；已存在且未 --force 时保留用户配置。
    pub fn init_file(path: &Path, force: bool) -> Result<bool> {
        if path.exists() && !force {
            return Ok(false);
        }
        if let Some(dir) = path.parent() {
            if !dir.as_os_str().is_empty() {
                fs::create_dir_all(dir).ok();
            }
        }
        fs::write(path, DEFAULT_TOML)
            .with_context(|| format!("写入配置文件 {} 失败", path.display()))?;
        Ok(true)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let text = toml::to_string_pretty(self).context("序列化配置失败")?;
        if let Some(dir) = path.parent() {
            if !dir.as_os_str().is_empty() {
                fs::create_dir_all(dir).ok();
            }
        }
        fs::write(path, text).with_context(|| format!("写入配置文件 {} 失败", path.display()))
    }

    /// `dockertug config set <key> <value>`，只支持标量键，数组键用 add-mirror/remove-mirror。
    pub fn set_key(&mut self, key: &str, val: &str) -> Result<()> {
        let k = key.trim().trim_start_matches("--");
        match k {
            "platform" | "general.platform" => self.general.platform = val.to_string(),
            "jobs" | "general.jobs" => self.general.jobs = parse_num(val, "jobs")?,
            "retries" | "general.retries" => self.general.retries = parse_num(val, "retries")?,
            "retry_backoff_ms" | "general.retry_backoff_ms" => {
                self.general.retry_backoff_ms = parse_num(val, "retry_backoff_ms")?
            }
            "timeout_secs" | "general.timeout_secs" => {
                self.general.timeout_secs = parse_num(val, "timeout_secs")?
            }
            "format" | "general.format" => {
                if val != "docker-save" && val != "oci" {
                    bail!("format 只能是 docker-save 或 oci");
                }
                self.general.format = val.to_string()
            }
            "compress" | "general.compress" => self.general.compress = parse_bool(val)?,
            "decompress_layers" | "general.decompress_layers" => {
                self.general.decompress_layers = parse_bool(val)?
            }
            "output_dir" | "general.output_dir" => self.general.output_dir = val.to_string(),
            "cache_dir" | "general.cache_dir" => self.general.cache_dir = val.to_string(),
            "delete_cache_after" | "general.delete_cache_after" => {
                self.general.delete_cache_after = parse_bool(val)?
            }
            "proxy" | "network.proxy" => self.network.proxy = val.to_string(),
            "username" | "auth.username" => self.auth.username = val.to_string(),
            "password" | "auth.password" => self.auth.password = val.to_string(),
            other => bail!("不支持的配置项: {}（可用项见 dockertug config show）", other),
        }
        Ok(())
    }

    pub fn add_mirror(&mut self, host: &str, url: &str) {
        let e = self.mirrors.entry(host.to_string()).or_default();
        let u = url.trim().to_string();
        if !e.iter().any(|x| x == &u) {
            e.push(u);
        }
    }

    pub fn remove_mirror(&mut self, host: &str, url: &str) {
        if let Some(list) = self.mirrors.get_mut(host) {
            list.retain(|x| x != url);
            if list.is_empty() {
                self.mirrors.remove(host);
            }
        }
    }

    /// 解析缓存目录，相对路径按 exe 所在目录解析（与配置文件位置一致）。
    pub fn cache_dir(&self) -> PathBuf {
        let p = PathBuf::from(&self.general.cache_dir);
        if p.is_absolute() {
            p
        } else {
            exe_dir().join(p)
        }
    }

    pub fn output_dir(&self) -> PathBuf {
        PathBuf::from(&self.general.output_dir)
    }
}

fn parse_num<T: std::str::FromStr>(v: &str, name: &str) -> Result<T> {
    v.trim()
        .parse::<T>()
        .map_err(|_| anyhow::anyhow!("{} 的值 `{}` 不是合法数字", name, v))
}

fn parse_bool(v: &str) -> Result<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        other => bail!("`{}` 不是合法布尔值（true/false）", other),
    }
}
