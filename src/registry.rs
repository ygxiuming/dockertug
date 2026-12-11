//! registry 协议：endpoint 回落、Bearer token 鉴权、manifest 解析、blob 流式读取、tag 分页。

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine as _;
use serde::Deserialize;
use std::io::Read;
use std::sync::Mutex;
use std::time::Duration;

use crate::config::Config;
use crate::reference::{api_host, Platform, Reference};
use crate::ui::Ui;
use crate::util::{host_of_base, normalize_base, truncate, urlencode};

pub const UA: &str = concat!("dockertug/", env!("CARGO_PKG_VERSION"), " (rust)");

pub const MT_DOCKER_LIST: &str = "application/vnd.docker.distribution.manifest.list.v2+json";
pub const MT_DOCKER_MANIFEST: &str = "application/vnd.docker.distribution.manifest.v2+json";
pub const MT_OCI_INDEX: &str = "application/vnd.oci.image.index.v1+json";
pub const MT_OCI_MANIFEST: &str = "application/vnd.oci.image.manifest.v1+json";

/// 一次请求能接受的所有 manifest 类型。
/// 必须拼成单个逗号分隔的 Accept 头：部分镜像源只读第一行，
/// 用多行 Accept 会被判成 "accept header does not support OCI manifests"。
fn manifest_accept() -> String {
    format!(
        "{}, {}, {}, {}",
        MT_OCI_INDEX, MT_DOCKER_LIST, MT_OCI_MANIFEST, MT_DOCKER_MANIFEST
    )
}

#[derive(Debug, Clone)]
pub struct Endpoint {
    /// 日志里显示的名字
    pub label: String,
    /// `https://registry-1.docker.io` 这种，可能带路径前缀
    pub base: String,
    /// base 的 host，用于 no_proxy 匹配
    pub host: String,
    pub is_mirror: bool,
}

impl Endpoint {
    fn new(label: String, base: String, is_mirror: bool) -> Self {
        let base = normalize_base(&base);
        let host = host_of_base(&base);
        Endpoint {
            label,
            base,
            host,
            is_mirror,
        }
    }
    pub fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, path)
    }
}

/// 带可重试标记的 fetch 错误。
#[derive(Debug, Clone)]
pub struct FetchError {
    pub status: u16,
    pub msg: String,
    pub retryable: bool,
}

impl FetchError {
    pub fn new(status: u16, msg: String, retryable: bool) -> Self {
        FetchError {
            status,
            msg,
            retryable,
        }
    }
    pub fn retryable_status(code: u16) -> bool {
        code == 0 || code == 408 || code == 425 || code == 429 || (500..600).contains(&code)
    }
    fn from_status(code: u16, body: &str) -> Self {
        FetchError::new(
            code,
            format!("HTTP {} {}", code, truncate(body.trim(), 200)),
            FetchError::retryable_status(code),
        )
    }
    pub fn from_ureq(e: ureq::Error, url: &str) -> Self {
        match e {
            ureq::Error::Status(code, resp) => {
                let body = resp.into_string().unwrap_or_default();
                let mut err = FetchError::from_status(code, &body);
                err.msg = format!("{} ({})", err.msg, url);
                err
            }
            ureq::Error::Transport(t) => {
                FetchError::new(0, format!("网络错误: {} ({})", t, url), true)
            }
        }
    }
    pub fn is_not_found(&self) -> bool {
        self.status == 404 || self.status == 401 || self.status == 403
    }
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.msg)
    }
}
impl std::error::Error for FetchError {}

pub type FetchResult<T> = std::result::Result<T, FetchError>;

// ---------------------------------------------------------------------------
// HTTP 客户端构建：代理（http/https/socks5）+ 环境变量 + no_proxy + 超时
// ---------------------------------------------------------------------------

