//! 层下载：并发、断点续传（HTTP Range）、指数退避重试、digest 校验、进度统计。
//!
//! 断点续传的实现要点（原 Go 版本这里是坏的）：
//!   1. `.part` 以 append 方式打开，绝不 O_TRUNC；
//!   2. 已有 `.part` 时发 `Range: bytes=<size>-`；
//!   3. 服务端返回 200（不支持 Range）才从头写，返回 206 就续写；
//!   4. 只有 sha256 与 digest 完全一致才 rename 成正式文件，否则删掉重下；
//!   5. Ctrl+C 只设标志位，已写入的字节全部留在 `.part` 里，下次直接续。

use anyhow::{anyhow, bail, Context, Result};
use indicatif::ProgressBar;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use crate::config::Config;
use crate::events::{emit, ProgressEvent};
use crate::registry::{BlobResponse, FetchError, FetchResult, Session, UA};
use crate::ui::{interrupted, SpeedMeter, Ui};
use crate::util::{digest_hex, ensure_dir, file_len, sha256_file};

#[derive(Debug, Clone)]
pub struct LayerJob {
    pub index: usize,
    pub digest: String,
    pub size: u64,
    pub urls: Vec<String>,
}

impl LayerJob {
    pub fn new(index: usize, digest: &str, size: u64, urls: Vec<String>) -> Self {
        LayerJob {
            index,
            digest: digest.to_string(),
            size,
            urls,
        }
    }
}

fn part_path(dir: &Path, digest: &str) -> PathBuf {
    dir.join(format!("{}.part", digest_hex(digest)))
}

/// 各层已写入字节的共享槽位；总进度 = base + 槽位之和，
/// 避免"重试/回退"时计数错乱，也避免分两批下载（config + layers）互相覆盖。
pub struct Tracker {
    slots: Vec<AtomicU64>,
    base: u64,
    bar: ProgressBar,
}

impl Tracker {
    fn new(n: usize, base: u64, bar: ProgressBar) -> Self {
        Tracker {
            slots: (0..n).map(|_| AtomicU64::new(0)).collect(),
            base,
            bar,
        }
    }
    fn set(&self, i: usize, v: u64) {
        if let Some(s) = self.slots.get(i) {
            s.store(v, Ordering::Relaxed);
        }
    }
    fn sync(&self) {
        let sum: u64 = self.slots.iter().map(|s| s.load(Ordering::Relaxed)).sum();
        let done = self.base + sum;
        self.bar.set_position(done);
        emit(ProgressEvent::Total {
            done,
            total: self.bar.length().unwrap_or(0),
        });
    }
}

/// 并发拉取全部层，返回下标对应的本地路径。
/// `base` 是本批数据在总进度条上的起始偏移（先下的 config blob 占用的字节数）。
pub fn fetch_all(
    session: &Session,
    jobs: &[LayerJob],
    cfg: &Config,
    blob_dir: &Path,
    ui: &Ui,
    base: u64,
) -> Result<Vec<PathBuf>> {
    ensure_dir(blob_dir)?;
    let n = jobs.len();
    let tracker = Tracker::new(n, base, ui.overall.clone());
    let cursor = AtomicUsize::new(0);
    let results: std::sync::Mutex<Vec<Option<Result<PathBuf>>>> =
        std::sync::Mutex::new((0..n).map(|_| None).collect());

    let workers = cfg.general.jobs.clamp(1, 16).min(n.max(1));
    ui.debug(&format!("并发数 {}，共 {} 层", workers, n));

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                if interrupted() {
                    break;
                }
                let i = cursor.fetch_add(1, Ordering::SeqCst);
                if i >= n {
                    break;
                }
                let r = fetch_one(session, &jobs[i], cfg, blob_dir, ui, &tracker, n);
                if r.is_ok() {
                    tracker.set(
                        i,
                        jobs[i].size.max(tracker.slots[i].load(Ordering::Relaxed)),
                    );
                    tracker.sync();
                }
                results.lock().unwrap()[i] = Some(r);
            });
        }
    });

    let mut paths: Vec<PathBuf> = Vec::with_capacity(n);
    let mut errors: Vec<String> = Vec::new();
    let mut done = 0usize;
    {
        let guard = results.lock().unwrap();
        for (i, r) in guard.iter().enumerate() {
            match r {
                Some(Ok(p)) => {
                    paths.push(p.clone());
                    done += 1;
                }
                Some(Err(e)) => errors.push(format!(
                    "层 {} ({}): {}",
                    i + 1,
                    &jobs[i].digest[..19.min(jobs[i].digest.len())],
                    e
                )),
                None => errors.push(format!("层 {}: 未开始（已中断）", i + 1)),
            }
        }
    }
    if interrupted() {
        bail!(
            "下载被中断：{}/{} 层完成，已下载数据保存在 {}，重跑同一条命令即可续传",
            done,
            n,
            blob_dir.display()
        );
    }
    if !errors.is_empty() {
        bail!(
            "{}/{} 层失败（成功的层已缓存，重跑会自动续传）：\n  - {}",
            errors.len(),
            n,
            errors.join("\n  - ")
        );
    }
    Ok(paths)
}

