//! 终端输出：总进度条 + 每层进度条 + 日志。
//!
//! 关键点：
//! - 进度画在 stderr，stdout 留给 `--print-manifest` 之类的机器可读输出；
//! - 非 TTY（重定向到文件/CI）时 indicatif 自动隐藏，不会刷屏；
//! - 日志用 `mp.suspend()` 包一层，避免把进度条画花；
//! - 速度是 250ms 采样的指数滑动平均，比"总字节/总耗时"更贴近当前带宽。

use console::{measure_text_width, style};
use indicatif::{MultiProgress, ProgressBar, ProgressDrawTarget, ProgressStyle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::events::{emit, ProgressEvent};
use crate::util::{human_bytes, human_eta, human_rate};

/// 全局中断标志（Ctrl+C 置位，下载循环每 64KiB 检查一次）。
pub static INTERRUPTED: AtomicBool = AtomicBool::new(false);

pub fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::Relaxed)
}

/// GUI 每次新任务开始前显式清零中断标志（CLI 只置位不复位，靠进程生命周期隔离）。
#[allow(dead_code)]
pub fn reset_cancel_for_gui() {
    INTERRUPTED.store(false, Ordering::SeqCst);
}

pub fn install_ctrlc_handler() {
    // 只注册一次；重复注册会报错，忽略即可
    let _ = ctrlc::set_handler(|| {
        INTERRUPTED.store(true, Ordering::SeqCst);
        eprintln!(
            "\n{} 收到中断，正在停止…（已下载的部分保留，重跑同一条命令即可续传）",
            style("!").yellow().bold()
        );
    });
}

pub struct Ui {
    pub quiet: bool,
    pub verbose: bool,
    pub mp: MultiProgress,
    pub overall: ProgressBar,
}

impl Ui {
    pub fn new(total: u64, quiet: bool, verbose: bool) -> Ui {
        let mp = if quiet {
            MultiProgress::with_draw_target(ProgressDrawTarget::hidden())
        } else {
            MultiProgress::new()
        };
        let overall = mp.add(ProgressBar::new(total));
        overall.set_style(
            ProgressStyle::with_template(
                "{prefix:.bold.dim} [{bar:36.green/dim}] {bytes:>10}/{total_bytes:>10} {percent:>3}% {msg}",
            )
            .unwrap()
            .progress_chars("=>-"),
        );
        overall.set_prefix("总进度");
        if total > 0 {
            overall.set_message(format!("共 {}", human_bytes(total)));
        }
        Ui {
            quiet,
            verbose,
            mp,
            overall,
        }
    }

    /// 阶段提示（获取 token / manifest / 打包…），用总进度条上方的临时 spinner 表达。
    pub fn stage(&self, msg: &str) -> ProgressBar {
        emit(ProgressEvent::Stage {
            text: msg.to_string(),
        });
        if self.quiet {
            return ProgressBar::hidden();
        }
        let pb = self.mp.add(ProgressBar::new_spinner());
        pb.set_style(
            ProgressStyle::with_template("{spinner:.cyan} {msg}")
                .unwrap()
                .tick_chars("|/-\\ "),
        );
        pb.set_message(msg.to_string());
        pb.enable_steady_tick(Duration::from_millis(90));
        pb
    }

    /// 单层进度条。
    pub fn layer_bar(&self, idx: usize, count: usize, digest: &str, size: u64) -> ProgressBar {
        if self.quiet {
            return ProgressBar::hidden();
        }
        let tag: String = crate::util::digest_hex(digest).chars().take(12).collect();
        let pb = self.mp.insert_before(&self.overall, ProgressBar::new(size));
        pb.set_style(
            ProgressStyle::with_template(
                "{prefix:>16.dim} [{bar:30.cyan/dim}] {bytes:>10}/{total_bytes:>10} {msg}",
            )
            .unwrap()
            .progress_chars("=>-"),
        );
        pb.set_prefix(format!("层 {}/{} {}", idx + 1, count, tag));
        if size == 0 {
            pb.set_message("大小未知，按实际字节统计");
        }
        pb
    }

    pub fn set_total(&self, total: u64) {
        self.overall.set_length(total);
        self.overall
            .set_message(format!("共 {}", human_bytes(total)));
        emit(ProgressEvent::Total { done: 0, total });
    }

    pub fn warn(&self, msg: &str) {
        emit(ProgressEvent::Log {
            level: "warn".into(),
            text: msg.to_string(),
        });
        self.mp
            .suspend(|| eprintln!("{} {}", style("警告:").yellow().bold(), msg));
    }

    pub fn debug(&self, msg: &str) {
        emit(ProgressEvent::Log {
            level: "debug".into(),
            text: msg.to_string(),
        });
        if self.verbose && !self.quiet {
            self.mp
                .suspend(|| eprintln!("{} {}", style("调试:").dim(), msg));
        }
    }

