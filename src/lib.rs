//! dockertug 核心库 —— CLI 与 GUI 共用的业务层。
//!
//! CLI（`main.rs`）负责命令行解析与终端渲染；GUI（`gui/src-tauri`）负责窗口与前端交互。
//! 两者都调用本库的 `pull` / `inspect` / `list_tags` / 配置管理函数，
//! 下载、校验、打包逻辑只有一份实现。
//!
//! 进度通过 `events` 事件总线广播，UI 层注册监听器即可拿到实时进度。

pub mod config;
pub mod download;
pub mod events;
pub mod pack;
pub mod reference;
pub mod registry;
pub mod ui;
pub mod util;

use anyhow::{anyhow, Context, Result};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use config::Config;
use download::LayerJob;
use reference::{Platform, Reference};
use ui::Ui;
use util::{ensure_dir, human_bytes, human_eta, short_repo};

/// 一次拉取任务的可选参数（GUI 用结构体一次性传入，避免拼命令行）。
#[derive(Debug, Clone, Default)]
pub struct PullOptions {
    /// 产物完整路径。为 None 时按 output_dir + 默认文件名生成。
    pub output: Option<PathBuf>,
    /// 只解析 manifest，不下载层、不打包（配合事件拿到平台列表）。
    pub inspect_only: bool,
    /// 静默：不打印终端进度（GUI 通常设为 true，进度走事件总线）。
    pub quiet: bool,
    /// 调试日志。
    pub verbose: bool,
    /// 覆盖默认平台，如 linux/arm64。None 时使用配置里的 platform。
    pub platform: Option<String>,
    /// 覆盖 registry（对应 CLI 的 -r）。
    pub registry: Option<String>,
    /// 产物写完后是否清理层缓存。
    pub clean_cache: bool,
}

/// 拉取任务的结果摘要。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullResult {
    pub output: PathBuf,
    pub size: u64,
    pub layers: usize,
    pub elapsed_secs: f64,
    pub manifest_digest: String,
    pub format: String,
    pub hint: String,
}

/// 取消当前任务（下载循环每 64KiB 检查一次标志位）。
pub fn cancel() {
    ui::INTERRUPTED.store(true, Ordering::SeqCst);
}

/// 重置中断标志（新任务开始前调用）。
pub fn reset_cancel() {
    ui::INTERRUPTED.store(false, Ordering::SeqCst);
}

pub fn is_cancelled() -> bool {
    ui::INTERRUPTED.load(Ordering::SeqCst)
}

/// 安装 Ctrl+C 处理器（GUI 里一般不需要，重复调用无害）。
pub fn install_ctrlc_handler() {
    ui::install_ctrlc_handler();
}

/// 解析镜像引用 + 选平台，返回引用与期望平台，供 GUI 预览使用。
pub fn parse_target(
    image: &str,
    registry: Option<&str>,
    platform: Option<&str>,
    cfg: &Config,
) -> Result<(Reference, Platform)> {
    let reference = Reference::parse(image, registry)?;
    let p = platform
        .map(|s| s.to_string())
        .unwrap_or_else(|| cfg.general.platform.clone());
    let want = Platform::parse(&p)?;
    Ok((reference, want))
}

