//! dockertug —— 从 registry 拉取镜像层并打包成可离线 `docker load` 的产物。
//!
//! 相比参考实现（Go 版）新增/修好的关键点：
//!   * 总进度 + 每层进度 + 实时速率 + 剩余时间
//!   * `dockertug.toml` 配置文件，默认生成在可执行文件同目录
//!   * 镜像源（registry mirrors，多源顺序回落），像 docker 的 registry-mirrors
//!   * 代理：配置文件 / 环境变量 / 命令行三级，支持 http(s)/socks5，带 no_proxy
//!   * 层断点续传（HTTP Range + .part 保留）与逐层指数退避重试
//!   * sha256 校验（层 digest + DiffID 对账），校验通过才落盘
//!   * Ctrl+C 安全中断，已下载字节全部保留
//!   * 产物格式 docker-save / oci 可选

mod config;
mod download;
mod events;
mod pack;
mod reference;
mod registry;
mod ui;
mod util;

use anyhow::{anyhow, bail, Result};
use clap::{CommandFactory, Parser, Subcommand};
use console::style;
use std::path::PathBuf;

use config::Config;
use download::LayerJob;
use reference::{Platform, Reference};
use ui::Ui;
use util::{ensure_dir, human_bytes, human_eta, short_repo};

#[derive(Parser, Debug)]
#[command(
    name = "dockertug",
    version,
    about = "从 registry 拉取镜像层并打包为可离线 docker load 的产物",
    after_help = "示例:\n  dockertug influxdb:1.8.3\n  dockertug --platform linux/arm/v7 nginx:alpine\n  dockertug -r m.daocloud.io alpine:3.19\n  dockertug config init\n  dockertug tag alpine --limit 50"
)]
struct Cli {
    /// 镜像引用：alpine / influxdb:1.8.3 / ghcr.io/foo/bar:1.0 / name@sha256:...
    #[arg(value_name = "IMAGE")]
    image: Option<String>,

    #[command(subcommand)]
    cmd: Option<Cmd>,

    /// 指定镜像仓库（等价于老版本的 -registry，但不会改动仓库路径）
    #[arg(long, short = 'r', value_name = "HOST")]
    registry: Option<String>,

    /// 目标平台 os/arch[/variant]，如 linux/amd64、linux/arm/v7
    #[arg(long = "platform", alias = "arch", value_name = "PLATFORM")]
    platform: Option<String>,

    /// 临时覆盖镜像源（可重复，优先于配置文件）
    #[arg(long = "mirror", value_name = "URL")]
    mirror: Vec<String>,

    /// 代理：http:// https:// socks5://
    #[arg(long, value_name = "URL")]
    proxy: Option<String>,

    /// 私有仓库用户名
    #[arg(long, value_name = "USER")]
    username: Option<String>,

    /// 私有仓库密码
    #[arg(long, value_name = "PASS")]
    password: Option<String>,

    /// 并发层数
    #[arg(long, short = 'j', value_name = "N")]
    jobs: Option<usize>,

    /// 每层最大重试次数
    #[arg(long, value_name = "N")]
    retries: Option<u32>,

    /// 网络超时（秒）
    #[arg(long, value_name = "SECS")]
    timeout: Option<u64>,

    /// 产物输出目录
    #[arg(long, value_name = "DIR")]
    output_dir: Option<PathBuf>,

    /// 产物完整路径（覆盖默认命名）
    #[arg(long, short = 'o', value_name = "FILE")]
    output: Option<PathBuf>,

    /// 产物格式：docker-save | oci
    #[arg(long, value_name = "FMT")]
    format: Option<String>,

    /// docker-save 下不解压层（快，但旧版 docker 可能不认）
    #[arg(long)]
    no_decompress: bool,

    /// 产物不压缩（输出 .tar）
    #[arg(long)]
    no_compress: bool,

    /// 缓存目录（断点续传数据存放处）
    #[arg(long, value_name = "DIR")]
    cache_dir: Option<PathBuf>,

    /// 打包成功后清空层缓存
    #[arg(long)]
    clean_cache: bool,

    /// 只打印 manifest 后退出
    #[arg(long)]
    print_manifest: bool,

    /// 指定配置文件路径
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,

    /// 忽略配置文件，全部使用内置默认值
    #[arg(long)]
    no_config: bool,

    /// 静默模式（只输出最终结果）
    #[arg(long, short = 'q')]
    quiet: bool,

    /// 调试日志
    #[arg(long, short = 'v')]
    verbose: bool,
}

#[derive(Subcommand, Debug, Clone)]
enum Cmd {
    /// 配置文件：init / show / path / set / add-mirror / remove-mirror
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// 列出镜像的全部 tag（自动翻页）
    Tag {
        /// 镜像引用
        image: String,
        /// 每页条数
        #[arg(long, default_value_t = 200)]
        limit: usize,
        /// 最大翻页次数（防御性上限）
        #[arg(long, default_value_t = 50)]
        max_pages: usize,
    },
    /// 打印 manifest（含该镜像可选的平台列表）
    Manifest { image: String },
}

