//! 产物打包：
//!   - `docker-save`：`<layerId>/layer.tar` + `manifest.json` + `repositories`，兼容 docker load
//!   - `oci`：`oci-layout` + `index.json` + `blobs/sha256/*`，零解压，可直接给 docker/podman/skopeo
//!
//! docker-save 默认把层解压成未压缩 `layer.tar`（旧 docker 只认这种），
//! 解压时顺便算 DiffID 跟 config.rootfs.diff_ids 对账——这是原 Go 版本完全没有的一层校验。

use anyhow::{Context, Result};
use flate2::write::GzEncoder;
use flate2::Compression;
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use crate::ui::Ui;
use crate::util::{digest_hex, ensure_dir, file_len, is_gzip, sha256_bytes, sha256_file};

pub struct PackInput<'a> {
    /// 完整 repo（含 library/），用于 `repositories`
    pub repo: &'a str,
    /// `influxdb:1.8.3`，用于 RepoTags 与 OCI 注解
    pub repo_tag: &'a str,
    pub config_digest: &'a str,
    pub config_bytes: &'a [u8],
    pub manifest_bytes: &'a [u8],
    pub manifest_media_type: &'a str,
    /// (digest, 本地路径, 大小)
    pub layers: &'a [(String, PathBuf, u64)],
    pub ui: &'a Ui,
}

enum Out {
    Plain(BufWriter<File>),
    Gz(GzEncoder<BufWriter<File>>),
}

impl Write for Out {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Out::Plain(w) => w.write(buf),
            Out::Gz(w) => w.write(buf),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Out::Plain(w) => w.flush(),
            Out::Gz(w) => w.flush(),
        }
    }
}

fn create_out(path: &Path, compress: bool) -> Result<Out> {
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() {
            ensure_dir(dir)?;
        }
    }
    let f = File::create(path).with_context(|| format!("创建 {} 失败", path.display()))?;
    let bw = BufWriter::with_capacity(1 << 20, f);
    Ok(if compress {
        Out::Gz(GzEncoder::new(bw, Compression::new(6)))
    } else {
        Out::Plain(bw)
    })
}

fn finish_out(out: Out) -> Result<()> {
    match out {
        Out::Plain(mut w) => {
            w.flush()?;
        }
        Out::Gz(g) => {
            g.finish().context("写入 gzip 尾失败")?;
        }
    }
    Ok(())
}

type Tar = tar::Builder<Out>;

fn append_dir(tb: &mut Tar, name: &str) -> Result<()> {
    let mut h = tar::Header::new_gnu();
    h.set_entry_type(tar::EntryType::Directory);
    h.set_size(0);
    h.set_mode(0o755);
    h.set_mtime(0);
    h.set_path(format!("{}/", name.trim_end_matches('/')))
        .with_context(|| format!("非法 tar 路径: {}", name))?;
    h.set_cksum();
    tb.append(&h, std::io::empty())?;
    Ok(())
}

fn append_bytes(tb: &mut Tar, name: &str, data: &[u8]) -> Result<()> {
    let mut h = tar::Header::new_gnu();
    h.set_entry_type(tar::EntryType::Regular);
    h.set_size(data.len() as u64);
    h.set_mode(0o644);
    h.set_mtime(0);
    h.set_path(name)
        .with_context(|| format!("非法 tar 路径: {}", name))?;
    h.set_cksum();
    tb.append(&h, data)?;
    Ok(())
}

fn append_file_stream(tb: &mut Tar, name: &str, size: u64, r: &mut impl Read) -> Result<()> {
    let mut h = tar::Header::new_gnu();
    h.set_entry_type(tar::EntryType::Regular);
    h.set_size(size);
    h.set_mode(0o644);
    h.set_mtime(0);
    h.set_path(name)
        .with_context(|| format!("非法 tar 路径: {}", name))?;
    h.set_cksum();
    tb.append(&h, r)
        .with_context(|| format!("写入 tar 条目 {} 失败", name))?;
    Ok(())
}

fn append_file(tb: &mut Tar, name: &str, path: &Path) -> Result<()> {
    let size = file_len(path);
    let mut f = BufReader::with_capacity(
        1 << 20,
        File::open(path).with_context(|| format!("打开 {} 失败", path.display()))?,
    );
    append_file_stream(tb, name, size, &mut f)
}