/// 预览镜像：解析 manifest，拿到可选平台、来源、manifest JSON。
/// 不下载层。GUI 的平台下拉框与详情面板用这个。
pub fn inspect(
    cfg: &Config,
    image: &str,
    registry: Option<&str>,
    platform: Option<&str>,
    quiet: bool,
    verbose: bool,
) -> Result<InspectInfo> {
    let (reference, want) = parse_target(image, registry, platform, cfg)?;
    ui::reset_cancel_for_gui();
    let ui = Ui::new(0, quiet, verbose);
    let (_session, resolved) = registry::resolve(cfg, &reference, &want, &ui)?;
    ui.finish();
    Ok(InspectInfo {
        image: image.to_string(),
        repo_tag: reference.repo_tag(),
        selected_platform: want.display(),
        platforms: resolved.platforms.iter().map(|p| p.display()).collect(),
        endpoint: resolved.endpoint_label.clone(),
        from_mirror: resolved.from_mirror,
        manifest_digest: resolved.digest.clone(),
        manifest_json: String::from_utf8_lossy(&resolved.bytes).to_string(),
    })
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectInfo {
    pub image: String,
    pub repo_tag: String,
    pub selected_platform: String,
    pub platforms: Vec<String>,
    pub endpoint: String,
    pub from_mirror: bool,
    pub manifest_digest: String,
    pub manifest_json: String,
}

/// 列出镜像的全部 tag。
pub fn list_tags(
    cfg: &Config,
    image: &str,
    registry: Option<&str>,
    limit: usize,
    max_pages: usize,
    quiet: bool,
    verbose: bool,
) -> Result<Vec<String>> {
    let reference = Reference::parse(image, registry)?;
    let ui = Ui::new(0, quiet, verbose);
    registry::list_all_tags(cfg, &reference, &ui, limit, max_pages)
}

/// 拉取镜像并打包。核心编排，CLI 与 GUI 共用。
pub fn pull(cfg: &Config, image: &str, opts: &PullOptions) -> Result<PullResult> {
    let (reference, want) = parse_target(
        image,
        opts.registry.as_deref(),
        opts.platform.as_deref(),
        cfg,
    )?;
    let cfg = cfg.clone();

    // GUI 任务开始前重置中断标志；CLI 由 install_ctrlc_handler 管理
    ui::reset_cancel_for_gui();
    let ui = Ui::new(0, opts.quiet, opts.verbose);
    let started = std::time::Instant::now();

    ui.banner(
        &format!(
            "{}:{}",
            short_repo(&reference.repo),
            reference.tag.as_deref().unwrap_or("-")
        ),
        &want.display(),
        &cfg.general.format,
    );

    let (session, resolved) = registry::resolve(&cfg, &reference, &want, &ui)?;
    ui.panel(
        "镜像来源",
        &[
            ("Endpoint", resolved.endpoint_label.clone()),
            ("Manifest", util::truncate(&resolved.digest, 32)),
            ("可选平台", resolved.platforms.len().to_string()),
            (
                "来源",
                if resolved.from_mirror {
                    "镜像源"
                } else {
                    "官方仓库"
                }
                .to_string(),
            ),
        ],
    );

    if opts.inspect_only {
        ui.finish();
        return Ok(PullResult {
            output: PathBuf::new(),
            size: 0,
            layers: 0,
            elapsed_secs: started.elapsed().as_secs_f64(),
            manifest_digest: resolved.digest.clone(),
            format: cfg.general.format.clone(),
            hint: String::new(),
        });
    }

    let manifest = resolved.manifest.clone();
    let cache = cfg.cache_dir();
    let blob_dir = cache.join("blobs").join("sha256");
    let work_dir = cache.join("tmp");
    ensure_dir(&blob_dir)?;
    ensure_dir(&work_dir)?;

    let layer_bytes: u64 = manifest.layers.iter().map(|l| l.size).sum();
    let total = layer_bytes + manifest.config.size;
    ui.set_total(total);

    // 1) 先取 config blob（体积小，但必须完整才能做 DiffID 对账）
    let cfg_job = vec![LayerJob::new(
        0,
        &manifest.config.digest,
        manifest.config.size,
        manifest.config.urls.clone(),
    )];
    let cfg_paths = download::fetch_all(&session, &cfg_job, &cfg, &blob_dir, &ui, 0)?;
    let config_bytes =
        std::fs::read(&cfg_paths[0]).map_err(|e| anyhow!("读取 config blob 失败: {}", e))?;
    ui.set_total(total);

    // 2) 并发下载所有层
    let jobs: Vec<LayerJob> = manifest
        .layers
        .iter()
        .enumerate()
        .map(|(i, l)| LayerJob::new(i, &l.digest, l.size, l.urls.clone()))
        .collect();
    ui.panel(
        "下载清单",
        &[
            ("层数", jobs.len().to_string()),
            ("总大小", human_bytes(layer_bytes)),
            ("并发", cfg.general.jobs.to_string()),
            ("缓存", blob_dir.display().to_string()),
        ],
    );
    let layer_paths =
        download::fetch_all(&session, &jobs, &cfg, &blob_dir, &ui, manifest.config.size)?;

    // 3) 打包
    let pack_spinner = ui.stage("打包产物…");
    let ext = if cfg.general.compress {
        ".tar.gz"
    } else {
        ".tar"
    };
    let out_path = match &opts.output {
        Some(p) => p.clone(),
        None => cfg
            .output_dir()
            .join(format!("{}{}", reference.output_stem(), ext)),
    };

    let layers: Vec<(String, PathBuf, u64)> = manifest
        .layers
        .iter()
        .zip(layer_paths.iter())
        .map(|(l, p)| (l.digest.clone(), p.clone(), l.size))
        .collect();

    let repo_tag = reference.repo_tag();
    let input = pack::PackInput {
        repo: &reference.repo,
        repo_tag: &repo_tag,
        config_digest: &manifest.config.digest,
        config_bytes: &config_bytes,
        manifest_bytes: &resolved.bytes,
        manifest_media_type: &resolved.media_type,
        layers: &layers,
        ui: &ui,
    };

    match cfg.general.format.as_str() {
        "oci" => pack::write_oci(&input, &out_path, cfg.general.compress)?,
        _ => pack::write_docker_save(
            &input,
            &out_path,
            cfg.general.compress,
            cfg.general.decompress_layers,
            &work_dir,
        )?,
    }
    pack_spinner.finish_and_clear();

    // 4) 收尾
    let size = util::file_len(&out_path);
    let elapsed = started.elapsed().as_secs_f64();
    let rows = vec![
        ("产物", out_path.display().to_string()),
        ("大小", human_bytes(size)),
        ("层数", layers.len().to_string()),
        ("耗时", human_eta(elapsed)),
        ("Manifest", util::truncate(&resolved.digest, 32)),
    ];
    let hint = match cfg.general.format.as_str() {
        "oci" => format!(
            "skopeo copy oci-archive:{} docker-daemon:{}   （或 docker load -i {}，docker 25+）",
            out_path.display(),
            reference.repo_tag(),
            out_path.display()
        ),
        _ => format!("docker load -i {}", out_path.display()),
    };
    ui.summary(&rows, &hint);
    ui.finish();

    if opts.clean_cache || cfg.general.delete_cache_after {
        let _ = std::fs::remove_dir_all(cache.join("blobs"));
        let _ = std::fs::remove_dir_all(cache.join("tmp"));
    }

    let _ = elapsed;
    Ok(PullResult {
        output: out_path,
        size,
        layers: layers.len(),
        elapsed_secs: elapsed,
        manifest_digest: resolved.digest.clone(),
        format: cfg.general.format.clone(),
        hint,
    })
}

/// 读取当前生效配置（GUI 启动时调用）。
pub fn load_config(explicit: Option<&Path>, no_config: bool) -> Result<Config> {
    Ok(Config::load(explicit, no_config)?.0)
}

/// 保存配置到指定路径。
pub fn save_config(cfg: &Config, path: &Path) -> Result<()> {
    cfg.save(path).context("保存配置失败")
}