fn fetch_one(
    session: &Session,
    job: &LayerJob,
    cfg: &Config,
    blob_dir: &Path,
    ui: &Ui,
    tracker: &Tracker,
    count: usize,
) -> Result<PathBuf> {
    if !job.digest.starts_with("sha256:") {
        bail!("只支持 sha256 digest，收到: {}", job.digest);
    }
    let hex = digest_hex(&job.digest).to_string();
    let final_path = blob_dir.join(&hex);

    // 已有完整且校验通过的缓存：直接复用
    if final_path.exists() {
        let len = file_len(&final_path);
        if job.size == 0 || len == job.size {
            if sha256_file(&final_path).map(|h| h == hex).unwrap_or(false) {
                ui.debug(&format!("层 {} 命中缓存", hex));
                tracker.set(job.index, len);
                tracker.sync();
                return Ok(final_path);
            }
            ui.warn(&format!("缓存 {} 校验失败，重新下载", hex));
            let _ = fs::remove_file(&final_path);
        } else {
            let _ = fs::remove_file(&final_path);
        }
    }

    let part = part_path(blob_dir, &job.digest);
    let pb = ui.layer_bar(job.index, count, &job.digest, job.size);
    let mut last_err: Option<anyhow::Error> = None;

    for attempt in 0..=cfg.general.retries {
        if interrupted() {
            pb.abandon_with_message("已中断，保留 .part 以便续传");
            bail!("已中断");
        }
        match attempt_once(session, job, &part, ui, &pb, tracker, count) {
            Ok(size) => {
                // digest 校验：只有内容完全正确才落盘为正式文件
                let got = sha256_file(&part).with_context(|| "校验已下载文件失败")?;
                if got == hex {
                    if job.size > 0 && size != job.size {
                        last_err = Some(anyhow!(
                            "长度不符：期望 {} 字节，实际 {} 字节",
                            job.size,
                            size
                        ));
                    } else {
                        fs::rename(&part, &final_path).with_context(|| {
                            format!("重命名 {} -> {} 失败", part.display(), final_path.display())
                        })?;
                        pb.set_message("sha256 校验通过");
                        pb.finish_and_clear();
                        tracker.set(job.index, size);
                        tracker.sync();
                        return Ok(final_path);
                    }
                } else {
                    let _ = fs::remove_file(&part);
                    last_err = Some(anyhow!("sha256 校验失败：期望 {}，实际 {}", hex, got));
                    tracker.set(job.index, 0);
                    tracker.sync();
                }
            }
            Err(e) => {
                last_err = Some(e);
            }
        }
        if attempt < cfg.general.retries {
            let wait = backoff_ms(cfg, attempt);
            pb.set_message(format!("第 {} 次失败，{}ms 后重试", attempt + 1, wait));
            ui.debug(&format!(
                "层 {} 第 {} 次尝试失败: {}",
                &hex[..12.min(hex.len())],
                attempt + 1,
                last_err.as_ref().map(|e| e.to_string()).unwrap_or_default()
            ));
            std::thread::sleep(Duration::from_millis(wait));
        }
    }

    pb.abandon_with_message("失败（.part 已保留，可续传）");
    Err(last_err.unwrap_or_else(|| anyhow!("未知错误")))
}

fn backoff_ms(cfg: &Config, attempt: u32) -> u64 {
    let base = cfg.general.retry_backoff_ms.max(100);
    (base.saturating_mul(1u64 << attempt.min(6))).min(10_000)
}