/// `docker save` 的 v1 layer id 派生方式（与参考实现保持一致，便于产物对照）
fn layer_id(parent: &str, digest: &str) -> String {
    sha256_bytes(format!("{}\n{}\n", parent, digest).as_bytes())
}

fn load_config_json(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap_or_else(|_| json!({}))
}

/// 顶层层写入完整 image config（合并 id/parent），其余层写最小可用 v1 层信息。
fn build_layer_json(cfg: &Value, id: &str, parent: Option<&str>, top: bool) -> Vec<u8> {
    let mut obj = if top { cfg.clone() } else { json!({}) };
    if !obj.is_object() {
        obj = json!({});
    }
    let m = obj.as_object_mut().unwrap();
    m.insert("id".into(), json!(id));
    match parent {
        Some(p) => {
            m.insert("parent".into(), json!(p));
        }
        None => {
            m.remove("parent");
        }
    }
    if !top {
        let created = cfg
            .get("created")
            .cloned()
            .unwrap_or(json!("1970-01-01T00:00:00Z"));
        m.insert("created".into(), created);
        m.entry("container_config").or_insert_with(|| json!({}));
    }
    serde_json::to_vec(&obj).unwrap_or_default()
}

/// 解压层到临时 `layer.tar`（可复用上次结果），返回 (路径, 大小, DiffID)
fn materialize_layer(
    work: &Path,
    blob: &Path,
    digest: &str,
    ui: &Ui,
) -> Result<(PathBuf, u64, String)> {
    ensure_dir(work)?;
    let hex = digest_hex(digest);
    let tmp = work.join(format!("{}.layer.tar", hex));

    if !is_gzip(blob) {
        // 已经是未压缩 tar（OCI 也有 `tar` 类型层）
        let size = file_len(blob);
        let diff = sha256_file(blob)?;
        return Ok((blob.to_path_buf(), size, diff));
    }

    let mut need_build = file_len(&tmp) == 0;
    if need_build {
        let mut src = BufReader::with_capacity(
            1 << 20,
            File::open(blob).with_context(|| format!("打开 {} 失败", blob.display()))?,
        );
        let mut dec = flate2::read::GzDecoder::new(&mut src);
        let f = File::create(&tmp).with_context(|| format!("创建 {} 失败", tmp.display()))?;
        let mut w = BufWriter::with_capacity(1 << 20, f);
        std::io::copy(&mut dec, &mut w)
            .with_context(|| format!("解压层 {} 失败（数据损坏？）", hex))?;
        w.flush()?;
        drop(w);
        need_build = false;
        ui.debug(&format!(
            "解压层 {} -> {}",
            &hex[..12.min(hex.len())],
            tmp.display()
        ));
    }
    let _ = need_build;

    let size = file_len(&tmp);
    let diff = sha256_file(&tmp)?;
    Ok((tmp, size, diff))
}

