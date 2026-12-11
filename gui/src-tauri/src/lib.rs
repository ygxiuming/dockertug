//! dockertug GUI 后端。
//!
//! 职责很薄：注册事件桥、暴露 Tauri commands。
//! 所有业务逻辑（解析 manifest / 下载 / 校验 / 打包 / 配置）都在 `dockertug` 库里，
//! 与 CLI 共用同一份实现。前端只跟这里约定的 command 与 `dt-event` 事件打交道。

use std::path::PathBuf;
use std::sync::Mutex;

use serde_json::Value as JsonValue;
use tauri::Emitter;

// ---------------------------------------------------------------------------
// 状态：当前正在运行的任务是否在运行（用于防止重复拉取）
// ---------------------------------------------------------------------------

#[derive(Default)]
struct AppState {
    busy: Mutex<bool>,
}

// ---------------------------------------------------------------------------
// 前端传参结构（camelCase 由 serde 在 JS 侧自动映射）
// ---------------------------------------------------------------------------

#[derive(serde::Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PullArgs {
    pub image: String,
    #[serde(default)]
    pub registry: Option<String>,
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub output: Option<String>,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub jobs: Option<usize>,
    #[serde(default)]
    pub retries: Option<u32>,
    #[serde(default)]
    pub timeout: Option<u64>,
    #[serde(default)]
    pub proxy: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub mirrors: Vec<String>,
    #[serde(default)]
    pub compress: Option<bool>,
    #[serde(default)]
    pub clean_cache: Option<bool>,
    /// 覆盖配置文件路径；为空则用默认（exe 同目录）
    #[serde(default)]
    pub config_path: Option<String>,
    /// 忽略配置文件
    #[serde(default)]
    pub no_config: Option<bool>,
}

#[derive(serde::Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct InspectArgs {
    pub image: String,
    #[serde(default)]
    pub registry: Option<String>,
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub proxy: Option<String>,
    #[serde(default)]
    pub mirrors: Vec<String>,
    #[serde(default)]
    pub config_path: Option<String>,
    #[serde(default)]
    pub no_config: Option<bool>,
}

#[derive(serde::Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct TagArgs {
    pub image: String,
    #[serde(default)]
    pub registry: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub max_pages: Option<usize>,
    #[serde(default)]
    pub config_path: Option<String>,
    #[serde(default)]
    pub no_config: Option<bool>,
}

// ---------------------------------------------------------------------------
// 配置构造：把前端参数覆盖到 Config 上（与 CLI apply_overrides 等价）
// ---------------------------------------------------------------------------

fn load_cfg(
    config_path: Option<&str>,
    no_config: bool,
) -> Result<dockertug::config::Config, String> {
    let explicit = config_path.map(std::path::Path::new);
    dockertug::load_config(explicit, no_config).map_err(|e| e.to_string())
}

