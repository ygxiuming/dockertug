//! 镜像引用解析与平台匹配。
//!
//! 支持形态：
//!   alpine
//!   alpine:3.19
//!   library/alpine:3.19
//!   ghcr.io/foo/bar:1.0
//!   registry.local:5000/ns/app@sha256:...
//!   influxdb:1.8.3  +  --registry m.daocloud.io

use anyhow::{bail, Result};
use serde::Deserialize;

/// docker hub 的规范主机名（配置里 macros/mirrors 用它做键）
pub const HUB_HOST: &str = "docker.io";
/// docker hub 的真实 API 地址
pub const HUB_API: &str = "registry-1.docker.io";

#[derive(Debug, Clone)]
pub struct Reference {
    pub host: String,
    pub repo: String,
    pub tag: Option<String>,
    pub digest: Option<String>,
}

impl Reference {
    pub fn parse(input: &str, registry_override: Option<&str>) -> Result<Self> {
        let mut s = input.trim();
        if s.is_empty() {
            bail!("镜像名不能为空");
        }
        // 去掉可能的 scheme 前缀
        if let Some(rest) = s
            .strip_prefix("https://")
            .or_else(|| s.strip_prefix("http://"))
        {
            s = rest;
        }
        if s.is_empty() {
            bail!("镜像名不能为空");
        }

        let (s, digest) = match s.split_once('@') {
            Some((a, b)) => (a, Some(b.trim().to_string())),
            None => (s, None),
        };

        // tag 只能是最后一个 ':' 之后、且该段不含 '/' 的部分
        let (s, tag) = match s.rsplit_once(':') {
            Some((name, t)) if !t.contains('/') && !t.is_empty() => (name, Some(t.to_string())),
            _ => (s, None),
        };

        let (mut host, repo) = match s.split_once('/') {
            Some((first, rest))
                if first.contains('.') || first.contains(':') || first == "localhost" =>
            {
                (first.to_string(), rest.to_string())
            }
            _ => (HUB_HOST.to_string(), s.to_string()),
        };

        let repo = if repo.contains('/') {
            repo
        } else {
            format!("library/{}", repo)
        };

        if let Some(r) = registry_override {
            if !r.trim().is_empty() {
                host = normalize_host(r);
            }
        }

        let tag = if digest.is_some() {
            tag
        } else {
            Some(tag.unwrap_or_else(|| "latest".into()))
        };

        Ok(Reference {
            host: normalize_host(&host),
            repo,
            tag,
            digest,
        })
    }

    /// manifest 请求里用的 reference（digest 优先）
    pub fn manifest_ref(&self) -> &str {
        self.digest
            .as_deref()
            .or(self.tag.as_deref())
            .unwrap_or("latest")
    }

    /// 产物默认文件名主干：`influxdb_1.8.3`、`foo_bar_sha256abc123`
    pub fn output_stem(&self) -> String {
        let repo = crate::util::short_repo(&self.repo);
        let tail = match (&self.tag, &self.digest) {
            (_, Some(d)) => {
                let h = crate::util::digest_hex(d);
                h.chars().take(12).collect::<String>()
            }
            (Some(t), None) => t.clone(),
            _ => "latest".to_string(),
        };
        // 统一净化文件名：Windows 下 : * ? " < > | 等都是非法字符
        crate::util::sanitize_component(&format!("{}_{}", repo, tail))
    }

    /// 打包进 manifest.json / index.json 的 `repo:tag`
    pub fn repo_tag(&self) -> String {
        format!(
            "{}:{}",
            crate::util::short_repo(&self.repo),
            self.tag.as_deref().unwrap_or("latest")
        )
    }
}

pub fn normalize_host(h: &str) -> String {
    let h = h.trim().trim_end_matches('/');
    let h = h.split("://").last().unwrap_or(h);
    match h {
        "index.docker.io" | "registry-1.docker.io" | "registry.docker.io" => HUB_HOST.to_string(),
        other => other.to_string(),
    }
}

/// 规范主机 -> 实际 API 主机
pub fn api_host(host: &str) -> String {
    match host {
        HUB_HOST => HUB_API.to_string(),
        other => other.to_string(),
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct Platform {
    pub architecture: String,
    pub os: String,
    pub variant: Option<String>,
}

impl Platform {
    pub fn new(os: &str, arch: &str, variant: Option<&str>) -> Self {
        Platform {
            os: os.to_string(),
            architecture: arch.to_string(),
            variant: variant.map(|v| v.to_string()),
        }
    }

    /// 解析 `linux/amd64`、`linux/arm/v7`、`linux`（等价 linux/amd64）
    pub fn parse(s: &str) -> Result<Self> {
        let s = s.trim();
        let parts: Vec<&str> = s.split('/').filter(|x| !x.is_empty()).collect();
        match parts.len() {
            1 => Ok(Platform::new(parts[0], "amd64", None)),
            2 => Ok(Platform::new(parts[0], parts[1], None)),
            n if n >= 3 => Ok(Platform::new(parts[0], parts[1], Some(parts[2]))),
            _ => bail!("平台格式应为 os/arch[/variant]，例如 linux/amd64、linux/arm/v7"),
        }
    }

    pub fn display(&self) -> String {
        match &self.variant {
            Some(v) if !v.is_empty() => format!("{}/{}/{}", self.os, self.architecture, v),
            _ => format!("{}/{}", self.os, self.architecture),
        }
    }

    /// want 为期望平台；want 未指定 variant 时接受任意 variant
    pub fn matches(&self, want: &Platform) -> bool {
        if !self.os.eq_ignore_ascii_case(&want.os) {
            return false;
        }
        if !self.architecture.eq_ignore_ascii_case(&want.architecture) {
            return false;
        }
        match &want.variant {
            Some(w) if !w.is_empty() => self
                .variant
                .as_deref()
                .map(|v| v.eq_ignore_ascii_case(w))
                .unwrap_or(false),
            _ => true,
        }
    }
}

impl std::fmt::Display for Platform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.display())
    }
}