/// docker save 兼容产物。
pub fn write_docker_save(
    inp: &PackInput<'_>,
    out_path: &Path,
    compress: bool,
    decompress: bool,
    work: &Path,
) -> Result<()> {
    let cfg = load_config_json(inp.config_bytes);
    let diff_ids: Vec<String> = cfg
        .pointer("/rootfs/diff_ids")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();

    // 预计算层 id 链
    let mut ids: Vec<String> = Vec::with_capacity(inp.layers.len());
    let mut parent = String::new();
    for (digest, _, _) in inp.layers {
        let id = layer_id(&parent, digest);
        ids.push(id.clone());
        parent = id;
    }

    let cfg_name = format!("{}.json", digest_hex(inp.config_digest));
    let out = create_out(out_path, compress)?;
    let mut tb = tar::Builder::new(out);
    tb.mode(tar::HeaderMode::Deterministic);

    // 1) image config
    append_bytes(&mut tb, &cfg_name, inp.config_bytes)?;

    // 2) 每个层目录
    let total = inp.layers.len();
    for (i, (digest, path, size)) in inp.layers.iter().enumerate() {
        let id = &ids[i];
        let parent = if i == 0 {
            None
        } else {
            Some(ids[i - 1].as_str())
        };
        append_dir(&mut tb, id)?;
        append_bytes(&mut tb, &format!("{}/VERSION", id), b"1.0")?;
        append_bytes(
            &mut tb,
            &format!("{}/json", id),
            &build_layer_json(&cfg, id, parent, i + 1 == total),
        )?;

        let tar_name = format!("{}/layer.tar", id);
        if decompress {
            let (tmp, usize_, diffid) = materialize_layer(work, path, digest, inp.ui)?;
            // DiffID 对账：config 里声明的未压缩摘要，与本地解压结果比对
            if let Some(expect) = diff_ids.get(i) {
                let expect_hex = digest_hex(expect);
                if !expect_hex.is_empty() && expect_hex != diffid {
                    inp.ui.warn(&format!(
                        "层 {} 的 DiffID 与 config 声明不一致（期望 {}，实际 {}）——产物仍可加载，但镜像内容可能与上游不同",
                        i + 1,
                        &expect_hex[..12.min(expect_hex.len())],
                        &diffid[..12.min(diffid.len())]
                    ));
                }
            }
            append_file(&mut tb, &tar_name, &tmp)?;
            if tmp != *path {
                let _ = fs::remove_file(&tmp);
            }
            inp.ui.debug(&format!(
                "层 {}/{} 打包完成（{}）",
                i + 1,
                total,
                crate::util::human_bytes(usize_)
            ));
        } else {
            append_file_stream(
                &mut tb,
                &tar_name,
                *size,
                &mut BufReader::with_capacity(1 << 20, File::open(path)?),
            )?;
        }
    }

    // 3) manifest.json
    let layers: Vec<String> = ids.iter().map(|id| format!("{}/layer.tar", id)).collect();
    let manifest = json!([{
        "Config": cfg_name,
        "RepoTags": [inp.repo_tag],
        "Layers": layers,
    }]);
    append_bytes(&mut tb, "manifest.json", manifest.to_string().as_bytes())?;

    // 4) repositories（老工具链会读它；tag 指向最后一层 id）
    let last = ids.last().cloned().unwrap_or_default();
    let tag = inp
        .repo_tag
        .rsplit_once(':')
        .map(|(_, t)| t)
        .unwrap_or("latest");
    let repositories = json!({ inp.repo: { tag: last } });
    append_bytes(&mut tb, "repositories", repositories.to_string().as_bytes())?;

    tb.finish().context("收尾 tar 失败")?;
    finish_out(tb.into_inner()?)
}

/// OCI 镜像布局产物（不解压层，最快，现代 docker/podman/skopeo/nerdctl 均可用）。
pub fn write_oci(inp: &PackInput<'_>, out_path: &Path, compress: bool) -> Result<()> {
    let out = create_out(out_path, compress)?;
    let mut tb = tar::Builder::new(out);
    tb.mode(tar::HeaderMode::Deterministic);

    append_bytes(&mut tb, "oci-layout", br#"{"imageLayoutVersion":"1.0.0"}"#)?;

    let cfg_hex = digest_hex(inp.config_digest);
    append_bytes(
        &mut tb,
        &format!("blobs/sha256/{}", cfg_hex),
        inp.config_bytes,
    )?;

    for (i, (digest, path, _size)) in inp.layers.iter().enumerate() {
        let hex = digest_hex(digest);
        append_file(&mut tb, &format!("blobs/sha256/{}", hex), path)?;
        inp.ui
            .debug(&format!("打包层 {}/{}", i + 1, inp.layers.len()));
    }

    let man_hex = sha256_bytes(inp.manifest_bytes);
    append_bytes(
        &mut tb,
        &format!("blobs/sha256/{}", man_hex),
        inp.manifest_bytes,
    )?;

    let index = json!({
        "schemaVersion": 2,
        "mediaType": crate::registry::MT_OCI_INDEX,
        "manifests": [{
            "mediaType": inp.manifest_media_type,
            "digest": format!("sha256:{}", man_hex),
            "size": inp.manifest_bytes.len(),
            "annotations": {
                "org.opencontainers.image.ref.name": inp.repo_tag
            }
        }]
    });
    append_bytes(&mut tb, "index.json", index.to_string().as_bytes())?;

    tb.finish().context("收尾 tar 失败")?;
    finish_out(tb.into_inner()?)
}