pub fn build_agent(cfg: &Config, host: &str) -> Result<ureq::Agent> {
    let secs = cfg.general.timeout_secs.max(5);
    let mut b = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(secs))
        // 读超时是"空闲超时"，不是总时长：大层慢速下载不会被误杀
        .timeout_read(Duration::from_secs(secs.max(30)))
        .timeout_write(Duration::from_secs(secs))
        .user_agent(UA);

    let no_proxy = no_proxy_list(cfg);
    if let Some(proxy) = effective_proxy(cfg) {
        if !host_bypassed(host, &no_proxy) {
            let px =
                ureq::Proxy::new(&proxy).with_context(|| format!("代理地址无法解析: {}", proxy))?;
            b = b.proxy(px);
        }
    }
    Ok(b.build())
}

/// 配置文件 + 系统 NO_PROXY 合并（curl/docker 兼容）
fn no_proxy_list(cfg: &Config) -> Vec<String> {
    let mut list = cfg.network.no_proxy.clone();
    for key in ["NO_PROXY", "no_proxy"] {
        if let Ok(v) = std::env::var(key) {
            for item in v.split(',') {
                let s = item.trim().to_string();
                if !s.is_empty() && !list.contains(&s) {
                    list.push(s);
                }
            }
        }
    }
    list
}

/// 配置里没写代理时回落环境变量（curl/docker 的习惯：ALL_PROXY 优先）。
fn effective_proxy(cfg: &Config) -> Option<String> {
    let p = cfg.network.proxy.trim();
    if !p.is_empty() {
        return Some(p.to_string());
    }
    let envs = [
        "ALL_PROXY",
        "all_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ];
    envs.into_iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.trim().is_empty()))
}

fn host_bypassed(host: &str, list: &[String]) -> bool {
    if list.iter().any(|x| x.trim() == "*") {
        return true;
    }
    list.iter().any(|p| {
        let p = p.trim().trim_start_matches('.').to_ascii_lowercase();
        if p.is_empty() {
            return false;
        }
        let h = host.to_ascii_lowercase();
        h == p || h.ends_with(&format!(".{}", p)) || h.starts_with(&format!("{}:", p))
    })
}

// ---------------------------------------------------------------------------
// 鉴权
// ---------------------------------------------------------------------------

fn parse_challenge(h: &str) -> Option<(String, String, Option<String>)> {
    let h = h.trim();
    let (scheme, params) = h.split_once(' ')?;
    let mut realm: Option<String> = None;
    let mut service: Option<String> = None;
    for kv in params.split(',') {
        let Some((k, v)) = kv.split_once('=') else {
            continue;
        };
        let v = v.trim().trim_matches('"').to_string();
        match k.trim().to_ascii_lowercase().as_str() {
            "realm" => realm = Some(v),
            "service" => service = Some(v),
            _ => {}
        }
    }
    Some((scheme.to_ascii_lowercase(), realm?, service))
}

fn basic_header(user: &str, pass: &str) -> String {
    let raw = format!("{}:{}", user, pass);
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(raw)
    )
}

fn fetch_token(
    agent: &ureq::Agent,
    realm: &str,
    service: Option<&str>,
    repo: &str,
    user: &str,
    pass: &str,
) -> FetchResult<String> {
    let scope = format!("repository:{}:pull", repo);
    let mut query = format!("scope={}", urlencode(&scope));
    if let Some(s) = service {
        query.push_str(&format!("&service={}", urlencode(s)));
    }
    let sep = if realm.contains('?') { '&' } else { '?' };
    let url = format!("{}{}{}", realm, sep, query);

    let mut req = agent
        .get(&url)
        .set("Accept", "application/json")
        .set("User-Agent", UA);
    if !user.is_empty() || !pass.is_empty() {
        req = req.set("Authorization", &basic_header(user, pass));
    }
    match req.call() {
        Ok(resp) => {
            let body = resp.into_string().unwrap_or_default();
            parse_token_body(&body).ok_or_else(|| {
                FetchError::new(
                    200,
                    format!("token 响应中没有 token 字段: {}", truncate(&body, 200)),
                    false,
                )
            })
        }
        Err(e) => Err(FetchError::from_ureq(e, &url)),
    }
}

