//! 通用工具：容量格式化、文件名净化、流式 sha256、URL 编码。

use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::Path;

/// 人类可读容量，二进制单位（与 docker/curl 的 MiB 口径一致）。
pub fn human_bytes(n: u64) -> String {
    const U: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    if n < 1024 {
        return format!("{} B", n);
    }
    let mut v = n as f64;
    let mut i = 0usize;
    while v >= 1024.0 && i + 1 < U.len() {
        v /= 1024.0;
        i += 1;
    }
    format!("{:.2} {}", v, U[i])
}

/// 人类可读速率。
pub fn human_rate(bps: f64) -> String {
    if !bps.is_finite() || bps <= 0.0 {
        return "--".to_string();
    }
    format!("{}/s", human_bytes(bps as u64))
}

/// 秒数转 mm:ss / hh:mm:ss。
pub fn human_eta(secs: f64) -> String {
    if !secs.is_finite() || secs <= 0.0 {
        return "--:--".to_string();
    }
    let s = secs as u64;
    if s >= 3600 {
        format!("{:02}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

/// 把仓库名/tag 净化成跨平台合法文件名（Windows 下 `/\:*?"<>|` 全部非法）。
pub fn sanitize_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => out.push('_'),
            c if c.is_control() => out.push('_'),
            c => out.push(c),
        }
    }
    if out.is_empty() {
        out.push_str("image");
    }
    out
}

/// 去掉 docker hub 默认的 `library/` 前缀，用于产物命名与 RepoTags。
pub fn short_repo(repo: &str) -> &str {
    repo.strip_prefix("library/").unwrap_or(repo)
}

/// `sha256:abc...` -> `abc...`
pub fn digest_hex(digest: &str) -> &str {
    digest.split_once(':').map(|(_, h)| h).unwrap_or(digest)
}

/// 流式计算文件 sha256（1 MiB 缓冲）。
pub fn sha256_file(path: &Path) -> Result<String> {
    let f = File::open(path).with_context(|| format!("打开 {} 失败", path.display()))?;
    let mut r = BufReader::with_capacity(1 << 20, f);
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = r
            .read(&mut buf)
            .with_context(|| format!("读取 {} 失败", path.display()))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

pub fn sha256_bytes(b: &[u8]) -> String {
    hex::encode(Sha256::digest(b))
}

pub fn ensure_dir(p: &Path) -> Result<()> {
    fs::create_dir_all(p).with_context(|| format!("创建目录 {} 失败", p.display()))
}

pub fn file_len(p: &Path) -> u64 {
    fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

/// query 值编码：保证 `repository:library/x:pull` 这类 scope 被正确转义。
pub fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// 配置里的镜像源可以写 `docker.m.daocloud.io` 或完整 URL，统一成无尾斜杠的 base。
pub fn normalize_base(u: &str) -> String {
    let mut s = u.trim().trim_end_matches('/').to_string();
    if !s.contains("://") {
        s = format!("https://{}", s);
    }
    s
}

/// 从 base URL 里取出 host（`https://a.b:8443/x` -> `a.b:8443`）。
pub fn host_of_base(u: &str) -> String {
    let s = u.split("://").nth(1).unwrap_or(u);
    s.split('/').next().unwrap_or(s).to_string()
}

pub fn truncate(s: &str, n: usize) -> String {
    let t: String = s.chars().take(n).collect();
    if s.chars().count() > n {
        format!("{}...", t)
    } else {
        t
    }
}

/// 读文件魔数判断是否 gzip。
pub fn is_gzip(path: &Path) -> bool {
    let mut buf = [0u8; 2];
    match File::open(path) {
        Ok(mut f) => f
            .read(&mut buf)
            .map(|n| n == 2 && buf[0] == 0x1f && buf[1] == 0x8b)
            .unwrap_or(false),
        Err(_) => false,
    }
}