/// 单次尝试：处理 Range/200/206，流式写盘并回报进度。返回写入后的文件长度。
fn attempt_once(
    session: &Session,
    job: &LayerJob,
    part: &Path,
    ui: &Ui,
    pb: &ProgressBar,
    tracker: &Tracker,
    count: usize,
) -> Result<u64> {
    let mut offset = file_len(part);
    tracker.set(job.index, offset);
    tracker.sync();

    let mut resp = open_blob_with_fallback(session, job, offset)?;
    if offset > 0 {
        ui.debug(&format!(
            "层 {} 断点续传：本地已有 {} 字节，服务端返回 HTTP {}",
            &digest_hex(&job.digest)[..12.min(digest_hex(&job.digest).len())],
            offset,
            resp.status
        ));
    }

    // 服务端忽略 Range 直接给了 200：内容可能已变化，只能从头来
    if offset > 0 && resp.status != 206 {
        ui.debug("服务端不支持 Range，从头下载该层");
        let _ = fs::remove_file(part);
        offset = 0;
        tracker.set(job.index, 0);
        tracker.sync();
        resp = open_blob_with_fallback(session, job, 0)?;
    }
    if resp.status != 200 && resp.status != 206 {
        bail!("意外状态码 {}", resp.status);
    }
    // manifest 没给 size 时用服务端 Content-Length 补齐进度条长度
    if job.size == 0 {
        if let Some(total) = resp.total {
            pb.set_length(total);
        }
    }

    let mut f = OpenOptions::new()
        .create(true)
        .write(true)
        .append(offset > 0)
        .truncate(offset == 0)
        .open(part)
        .with_context(|| format!("打开 {}", part.display()))?;

    pb.set_position(offset);
    let mut meter = SpeedMeter::new(job.size, offset);
    let mut buf = vec![0u8; 128 * 1024];
    let mut last_ui = std::time::Instant::now();

    loop {
        if interrupted() {
            f.flush().ok();
            bail!("已中断");
        }
        let n = match resp.reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                f.flush().ok();
                return Err(anyhow!("数据流中断: {}", e));
            }
        };
        f.write_all(&buf[..n])
            .with_context(|| "写盘失败（磁盘满？）")?;
        if let Some(msg) = meter.add(n as u64) {
            pb.set_message(msg.clone());
            emit(ProgressEvent::Layer {
                index: job.index,
                count,
                tag: digest_hex(&job.digest)[..12.min(digest_hex(&job.digest).len())].to_string(),
                done: meter.written,
                total: job.size,
                status: msg,
            });
        }
        if last_ui.elapsed() >= Duration::from_millis(120) {
            pb.set_position(meter.written);
            tracker.set(job.index, meter.written);
            tracker.sync();
            emit(ProgressEvent::Layer {
                index: job.index,
                count,
                tag: digest_hex(&job.digest)[..12.min(digest_hex(&job.digest).len())].to_string(),
                done: meter.written,
                total: job.size,
                status: String::new(),
            });
            last_ui = std::time::Instant::now();
        }
    }
    f.flush().ok();
    drop(f);

    let size = file_len(part);
    pb.set_position(size);
    tracker.set(job.index, size);
    tracker.sync();

    if job.size > 0 && size < job.size {
        bail!("传输被截断：{}/{} 字节", size, job.size);
    }
    Ok(size)
}

/// registry blob 优先；404 时回落到 manifest 里给的 foreign layer 地址。
fn open_blob_with_fallback(session: &Session, job: &LayerJob, offset: u64) -> Result<BlobResponse> {
    match session.open_blob(&job.digest, offset) {
        Ok(r) => Ok(r),
        Err(e) if (e.is_not_found() || e.retryable) && !job.urls.is_empty() => {
            let mut last = e;
            for url in &job.urls {
                match open_raw(&session.agent, url, offset) {
                    Ok(r) if r.status == 200 || r.status == 206 => return Ok(r),
                    Ok(r) => {
                        last = FetchError::new(r.status, format!("{} 返回 {}", url, r.status), true)
                    }
                    Err(x) => last = x,
                }
            }
            Err(anyhow!("{}", last))
        }
        Err(e) => Err(anyhow!("{}", e)),
    }
}

fn open_raw(agent: &ureq::Agent, url: &str, offset: u64) -> FetchResult<BlobResponse> {
    let mut req = agent.get(url).set("User-Agent", UA).set("Accept", "*/*");
    if offset > 0 {
        req = req.set("Range", &format!("bytes={}-", offset));
    }
    match req.call() {
        Ok(resp) => {
            let status = resp.status();
            let clen = resp
                .header("content-length")
                .and_then(|s| s.parse::<u64>().ok());
            Ok(BlobResponse {
                status,
                total: clen,
                reader: resp.into_reader(),
            })
        }
        Err(e) => Err(FetchError::from_ureq(e, url)),
    }
}