    /// 顶部品牌横幅 + 关键参数（画在 stderr，不污染 stdout 的机器可读输出）
    pub fn banner(&self, image: &str, platform: &str, format: &str) {
        emit(ProgressEvent::Banner {
            image: image.to_string(),
            platform: platform.to_string(),
            format: format.to_string(),
        });
        if self.quiet {
            return;
        }
        self.mp.suspend(|| {
            const W: usize = 60;
            let title = format!("◆ dockertug {} · 离线镜像搬运", env!("CARGO_PKG_VERSION"));
            let pad = W.saturating_sub(2 + measure_text_width(&title));
            eprintln!("{}", style(format!("╭{}╮", "─".repeat(W))).cyan());
            eprintln!(
                "{}",
                style(format!("│  {}{}│", title, " ".repeat(pad)))
                    .cyan()
                    .bold()
            );
            eprintln!("{}", style(format!("╰{}╯", "─".repeat(W))).cyan());
            eprintln!("{}", kv_line("镜像", image));
            eprintln!("{}", kv_line("平台", platform));
            eprintln!("{}", kv_line("格式", format));
        });
    }

    /// 通用信息面板：清单、来源等
    pub fn panel(&self, title: &str, rows: &[(&str, String)]) {
        emit(ProgressEvent::Panel {
            title: title.to_string(),
            rows: rows
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
        });
        if self.quiet {
            return;
        }
        self.mp.suspend(|| {
            eprintln!("{}", style(format!("┌─ {}", title)).green().bold());
            for (k, v) in rows {
                eprintln!("{}", kv_line(k, v));
            }
            eprintln!(
                "{}",
                style("└──────────────────────────────────────────────────────────").green()
            );
        });
    }

    /// 完成汇总 + 加载命令提示
    pub fn summary(&self, rows: &[(&str, String)], hint: &str) {
        emit(ProgressEvent::Summary {
            rows: rows
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
            hint: hint.to_string(),
        });
        self.mp.suspend(|| {
            if !self.quiet {
                eprintln!(
                    "{}",
                    style("╭─ 完成 ────────────────────────────────────────────────────╮")
                        .green()
                        .bold()
                );
                for (k, v) in rows {
                    eprintln!("│{}", kv_line(k, v));
                }
                eprintln!(
                    "{}",
                    style("╰──────────────────────────────────────────────────────────╯").green()
                );
            }
            println!("  {} {}", style("▸").green().bold(), hint);
        });
    }

    pub fn finish(&self) {
        self.overall.finish_and_clear();
        emit(ProgressEvent::Finished);
    }
}

fn kv_line(label: &str, value: &str) -> String {
    // 中文按 2 列显示宽度计算，避免 `{:<10}` 按字符数补空格导致错位
    let pad = 12usize.saturating_sub(measure_text_width(label));
    format!(
        "  {} {}{}",
        style(label).cyan().bold(),
        " ".repeat(pad),
        value
    )
}

/// 速率采样器：250ms 窗口 + 0.65 衰减的 EMA，避免瞬时抖动导致数字乱跳。
pub struct SpeedMeter {
    last: Instant,
    acc: u64,
    ema: f64,
    /// 已写入的总字节（含续传起点）
    pub written: u64,
    total: u64,
    started: Instant,
}

impl SpeedMeter {
    pub fn new(total: u64, already: u64) -> Self {
        SpeedMeter {
            last: Instant::now(),
            acc: 0,
            ema: 0.0,
            written: already,
            total,
            started: Instant::now(),
        }
    }

    /// 每读到一块数据调用一次；返回需要刷新 UI 时的新消息。
    pub fn add(&mut self, n: u64) -> Option<String> {
        self.acc += n;
        self.written += n;
        let el = self.last.elapsed();
        if el < Duration::from_millis(250) {
            return None;
        }
        let inst = self.acc as f64 / el.as_secs_f64();
        self.ema = if self.ema <= 0.0 {
            inst
        } else {
            self.ema * 0.65 + inst * 0.35
        };
        self.acc = 0;
        self.last = Instant::now();
        Some(self.render())
    }

    pub fn render(&self) -> String {
        let speed = if self.ema > 0.0 {
            self.ema
        } else {
            // 刚开始还没采样到：用平均值兜底
            let el = self.started.elapsed().as_secs_f64();
            if el > 0.0 {
                self.written as f64 / el
            } else {
                0.0
            }
        };
        let remain = self.total.saturating_sub(self.written);
        let eta = if speed > 0.0 {
            remain as f64 / speed
        } else {
            f64::NAN
        };
        format!("{:<12} 剩余 {}", human_rate(speed), human_eta(eta))
    }
}