#[derive(Subcommand, Debug, Clone)]
enum ConfigAction {
    /// 在可执行文件同目录生成带注释的 dockertug.toml
    Init {
        #[arg(long)]
        force: bool,
        /// 把当前命令行上设置好的参数（platform/proxy/jobs/mirror…）写进配置，而不是空白模板
        #[arg(long)]
        from_cli: bool,
        #[arg(long, value_name = "FILE")]
        path: Option<PathBuf>,
    },
    /// 打印当前生效的配置
    Show {
        /// 以 JSON 输出
        #[arg(long)]
        json: bool,
    },
    /// 打印配置文件的查找路径
    Path,
    /// 修改单个配置项：dockertug config set jobs 8
    Set { key: String, value: String },
    /// 追加镜像源：dockertug config add-mirror docker.io https://docker.m.daocloud.io
    AddMirror { host: String, url: String },
    /// 删除镜像源
    RemoveMirror { host: String, url: String },
}

fn main() {
    let cli = Cli::parse();
    if let Err(e) = run(cli) {
        eprintln!("\n{} {:#}", style("✗ 错误").red().bold(), e);
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    // 双击 exe / 无参数启动：直接打印帮助，而不是报"缺少镜像名"
    if cli.cmd.is_none() && cli.image.is_none() {
        Cli::command().print_help()?;
        println!();
        return Ok(());
    }

    let (mut cfg, cfg_path) = Config::load(cli.config.as_deref(), cli.no_config)?;
    apply_overrides(&mut cfg, &cli)?;

    if let Some(cmd) = cli.cmd.clone() {
        return run_sub(cmd, cfg, cfg_path, &cli);
    }

    let image = cli.image.clone().ok_or_else(|| {
        anyhow!("缺少镜像名，例如 dockertug influxdb:1.8.3（dockertug --help 查看全部参数）")
    })?;
    download_image(&cfg, &image, cli.registry.as_deref(), &cli)
}

/// 命令行 / 环境变量覆盖配置文件。
fn apply_overrides(cfg: &mut Config, cli: &Cli) -> Result<()> {
    if let Some(p) = &cli.platform {
        cfg.general.platform = p.clone();
    } else if let Ok(v) = std::env::var("DOCKERTUG_PLATFORM") {
        if !v.trim().is_empty() {
            cfg.general.platform = v;
        }
    }
    if let Some(n) = cli.jobs {
        cfg.general.jobs = n.max(1);
    } else if let Ok(v) = std::env::var("DOCKERTUG_JOBS") {
        if let Ok(n) = v.trim().parse::<usize>() {
            cfg.general.jobs = n.max(1);
        }
    }
    if let Some(n) = cli.retries {
        cfg.general.retries = n;
    }
    if let Some(t) = cli.timeout {
        cfg.general.timeout_secs = t.max(5);
    }
    if let Some(p) = &cli.proxy {
        cfg.network.proxy = p.clone();
    } else if let Ok(v) = std::env::var("DOCKERTUG_PROXY") {
        if !v.trim().is_empty() {
            cfg.network.proxy = v;
        }
    }
    if let Some(u) = &cli.username {
        cfg.auth.username = u.clone();
    } else if let Ok(v) = std::env::var("DOCKERTUG_USERNAME") {
        cfg.auth.username = v;
    }
    if let Some(p) = &cli.password {
        cfg.auth.password = p.clone();
    } else if let Ok(v) = std::env::var("DOCKERTUG_PASSWORD") {
        cfg.auth.password = v;
    }
    if let Some(d) = &cli.output_dir {
        cfg.general.output_dir = d.display().to_string();
    }
    if let Some(d) = &cli.cache_dir {
        cfg.general.cache_dir = d.display().to_string();
    } else if let Ok(v) = std::env::var("DOCKERTUG_CACHE_DIR") {
        if !v.trim().is_empty() {
            cfg.general.cache_dir = v;
        }
    }
    if let Some(f) = &cli.format {
        match f.as_str() {
            "docker-save" | "oci" => cfg.general.format = f.clone(),
            other => bail!("--format 只支持 docker-save 或 oci，收到 {}", other),
        }
    }
    if cli.no_compress {
        cfg.general.compress = false;
    }
    if cli.no_decompress {
        cfg.general.decompress_layers = false;
    }
    if cli.clean_cache {
        cfg.general.delete_cache_after = true;
    }

    // --mirror 归属到目标镜像的 registry；没有镜像名时（例如 config init）落到 docker.io
    if !cli.mirror.is_empty() {
        let host = cli
            .image
            .as_deref()
            .and_then(|i| Reference::parse(i, cli.registry.as_deref()).ok())
            .map(|r| r.host)
            .unwrap_or_else(|| "docker.io".to_string());
        let entry = cfg.mirrors.entry(host).or_default();
        for m in &cli.mirror {
            if !entry.iter().any(|x| x == m) {
                entry.push(m.clone());
            }
        }
    }
    Ok(())
}

fn download_image(
    cfg: &Config,
    image: &str,
    registry_override: Option<&str>,
    cli: &Cli,
) -> Result<()> {
    let reference = Reference::parse(image, registry_override)?;
    let want = Platform::parse(&cfg.general.platform)?;
    let cfg = cfg.clone();

    ui::install_ctrlc_handler();
    let ui = Ui::new(0, cli.quiet, cli.verbose);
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

    if cli.print_manifest {
        println!("{}", String::from_utf8_lossy(&resolved.bytes));
        return Ok(());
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
    let out_path = match &cli.output {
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
    ui.finish();

    // 4) 收尾
    let size = util::file_len(&out_path);
    let rows = vec![
        ("产物", out_path.display().to_string()),
        ("大小", human_bytes(size)),
        ("层数", layers.len().to_string()),
        ("耗时", human_eta(started.elapsed().as_secs_f64())),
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

    if cfg.general.delete_cache_after {
        let _ = std::fs::remove_dir_all(cache.join("blobs"));
        let _ = std::fs::remove_dir_all(cache.join("tmp"));
    }
    Ok(())
}

fn run_sub(cmd: Cmd, cfg: Config, cfg_path: Option<PathBuf>, cli: &Cli) -> Result<()> {
    match cmd {
        Cmd::Config { action } => {
            let target = cli
                .config
                .clone()
                .or(cfg_path.clone())
                .unwrap_or_else(config::default_config_path);
            match action {
                ConfigAction::Init {
                    force,
                    from_cli,
                    path,
                } => {
                    let p = path.unwrap_or(target);
                    if from_cli {
                        // 把当前生效配置（含命令行/环境变量覆盖）落盘
                        if p.exists() && !force {
                            bail!("{} 已存在，加 --force 覆盖", p.display());
                        }
                        cfg.save(&p)?;
                        println!("已把当前生效参数写入: {}", p.display());
                    } else {
                        let created = Config::init_file(&p, force)?;
                        if created {
                            println!("已生成配置模板: {}", p.display());
                        } else {
                            println!("配置已存在，未覆盖: {}（加 --force 强制重写）", p.display());
                        }
                    }
                    Ok(())
                }
                ConfigAction::Show { json } => {
                    let text = if json {
                        serde_json::to_string_pretty(&cfg)?
                    } else {
                        toml::to_string_pretty(&cfg)?
                    };
                    println!("{}", text);
                    match &cfg_path {
                        Some(p) => eprintln!("# 来源: {}", p.display()),
                        None => eprintln!(
                            "# 来源: 内置默认值（未找到 {}）",
                            config::default_config_path().display()
                        ),
                    }
                    Ok(())
                }
                ConfigAction::Path => {
                    println!("{}", target.display());
                    if let Some(p) = &cfg_path {
                        println!("# 当前实际加载: {}", p.display());
                    }
                    Ok(())
                }
                ConfigAction::Set { key, value } => {
                    let mut c = Config::load(Some(&target), false)?.0;
                    c.set_key(&key, &value)?;
                    c.save(&target)?;
                    println!("已更新 {}: {} = {}", target.display(), key, value);
                    Ok(())
                }
                ConfigAction::AddMirror { host, url } => {
                    let mut c = Config::load(Some(&target), false)?.0;
                    c.add_mirror(&host, &url);
                    c.save(&target)?;
                    println!("已为 {} 追加镜像源 {} -> {}", host, url, target.display());
                    Ok(())
                }
                ConfigAction::RemoveMirror { host, url } => {
                    let mut c = Config::load(Some(&target), false)?.0;
                    c.remove_mirror(&host, &url);
                    c.save(&target)?;
                    println!("已从 {} 移除镜像源 {}", host, url);
                    Ok(())
                }
            }
        }
        Cmd::Tag {
            image,
            limit,
            max_pages,
        } => {
            let reference = Reference::parse(&image, cli.registry.as_deref())?;
            let ui = Ui::new(0, cli.quiet, cli.verbose);
            let tags = registry::list_all_tags(&cfg, &reference, &ui, limit, max_pages)?;
            for t in &tags {
                println!("{}", t);
            }
            eprintln!(
                "# 共 {} 个 tag（{}）",
                tags.len(),
                short_repo(&reference.repo)
            );
            Ok(())
        }
        Cmd::Manifest { image } => {
            let reference = Reference::parse(&image, cli.registry.as_deref())?;
            let want = Platform::parse(&cfg.general.platform)?;
            let ui = Ui::new(0, cli.quiet, cli.verbose);
            let (_session, resolved) = registry::resolve(&cfg, &reference, &want, &ui)?;
            ui.finish();
            if !resolved.platforms.is_empty() {
                eprintln!(
                    "# 该镜像包含 {} 个平台: {}",
                    resolved.platforms.len(),
                    resolved
                        .platforms
                        .iter()
                        .map(|p| p.display())
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
            eprintln!("# 当前选择: {}", want.display());
            println!("{}", String::from_utf8_lossy(&resolved.bytes));
            Ok(())
        }
    }
}