fn apply_common(
    cfg: &mut dockertug::config::Config,
    platform: Option<&str>,
    proxy: Option<&str>,
    username: Option<&str>,
    password: Option<&str>,
    mirrors: &[String],
) -> Result<(), String> {
    if let Some(p) = platform.filter(|s| !s.trim().is_empty()) {
        cfg.general.platform = p.to_string();
    }
    if let Some(p) = proxy {
        cfg.network.proxy = p.to_string();
    }
    if let Some(u) = username {
        cfg.auth.username = u.to_string();
    }
    if let Some(p) = password {
        cfg.auth.password = p.to_string();
    }
    if !mirrors.is_empty() {
        // 没有镜像名时归属到 docker.io，与 CLI 行为一致
        cfg.mirrors
            .entry("docker.io".to_string())
            .or_default()
            .extend(mirrors.iter().cloned());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

/// 读取当前生效配置（JSON），前端据此填充设置面板。
#[tauri::command]
fn get_config(config_path: Option<String>, no_config: Option<bool>) -> Result<JsonValue, String> {
    let cfg = load_cfg(config_path.as_deref(), no_config.unwrap_or(false))?;
    serde_json::to_value(cfg).map_err(|e| e.to_string())
}

/// 保存配置到磁盘。
#[tauri::command]
fn save_config(config_path: Option<String>, config: JsonValue) -> Result<String, String> {
    let cfg: dockertug::config::Config =
        serde_json::from_value(config).map_err(|e| format!("配置格式错误: {}", e))?;
    let path = config_path
        .map(PathBuf::from)
        .unwrap_or_else(dockertug::config::default_config_path);
    dockertug::save_config(&cfg, &path).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

/// 生成带注释的配置模板路径说明（前端展示用）。
#[tauri::command]
fn config_path() -> String {
    dockertug::config::default_config_path()
        .display()
        .to_string()
}

/// 默认输出目录（用户主目录）。
#[tauri::command]
fn default_output_dir() -> String {
    std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".into())
}

/// 预览镜像：只取 manifest，返回可选平台列表等信息。
#[tauri::command]
fn inspect_image(args: InspectArgs) -> Result<JsonValue, String> {
    let mut cfg = load_cfg(args.config_path.as_deref(), args.no_config.unwrap_or(false))?;
    apply_common(
        &mut cfg,
        args.platform.as_deref(),
        args.proxy.as_deref(),
        None,
        None,
        &args.mirrors,
    )?;
    let info = dockertug::inspect(
        &cfg,
        &args.image,
        args.registry.as_deref(),
        args.platform.as_deref(),
        true,  // quiet: 终端不输出，进度走事件
        false, // verbose
    )
    .map_err(|e| e.to_string())?;
    serde_json::to_value(info).map_err(|e| e.to_string())
}

/// 列出镜像的全部 tag。
#[tauri::command]
fn list_tags(args: TagArgs) -> Result<Vec<String>, String> {
    let cfg = load_cfg(args.config_path.as_deref(), args.no_config.unwrap_or(false))?;
    dockertug::list_tags(
        &cfg,
        &args.image,
        args.registry.as_deref(),
        args.limit.unwrap_or(200),
        args.max_pages.unwrap_or(50),
        true,
        false,
    )
    .map_err(|e| e.to_string())
}

/// 拉取镜像并打包。在后台阻塞线程执行，进度通过 `dt-event` 推送。
#[tauri::command(async)]
fn pull_image(args: PullArgs, state: tauri::State<'_, AppState>) -> Result<JsonValue, String> {
    {
        let mut busy = state.busy.lock().unwrap();
        if *busy {
            return Err("已有任务正在运行，请等待完成或先取消".into());
        }
        *busy = true;
    }

    let result = (|| -> Result<JsonValue, String> {
        let mut cfg = load_cfg(args.config_path.as_deref(), args.no_config.unwrap_or(false))?;
        apply_common(
            &mut cfg,
            args.platform.as_deref(),
            args.proxy.as_deref(),
            args.username.as_deref(),
            args.password.as_deref(),
            &args.mirrors,
        )?;

        if let Some(n) = args.jobs {
            cfg.general.jobs = n.max(1);
        }
        if let Some(n) = args.retries {
            cfg.general.retries = n;
        }
        if let Some(t) = args.timeout {
            cfg.general.timeout_secs = t.max(5);
        }
        if let Some(f) = args.format.as_deref() {
            match f {
                "docker-save" | "oci" => cfg.general.format = f.to_string(),
                other => return Err(format!("不支持的格式: {}", other)),
            }
        }
        if let Some(c) = args.compress {
            cfg.general.compress = c;
        }
        if args.clean_cache.unwrap_or(false) {
            cfg.general.delete_cache_after = true;
        }

        let opts = dockertug::PullOptions {
            output: args.output.as_ref().map(PathBuf::from),
            inspect_only: false,
            quiet: true, // GUI 不需要终端进度，统一走事件
            verbose: false,
            platform: args.platform.clone(),
            registry: args.registry.clone(),
            clean_cache: args.clean_cache.unwrap_or(false),
        };

        // 新任务开始前清掉上一次可能残留的中断标志
        dockertug::reset_cancel();
        let res = dockertug::pull(&cfg, &args.image, &opts).map_err(|e| {
            let msg = e.to_string();
            // 失败也广播给前端，便于界面即时反馈
            dockertug::events::emit(dockertug::events::ProgressEvent::Error { text: msg.clone() });
            msg
        })?;
        serde_json::to_value(res).map_err(|e| e.to_string())
    })();

    *state.busy.lock().unwrap() = false;
    result
}

/// 取消当前任务（协作式：下载循环检查标志位，已下载字节保留可续传）。
#[tauri::command]
fn cancel_task() {
    dockertug::cancel();
}

/// 在文件管理器中显示产物所在目录。
#[tauri::command]
fn reveal_path(path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    let dir = if p.is_dir() {
        p
    } else {
        p.parent()
            .map(|x| x.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."))
    };
    #[cfg(target_os = "windows")]
    std::process::Command::new("explorer")
        .arg(&dir)
        .spawn()
        .map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    std::process::Command::new("open")
        .arg(&dir)
        .spawn()
        .map_err(|e| e.to_string())?;
    #[cfg(target_os = "linux")]
    std::process::Command::new("xdg-open")
        .arg(&dir)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// 应用版本。
#[tauri::command]
fn app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

// ---------------------------------------------------------------------------
// 入口
// ---------------------------------------------------------------------------

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState::default())
        .setup(|app| {
            // 事件桥：核心库发出的进度事件 -> 前端 `dt-event`
            let handle = app.handle().clone();
            dockertug::events::set_listener(Box::new(move |event| {
                let _ = handle.emit("dt-event", event);
            }));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_config,
            config_path,
            default_output_dir,
            inspect_image,
            list_tags,
            pull_image,
            cancel_task,
            reveal_path,
            app_version,
        ])
        .run(tauri::generate_context!())
        .expect("启动 dockertug GUI 失败");
}