fn parse_token_body(body: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    v.get("token")
        .or_else(|| v.get("access_token"))
        .and_then(|t| t.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

/// 探测 `/v2/` 并拿到访问凭证；不需要鉴权的仓库返回空串。
fn probe_token(
    agent: &ureq::Agent,
    ep: &Endpoint,
    repo: &str,
    user: &str,
    pass: &str,
) -> FetchResult<String> {
    let url = ep.url("/v2/");
    match agent.get(&url).set("User-Agent", UA).call() {
        Ok(resp) => {
            // 少数私有仓库匿名也返回 200
            let _ = resp.into_string();
            Ok(String::new())
        }
        Err(ureq::Error::Status(401, resp)) => {
            let wa = resp.header("www-authenticate").unwrap_or("").to_string();
            let _ = resp.into_string();
            let (scheme, realm, service) = parse_challenge(&wa).ok_or_else(|| {
                FetchError::new(
                    401,
                    format!("无法解析 WWW-Authenticate 头: `{}`", truncate(&wa, 120)),
                    false,
                )
            })?;
            if scheme == "basic" {
                return Ok(basic_header(user, pass));
            }
            fetch_token(agent, &realm, service.as_deref(), repo, user, pass)
        }
        Err(ureq::Error::Status(code, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            Err(FetchError::from_status(code, &body))
        }
        Err(ureq::Error::Transport(t)) => Err(FetchError::new(
            0,
            format!("连接 {} 失败: {}", url, t),
            true,
        )),
    }
}

// ---------------------------------------------------------------------------
// manifest 结构
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct Descriptor {
    #[serde(rename = "mediaType")]
    pub media_type: String,
    pub digest: String,
    pub size: u64,
    pub urls: Vec<String>,
    pub platform: Option<Platform>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct ImageManifest {
    #[serde(rename = "schemaVersion")]
    pub schema_version: u32,
    #[serde(rename = "mediaType")]
    pub media_type: Option<String>,
    pub config: Descriptor,
    pub layers: Vec<Descriptor>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
struct ImageIndex {
    #[serde(rename = "mediaType")]
    media_type: Option<String>,
    manifests: Vec<Descriptor>,
}

#[derive(Debug, Clone)]
pub struct TagPage {
    pub tags: Vec<String>,
    pub next: Option<String>,
}

// ---------------------------------------------------------------------------
// Session
// ---------------------------------------------------------------------------

pub struct Session {
    pub endpoint: Endpoint,
    pub agent: ureq::Agent,
    pub repo: String,
    token: Mutex<String>,
    username: String,
    password: String,
}

impl Session {
    fn auth_header(&self) -> Option<String> {
        let t = self.token.lock().unwrap().clone();
        if t.is_empty() {
            None
        } else if t.starts_with("Basic ") || t.starts_with("Bearer ") {
            Some(t)
        } else {
            Some(format!("Bearer {}", t))
        }
    }

    fn reauth(&self) -> FetchResult<()> {
        let t = probe_token(
            &self.agent,
            &self.endpoint,
            &self.repo,
            &self.username,
            &self.password,
        )?;
        *self.token.lock().unwrap() = t;
        Ok(())
    }

    /// 带一次 401 自动续签的 GET。
    fn get(&self, url: &str, accept: &str, range_from: Option<u64>) -> FetchResult<ureq::Response> {
        for attempt in 0..2u8 {
            let mut req = self
                .agent
                .get(url)
                .set("User-Agent", UA)
                .set("Accept", accept);
            if let Some(off) = range_from {
                req = req.set("Range", &format!("bytes={}-", off));
                // 断点续传要求内容未变，服务端不支持就忽略
                req = req.set("Accept-Encoding", "identity");
            }
            if let Some(t) = self.auth_header() {
                req = req.set("Authorization", &t);
            }
            match req.call() {
                Ok(resp) => return Ok(resp),
                Err(ureq::Error::Status(401, resp)) if attempt == 0 => {
                    let _ = resp.into_string();
                    self.reauth()?;
                }
                Err(e) => return Err(FetchError::from_ureq(e, url)),
            }
        }
        Err(FetchError::new(
            401,
            format!("token 刷新后仍 401: {}", url),
            false,
        ))
    }

    /// 取 manifest 原始字节 + media type + 规范 digest。
    pub fn fetch_manifest(&self, reference: &str) -> FetchResult<(Vec<u8>, String, String)> {
        let url = self
            .endpoint
            .url(&format!("/v2/{}/manifests/{}", self.repo, reference));
        let resp = self.get(&url, &manifest_accept(), None)?;
        let ctype = resp
            .header("content-type")
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
        let header_digest = resp.header("docker-content-digest").map(|s| s.to_string());
        let body = resp
            .into_string()
            .map_err(|e| FetchError::new(0, format!("读取 manifest 失败: {}", e), true))?
            .into_bytes();
        let computed = format!("sha256:{}", crate::util::sha256_bytes(&body));
        let digest = header_digest.unwrap_or(computed);
        Ok((body, ctype, digest))
    }

    /// 打开 blob 流。offset>0 时发 Range 请求：
    /// - 206：真正的断点续传
    /// - 200：服务端不支持 Range，调用方需要从头写
    pub fn open_blob(&self, digest: &str, offset: u64) -> FetchResult<BlobResponse> {
        let url = self
            .endpoint
            .url(&format!("/v2/{}/blobs/{}", self.repo, digest));
        let resp = self.get(&url, "*/*", if offset > 0 { Some(offset) } else { None })?;
        let status = resp.status();
        let clen = resp
            .header("content-length")
            .and_then(|s| s.parse::<u64>().ok());
        let content_range = resp.header("content-range").map(|s| s.to_string());
        let total = match (&content_range, clen) {
            (Some(cr), _) if status == 206 => {
                // bytes 1234-9999/10000 -> 10000
                cr.rsplit_once('/')
                    .and_then(|(_, t)| t.trim().parse::<u64>().ok())
            }
            (_, Some(n)) if status == 200 => Some(n),
            (_, Some(n)) if status == 206 => Some(offset + n),
            _ => None,
        };
        Ok(BlobResponse {
            status,
            total,
            reader: resp.into_reader(),
        })
    }

    /// tag 列表（带分页）。
    pub fn list_tags(&self, limit: usize, last: Option<&str>) -> FetchResult<TagPage> {
        let mut path = format!("/v2/{}/tags/list?n={}", self.repo, limit.max(1));
        if let Some(l) = last {
            path.push_str(&format!("&last={}", urlencode(l)));
        }
        let url = self.endpoint.url(&path);
        let resp = self.get(&url, "application/json", None)?;
        let link = resp.header("link").map(|s| s.to_string());
        let body = resp
            .into_string()
            .map_err(|e| FetchError::new(0, format!("读取 tag 列表失败: {}", e), true))?;
        let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| {
            FetchError::new(
                200,
                format!("tag 列表 JSON 解析失败: {} ({})", e, truncate(&body, 160)),
                false,
            )
        })?;
        let tags = v
            .get("tags")
            .and_then(|t| t.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        let next = link.and_then(|l| extract_next(&l));
        Ok(TagPage { tags, next })
    }
}

pub struct BlobResponse {
    pub status: u16,
    pub total: Option<u64>,
    pub reader: Box<dyn Read + Send + Sync + 'static>,
}

fn extract_next(link: &str) -> Option<String> {
    for part in link.split(',') {
        let part = part.trim();
        if part.contains("rel=\"next\"") || part.contains("rel=next") {
            if let Some(start) = part.find('<') {
                if let Some(end) = part.find('>') {
                    return Some(part[start + 1..end].to_string());
                }
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// 端点到会话的解析（镜像源回落）
// ---------------------------------------------------------------------------

pub struct ResolvedManifest {
    pub manifest: ImageManifest,
    pub bytes: Vec<u8>,
    pub media_type: String,
    pub digest: String,
    pub endpoint_label: String,
    pub from_mirror: bool,
    /// 该镜像可选的平台（仅 manifest list 有）
    pub platforms: Vec<Platform>,
}

/// 目标 registry 的候选 endpoint：镜像源在前，官方地址兜底。
pub fn endpoints_for(cfg: &Config, host: &str) -> Vec<Endpoint> {
    let mut out: Vec<Endpoint> = Vec::new();
    let mut push_mirror = |u: &str| {
        let ep = Endpoint::new(format!("镜像源 {}", u), u.to_string(), true);
        if !out.iter().any(|e| e.base == ep.base) {
            out.push(ep);
        }
    };

    // 1) 精确主机名匹配
    if let Some(list) = cfg.mirrors.get(host) {
        for m in list {
            push_mirror(m);
        }
    }
    // 2) 前缀规则
    for rule in &cfg.registries {
        if host.starts_with(rule.prefix.trim()) {
            for m in &rule.mirrors {
                push_mirror(m);
            }
        }
    }
    // 3) 官方地址
    let api = api_host(host);
    out.push(Endpoint::new(
        host.to_string(),
        format!("https://{}", api),
        false,
    ));
    out
}

/// 逐个 endpoint 尝试：鉴权 -> 取 manifest（含多架构选择）。
pub fn resolve(
    cfg: &Config,
    r: &Reference,
    want: &Platform,
    ui: &Ui,
) -> Result<(Session, ResolvedManifest)> {
    let candidates = endpoints_for(cfg, &r.host);
    let mut errors: Vec<String> = Vec::new();

    for ep in candidates {
        ui.debug(&format!("尝试 endpoint {} ({})", ep.label, ep.base));
        let agent = match build_agent(cfg, &ep.host) {
            Ok(a) => a,
            Err(e) => {
                errors.push(format!("{}: {}", ep.label, e));
                continue;
            }
        };
        let spinner = ui.stage(&format!("连接 {} …", ep.label));
        let token = match probe_token(&agent, &ep, &r.repo, &cfg.auth.username, &cfg.auth.password)
        {
            Ok(t) => t,
            Err(e) => {
                spinner.finish_and_clear();
                errors.push(format!("{}: {}", ep.label, e));
                continue;
            }
        };
        spinner.set_message(format!("拉取 manifest（{}）…", ep.label));
        let session = Session {
            endpoint: ep.clone(),
            agent,
            repo: r.repo.clone(),
            token: Mutex::new(token),
            username: cfg.auth.username.clone(),
            password: cfg.auth.password.clone(),
        };
        match resolve_manifest(&session, r, want, ui) {
            Ok(res) => {
                spinner.finish_and_clear();
                return Ok((session, res));
            }
            Err(e) => {
                spinner.finish_and_clear();
                errors.push(format!("{}: {}", ep.label, e));
                if ep.is_mirror {
                    ui.warn(&format!("{} 不可用，回落到下一个源", ep.label));
                }
            }
        }
    }

    bail!("所有镜像源都失败了：\n  - {}", errors.join("\n  - "))
}

fn resolve_manifest(
    session: &Session,
    r: &Reference,
    want: &Platform,
    ui: &Ui,
) -> anyhow::Result<ResolvedManifest> {
    let rref = r.manifest_ref();
    let (bytes, ctype, digest) = session.fetch_manifest(rref).map_err(|e| anyhow!("{}", e))?;

    // 判断是 index 还是单镜像 manifest：优先看 media type，退回到 JSON 结构
    let is_index = matches!(ctype.as_str(), MT_DOCKER_LIST | MT_OCI_INDEX)
        || serde_json::from_slice::<ImageIndex>(&bytes)
            .map(|i| !i.manifests.is_empty())
            .unwrap_or(false);

    if is_index {
        let index: ImageIndex =
            serde_json::from_slice(&bytes).context("manifest index 解析失败")?;
        if index.manifests.is_empty() {
            bail!("manifest list 为空");
        }
        let chosen = index.manifests.iter().find(|d| match &d.platform {
            Some(p) => p.matches(want),
            None => false,
        });
        let Some(chosen) = chosen else {
            let list: Vec<String> = index
                .manifests
                .iter()
                .map(|d| {
                    d.platform
                        .as_ref()
                        .map(|p| p.display())
                        .unwrap_or_else(|| "unknown".into())
                })
                .collect();
            bail!(
                "该镜像没有 {} 架构。可选架构：{}（用 --platform 指定）",
                want.display(),
                list.join(", ")
            );
        };
        ui.debug(&format!(
            "选择平台 {} -> {}",
            chosen
                .platform
                .as_ref()
                .map(|p| p.display())
                .unwrap_or_default(),
            chosen.digest
        ));

        // 用 digest 再取一次具体平台的 manifest
        let (bytes2, ctype2, digest2) = session
            .fetch_manifest(&chosen.digest)
            .map_err(|e| anyhow!("{}", e))?;
        if !digest2.ends_with(crate::util::digest_hex(&chosen.digest)) {
            ui.warn(&format!(
                "manifest digest 与 list 中记录不一致（期望 {}，实际 {}）",
                chosen.digest, digest2
            ));
        }
        let manifest: ImageManifest =
            serde_json::from_slice(&bytes2).context("镜像 manifest 解析失败")?;
        if manifest.layers.is_empty() {
            bail!("manifest 中没有 layer，可能是 schema v1 镜像，本工具不支持");
        }
        return Ok(ResolvedManifest {
            manifest,
            bytes: bytes2,
            media_type: if ctype2.is_empty() {
                MT_DOCKER_MANIFEST.to_string()
            } else {
                ctype2
            },
            digest: digest2,
            endpoint_label: session.endpoint.label.clone(),
            from_mirror: session.endpoint.is_mirror,
            platforms: index
                .manifests
                .iter()
                .filter_map(|d| d.platform.clone())
                // OCI 索引里带 unknown/unknown 的 attestation 条目，不展示给用户
                .filter(|p| {
                    !p.os.eq_ignore_ascii_case("unknown")
                        && !p.architecture.eq_ignore_ascii_case("unknown")
                })
                .collect(),
        });
    }

    let manifest: ImageManifest =
        serde_json::from_slice(&bytes).context("镜像 manifest 解析失败")?;
    if manifest.layers.is_empty() {
        bail!("manifest 中没有 layer（schema v1 或损坏的 manifest），本工具不支持");
    }
    Ok(ResolvedManifest {
        manifest,
        bytes,
        media_type: if ctype.is_empty() {
            MT_DOCKER_MANIFEST.to_string()
        } else {
            ctype
        },
        digest,
        endpoint_label: session.endpoint.label.clone(),
        from_mirror: session.endpoint.is_mirror,
        platforms: Vec::new(),
    })
}

/// 一次性列全部 tag（跟随 Link 分页）。
pub fn list_all_tags(
    cfg: &Config,
    r: &Reference,
    ui: &Ui,
    page_size: usize,
    max_pages: usize,
) -> Result<Vec<String>> {
    let (session, _) = resolve(cfg, r, &Platform::parse(&cfg.general.platform)?, ui)?;
    let mut all: Vec<String> = Vec::new();
    let mut last: Option<String> = None;
    for _ in 0..max_pages {
        let page = session
            .list_tags(page_size, last.as_deref())
            .map_err(|e| anyhow!("{}", e))?;
        if page.tags.is_empty() {
            break;
        }
        last = page.tags.last().cloned();
        all.extend(page.tags);
        match page.next {
            Some(n) => {
                ui.debug(&format!("分页下一页: {}", n));
                // 用 last 游标继续（比直接跟随 Link 更稳，部分 registry 的 Link 是相对地址）
            }
            None => break,
        }
    }
    all.sort();
    all.dedup();
    Ok(all)
}
