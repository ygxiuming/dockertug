//! 进度事件总线 —— 核心逻辑与 UI 解耦的轻量层。
//!
//! CLI 不注册监听器，所有 `emit` 都是零副作用的空操作；
//! GUI（Tauri）在启动时注册一个监听器，把事件转成前端事件推动界面。
//! 这样同一套下载/打包核心既能服务终端，也能服务图形界面，无需改写业务代码。

use serde::Serialize;
use std::sync::RwLock;

/// 前端约定：所有事件都带一个 `kind` 字段，值为 snake_case 的事件名。
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[allow(dead_code)]
pub enum ProgressEvent {
    /// 任务横幅：镜像 / 平台 / 格式
    Banner {
        image: String,
        platform: String,
        format: String,
    },
    /// 阶段提示（获取 token / 解析 manifest / 打包…）
    Stage { text: String },
    /// 信息面板
    Panel {
        title: String,
        rows: Vec<(String, String)>,
    },
    /// 总进度
    Total { done: u64, total: u64 },
    /// 单层进度
    Layer {
        index: usize,
        count: usize,
        tag: String,
        done: u64,
        total: u64,
        status: String,
    },
    /// 日志：level ∈ info | warn | debug | error
    Log { level: String, text: String },
    /// 完成汇总
    Summary {
        rows: Vec<(String, String)>,
        hint: String,
    },
    /// 任务成功结束
    Finished,
    /// 任务失败
    Error { text: String },
}

type Listener = Box<dyn Fn(ProgressEvent) + Send + Sync>;

static LISTENER: RwLock<Option<Listener>> = RwLock::new(None);

/// 注册监听器。GUI 在 Tauri setup 阶段调用一次。
/// CLI 编译单元不使用（无 GUI），故允许 dead_code。
#[allow(dead_code)]
pub fn set_listener(listener: Listener) {
    *LISTENER.write().unwrap() = Some(listener);
}

/// 移除监听器（任务结束 / 窗口关闭时）。
#[allow(dead_code)]
pub fn clear_listener() {
    *LISTENER.write().unwrap() = None;
}

/// 是否已注册监听器。
#[allow(dead_code)]
pub fn has_listener() -> bool {
    LISTENER.read().map(|g| g.is_some()).unwrap_or(false)
}

/// 广播事件。无监听器时直接丢弃，CLI 行为完全不变。
#[allow(dead_code)]
pub fn emit(event: ProgressEvent) {
    if let Ok(guard) = LISTENER.read() {
        if let Some(listener) = guard.as_ref() {
            listener(event);
        }
    }
}
