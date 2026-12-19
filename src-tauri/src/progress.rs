use crate::error::AppError;
use serde::Serialize;
use std::io::{self, Read};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressUpdate {
    pub job_id: String,
    pub kind: String,
    pub phase: String,
    pub percent: Option<f64>,
    pub current_file: String,
    pub processed_bytes: u64,
    pub total_bytes: u64,
    pub speed_bps: f64,
    pub elapsed_ms: u64,
    pub eta_secs: Option<f64>,
    pub files_done: u64,
    pub files_total: u64,
}

struct Inner {
    job_id: String,
    kind: String,
    cancel: Arc<AtomicBool>,
    total: AtomicU64,
    done: AtomicU64,
    files_total: AtomicU64,
    files_done: AtomicU64,
    current: Mutex<String>,
    phase: Mutex<String>,
    start: Instant,
    last_emit: Mutex<Instant>,
    on_update: Box<dyn Fn(ProgressUpdate) + Send + Sync>,
}

#[derive(Clone)]
pub struct ProgressTracker {
    inner: Arc<Inner>,
}

impl ProgressTracker {
    pub fn new<F>(
        job_id: String,
        kind: &str,
        cancel: Arc<AtomicBool>,
        on_update: F,
    ) -> Self
    where
        F: Fn(ProgressUpdate) + Send + Sync + 'static,
    {
        let now = Instant::now();
        Self {
            inner: Arc::new(Inner {
                job_id,
                kind: kind.to_string(),
                cancel,
                total: AtomicU64::new(0),
                done: AtomicU64::new(0),
                files_total: AtomicU64::new(0),
                files_done: AtomicU64::new(0),
                current: Mutex::new(String::new()),
                phase: Mutex::new("准备中".to_string()),
                start: now,
                last_emit: Mutex::new(now - Duration::from_secs(1)),
                on_update: Box::new(on_update),
            }),
        }
    }

    pub fn set_phase(&self, phase: &str) {
        *self.inner.phase.lock().unwrap() = phase.to_string();
        self.emit(true);
    }

    pub fn set_total(&self, total: u64) {
        self.inner.total.store(total, Ordering::Relaxed);
    }

    pub fn set_files_total(&self, total: u64) {
        self.inner.files_total.store(total, Ordering::Relaxed);
    }

    pub fn set_current(&self, name: &str) {
        *self.inner.current.lock().unwrap() = name.to_string();
        self.emit(false);
    }

    pub fn advance(&self, bytes: u64) {
        self.inner.done.fetch_add(bytes, Ordering::Relaxed);
        // Avoid hammering the atomic files_done; emission is throttled internally.
        self.emit(false);
    }

    pub fn file_done(&self) {
        self.inner.files_done.fetch_add(1, Ordering::Relaxed);
        self.emit(false);
    }

    pub fn is_cancelled(&self) -> bool {
        self.inner.cancel.load(Ordering::Relaxed)
    }

    pub fn check_cancel(&self) -> Result<(), AppError> {
        if self.is_cancelled() {
            Err(AppError::cancelled())
        } else {
            Ok(())
        }
    }

    pub fn snapshot(&self) -> ProgressUpdate {
        let elapsed = self.inner.start.elapsed();
        let elapsed_ms = elapsed.as_millis() as u64;
        let done = self.inner.done.load(Ordering::Relaxed);
        let total = self.inner.total.load(Ordering::Relaxed);
        let speed = if elapsed.as_secs_f64() > 0.05 {
            done as f64 / elapsed.as_secs_f64()
        } else {
            0.0
        };
        let percent = if total > 0 {
            Some(((done as f64 / total as f64) * 100.0).clamp(0.0, 100.0))
        } else {
            None
        };
        let eta_secs = if total > 0 && speed > 1.0 {
            Some((total.saturating_sub(done) as f64 / speed).max(0.0))
        } else {
            None
        };
        ProgressUpdate {
            job_id: self.inner.job_id.clone(),
            kind: self.inner.kind.clone(),
            phase: self.inner.phase.lock().unwrap().clone(),
            percent,
            current_file: self.inner.current.lock().unwrap().clone(),
            processed_bytes: done,
            total_bytes: total,
            speed_bps: speed,
            elapsed_ms,
            eta_secs,
            files_done: self.inner.files_done.load(Ordering::Relaxed),
            files_total: self.inner.files_total.load(Ordering::Relaxed),
        }
    }

    pub fn emit(&self, force: bool) {
        if !force {
            let mut last = self.inner.last_emit.lock().unwrap();
            if last.elapsed() < Duration::from_millis(70) {
                return;
            }
            *last = Instant::now();
        } else {
            *self.inner.last_emit.lock().unwrap() = Instant::now();
        }
        let update = self.snapshot();
        (self.inner.on_update)(update);
    }

    /// Emit a completed snapshot with percent fixed to 100 when a total is known.
    pub fn finish(&self) {
        let mut update = self.snapshot();
        if update.total_bytes > 0 {
            update.processed_bytes = update.total_bytes;
            update.percent = Some(100.0);
            update.eta_secs = Some(0.0);
        }
        *self.inner.last_emit.lock().unwrap() = Instant::now();
        (self.inner.on_update)(update);
    }
}

/// Reader wrapper that reports bytes read and aborts when cancelled.
pub struct ProgressReader<R: Read> {
    inner: R,
    tracker: ProgressTracker,
}

impl<R: Read> ProgressReader<R> {
    pub fn new(inner: R, tracker: ProgressTracker) -> Self {
        Self { inner, tracker }
    }
}

impl<R: Read> Read for ProgressReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.tracker.is_cancelled() {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "CANCELLED"));
        }
        let n = self.inner.read(buf)?;
        if n > 0 {
            self.tracker.advance(n as u64);
        }
        Ok(n)
    }
}

/// Copy `reader` into `writer` in chunks, reporting progress and checking cancellation.
pub fn copy_with_progress<R: Read + ?Sized, W: io::Write>(
    reader: &mut R,
    writer: &mut W,
    tracker: &ProgressTracker,
    buf_size: usize,
) -> Result<u64, AppError> {
    let mut buf = vec![0u8; buf_size.max(16 * 1024)];
    let mut written = 0u64;
    loop {
        tracker.check_cancel()?;
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        writer.write_all(&buf[..n])?;
        tracker.advance(n as u64);
        written += n as u64;
    }
    Ok(written)
}

/// Read and discard all bytes from a reader (used to drain 7z solid blocks).
pub fn drain_reader<R: Read + ?Sized>(reader: &mut R, tracker: &ProgressTracker) -> Result<u64, AppError> {
    let mut buf = vec![0u8; 128 * 1024];
    let mut total = 0u64;
    loop {
        tracker.check_cancel()?;
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total += n as u64;
    }
    Ok(total)
}
