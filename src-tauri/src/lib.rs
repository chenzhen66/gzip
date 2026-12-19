mod cpu;
mod error;
mod formats;
mod model;
mod progress;
mod reader;
mod util;
mod writer;

use crate::error::AppError;
use crate::formats::FormatInfo;
use crate::model::*;
use crate::progress::ProgressTracker;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::menu::{Menu, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dragout::{DragItem, DragOptions};

pub struct AppState {
    jobs: Mutex<HashMap<String, Arc<AtomicBool>>>,
    next_job: AtomicU64,
    next_window: AtomicU64,
    archive_windows: Mutex<HashMap<String, String>>,
    auto_settings: AtomicBool,
}

impl AppState {
    fn new() -> Self {
        Self {
            jobs: Mutex::new(HashMap::new()),
            next_job: AtomicU64::new(0),
            next_window: AtomicU64::new(0),
            archive_windows: Mutex::new(HashMap::new()),
            auto_settings: AtomicBool::new(false),
        }
    }

    fn new_job(&self, kind: &str) -> (String, Arc<AtomicBool>) {
        let n = self.next_job.fetch_add(1, Ordering::SeqCst) + 1;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let cancel = Arc::new(AtomicBool::new(false));
        let id = format!("{}-{}-{}", kind, stamp, n);
        self.jobs.lock().unwrap().insert(id.clone(), cancel.clone());
        (id, cancel)
    }
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.as_bytes() {
        let c = *b;
        if c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.' | b'~') {
            out.push(c as char);
        } else {
            out.push_str(&format!("%{:02X}", c));
        }
    }
    out
}

fn build_window(app: &AppHandle, label: &str, url: String, title: String, width: f64, height: f64, min_width: f64, min_height: f64) -> Result<tauri::WebviewWindow, AppError> {
    let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App(url.into()))
        .title(title)
        .inner_size(width, height)
        .min_inner_size(min_width, min_height)
        .resizable(true)
        .center();
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(20.0, 24.0));
    builder
        .build()
        .map_err(|e| AppError::new("WINDOW", format!("无法创建窗口：{}", e)))
}

/// Show the settings window, or focus it when it already exists.
/// `auto` marks the window as opened automatically at launch (or Dock reopen), so it
/// can be closed again if the app was actually launched to open an archive.
fn ensure_settings_window(app: &AppHandle, auto: bool) -> Result<(), AppError> {
    let state = app.state::<AppState>();
    if let Some(existing) = app.get_webview_window("settings") {
        if !auto {
            state.auto_settings.store(false, Ordering::Relaxed);
        }
        let _ = existing.show();
        let _ = existing.unminimize();
        let _ = existing.set_focus();
        return Ok(());
    }
    state.auto_settings.store(auto, Ordering::Relaxed);
    let window = build_window(
        app,
        "settings",
        "index.html?view=settings".to_string(),
        "轻zip".to_string(),
        560.0,
        760.0,
        520.0,
        680.0,
    )?;
    let _ = window.set_focus();
    Ok(())
}

/// Open an archive in its own compact window. If a window for the
/// same path already exists, focus it instead of opening a duplicate.
fn ensure_archive_window(app: &AppHandle, path: &str) -> Result<(), AppError> {
    let state = app.state::<AppState>();
    let mut map = state.archive_windows.lock().unwrap();

    // Remove stale entries for windows that have been closed.
    let labels: Vec<String> = map.keys().cloned().collect();
    for label in labels {
        if app.get_webview_window(&label).is_none() {
            map.remove(&label);
        }
    }
    if let Some(label) = map.iter().find(|(_, p)| p.as_str() == path).map(|(l, _)| l.clone()) {
        if let Some(existing) = app.get_webview_window(&label) {
            let _ = existing.show();
            let _ = existing.unminimize();
            let _ = existing.set_focus();
            return Ok(());
        }
    }

    let n = state.next_window.fetch_add(1, Ordering::SeqCst) + 1;
    let label = format!("archive-{}", n);
    let file_name = Path::new(path)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "压缩包".to_string());
    let url = format!("index.html?view=archive&archive={}", percent_encode(path));
    let window = build_window(
        app,
        &label,
        url,
        format!("{} - 轻zip", file_name),
        1080.0,
        700.0,
        900.0,
        600.0,
    )?;
    map.insert(label, path.to_string());
    let _ = window.set_focus();
    Ok(())
}

#[tauri::command]
fn open_settings_window(app: AppHandle) -> Result<(), AppError> {
    ensure_settings_window(&app, false)
}

#[cfg(target_os = "macos")]
fn bundle_path_from_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    // .../qzip.app/Contents/MacOS/qzip -> .../qzip.app
    let contents = exe.parent()?.parent()?;
    if contents.file_name().map(|n| n == "Contents").unwrap_or(false) {
        let bundle = contents.parent()?;
        if bundle.extension().map(|e| e == "app").unwrap_or(false) {
            return Some(bundle.to_path_buf());
        }
    }
    None
}

/// Re-register the .app bundle with LaunchServices so Finder's "Open With" lists 轻zip.
#[tauri::command]
fn register_file_associations() -> Result<String, AppError> {
    #[cfg(target_os = "macos")]
    {
        let bundle = bundle_path_from_exe().ok_or_else(|| {
            AppError::new("UNSUPPORTED", "当前不是以 .app 方式运行，无需注册文件关联")
        })?;
        let lsregister = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";
        let status = Command::new(lsregister)
            .arg("-f")
            .arg(&bundle)
            .status()
            .map_err(|e| AppError::io("无法调用 LaunchServices", e))?;
        if status.success() {
            Ok("已注册到系统。请在访达中右键压缩包，选择「打开方式 → 轻zip」。".to_string())
        } else {
            Err(AppError::new("REGISTER", "注册文件关联失败，请将应用拖入「应用程序」文件夹后再试"))
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(AppError::unsupported("当前平台暂不支持自动注册文件关联"))
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct JobSpawned {
    job_id: String,
}

fn internal(err: impl std::fmt::Display) -> AppError {
    AppError::new("INTERNAL", format!("内部错误：{}", err))
}

fn spawn_job<F>(app: AppHandle, kind: &'static str, job_id: String, cancel: Arc<AtomicBool>, work: F)
where
    F: FnOnce(&ProgressTracker) -> Result<serde_json::Value, AppError> + Send + 'static,
{
    let app_for_progress = app.clone();
    let tracker = ProgressTracker::new(job_id.clone(), kind, cancel, move |update| {
        let _ = app_for_progress.emit("job-progress", update);
    });
    let jid = job_id.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let result = work(&tracker);
        match result {
            Ok(value) => {
                tracker.finish();
                let _ = app.emit(
                    "job-done",
                    JobDone {
                        job_id: jid.clone(),
                        kind: kind.to_string(),
                        result: value,
                    },
                );
            }
            Err(e) => {
                let _ = app.emit(
                    "job-error",
                    JobError {
                        job_id: jid.clone(),
                        kind: kind.to_string(),
                        code: e.code,
                        message: e.message,
                    },
                );
            }
        }
        let state = app.state::<AppState>();
        {
            let mut jobs = state.jobs.lock().unwrap();
            jobs.remove(&jid);
        }
    });
}

#[tauri::command]
async fn list_archive(req: ArchiveRequest) -> Result<ArchiveListing, AppError> {
    tauri::async_runtime::spawn_blocking(move || {
        reader::list_archive(&req.path, req.password.as_deref())
    })
    .await
    .map_err(internal)?
}

#[tauri::command]
async fn preview_entry(req: PreviewRequest) -> Result<PreviewResult, AppError> {
    tauri::async_runtime::spawn_blocking(move || reader::preview_entry(&req))
        .await
        .map_err(internal)?
}

#[tauri::command]
async fn delete_entries(req: ArchiveRequest, entries: Vec<String>) -> Result<ArchiveListing, AppError> {
    let path = req.path.clone();
    let password = req.password.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let dreq = DeleteRequest {
            path: path.clone(),
            entries,
            password: password.clone(),
        };
        reader::delete_entries(&dreq)?;
        reader::list_archive(&path, password.as_deref())
    })
    .await
    .map_err(internal)?
}

#[tauri::command]
fn start_extract(app: AppHandle, state: State<AppState>, req: ExtractRequest) -> Result<JobSpawned, AppError> {
    let (job_id, cancel) = state.new_job("extract");
    let jid = job_id.clone();
    spawn_job(app, "extract", job_id.clone(), cancel, move |tracker| {
        let summary = reader::extract_archive(&req, tracker)?;
        serde_json::to_value(summary).map_err(internal)
    });
    Ok(JobSpawned { job_id: jid })
}

#[tauri::command]
fn start_test(app: AppHandle, state: State<AppState>, req: ArchiveRequest) -> Result<JobSpawned, AppError> {
    let (job_id, cancel) = state.new_job("test");
    let jid = job_id.clone();
    spawn_job(app, "test", job_id.clone(), cancel, move |tracker| {
        let summary = reader::test_archive(&req, tracker)?;
        serde_json::to_value(summary).map_err(internal)
    });
    Ok(JobSpawned { job_id: jid })
}

#[tauri::command]
fn start_compress(app: AppHandle, state: State<AppState>, req: CompressRequest) -> Result<JobSpawned, AppError> {
    let (job_id, cancel) = state.new_job("compress");
    let jid = job_id.clone();
    spawn_job(app, "compress", job_id.clone(), cancel, move |tracker| {
        let summary = writer::compress_archive(&req, tracker)?;
        serde_json::to_value(summary).map_err(internal)
    });
    Ok(JobSpawned { job_id: jid })
}

#[tauri::command]
fn start_add(app: AppHandle, state: State<AppState>, req: AddRequest) -> Result<JobSpawned, AppError> {
    let (job_id, cancel) = state.new_job("add");
    let jid = job_id.clone();
    spawn_job(app, "add", job_id.clone(), cancel, move |tracker| {
        let summary = writer::add_to_archive(&req, tracker)?;
        serde_json::to_value(summary).map_err(internal)
    });
    Ok(JobSpawned { job_id: jid })
}

#[tauri::command]
fn cancel_job(state: State<AppState>, req: JobRequest) -> Result<(), AppError> {
    if let Some(flag) = state.jobs.lock().unwrap().get(&req.job_id) {
        flag.store(true, Ordering::Relaxed);
    }
    Ok(())
}

#[tauri::command]
fn stat_paths(req: StatRequest) -> Vec<StatInfo> {
    req.paths
        .into_iter()
        .map(|p| {
            let path = Path::new(&p);
            let name = path
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| p.clone());
            match std::fs::symlink_metadata(path) {
                Ok(meta) => StatInfo {
                    path: p.clone(),
                    name,
                    is_dir: meta.is_dir(),
                    size: if meta.is_dir() { 0 } else { meta.len() },
                    exists: true,
                },
                Err(_) => StatInfo {
                    path: p.clone(),
                    name,
                    is_dir: false,
                    size: 0,
                    exists: false,
                },
            }
        })
        .collect()
}

#[tauri::command]
fn probe_path(req: PathRequest) -> ProbeResult {
    let p = Path::new(&req.path);
    if !p.is_file() {
        return ProbeResult {
            is_archive: false,
            format: None,
            format_label: None,
            is_split: false,
        };
    }
    match formats::detect(&req.path) {
        Some(det) => ProbeResult {
            is_archive: true,
            format: Some(det.format.key().to_string()),
            format_label: Some(det.format.label().to_string()),
            is_split: det.is_split,
        },
        None => ProbeResult {
            is_archive: false,
            format: None,
            format_label: None,
            is_split: false,
        },
    }
}

#[tauri::command]
fn reveal_item(req: PathRequest) -> Result<(), AppError> {
    let p = Path::new(&req.path);
    if !p.exists() {
        return Err(AppError::new("NOT_FOUND", "文件或文件夹不存在"));
    }
    Command::new("open")
        .arg("-R")
        .arg(p)
        .spawn()
        .map_err(|e| AppError::io("无法打开访达", e))?;
    Ok(())
}

#[tauri::command]
fn open_path(req: PathRequest) -> Result<(), AppError> {
    let p = Path::new(&req.path);
    if !p.exists() {
        return Err(AppError::new("NOT_FOUND", "文件或文件夹不存在"));
    }
    Command::new("open")
        .arg(p)
        .spawn()
        .map_err(|e| AppError::io("无法打开", e))?;
    Ok(())
}

fn library_path(app: &AppHandle) -> Result<PathBuf, AppError> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| AppError::io("无法确定应用数据目录", e))?;
    std::fs::create_dir_all(&dir).map_err(|e| AppError::io("无法创建应用数据目录", e))?;
    Ok(dir.join("library.json"))
}

#[tauri::command]
fn save_prefs(app: AppHandle, prefs: Prefs) -> Result<(), AppError> {
    let mut lib = load_library(app.clone())?;
    lib.prefs = prefs;
    save_library(app, lib)
}

#[tauri::command]
fn load_library(app: AppHandle) -> Result<Library, AppError> {
    let path = library_path(&app)?;
    if !path.exists() {
        return Ok(Library::default());
    }
    let data = std::fs::read(&path).map_err(|e| AppError::io("读取数据失败", e))?;
    match serde_json::from_slice::<Library>(&data) {
        Ok(mut lib) => {
            lib.recents.truncate(20);
            lib.favorites.truncate(50);
            Ok(lib)
        }
        Err(_) => Ok(Library::default()),
    }
}

#[tauri::command]
fn save_library(app: AppHandle, req: Library) -> Result<(), AppError> {
    let path = library_path(&app)?;
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_vec_pretty(&req).map_err(internal)?;
    std::fs::write(&tmp, data).map_err(|e| AppError::io("保存数据失败", e))?;
    std::fs::rename(&tmp, &path).map_err(|e| AppError::io("保存数据失败", e))?;
    Ok(())
}

#[tauri::command]
fn get_formats() -> Vec<FormatInfo> {
    formats::format_catalog()
}

#[tauri::command]
fn app_info() -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        arch: std::env::consts::ARCH.to_string(),
        os: std::env::consts::OS.to_string(),
    }
}

fn collect_startup_paths() -> Vec<String> {
    std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .filter(|a| {
            let p = Path::new(a);
            p.is_file() && formats::detect(a).is_some()
        })
        .collect()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DragOutRequest {
    archive: String,
    entries: Vec<String>,
    #[serde(default)]
    password: Option<String>,
}

fn cleanup_drag_temps() {
    let base = std::env::temp_dir().join("qzip-drag");
    if let Ok(entries) = std::fs::read_dir(&base) {
        for entry in entries.flatten() {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Start a native drag session immediately (NSFilePromiseProvider). Entries are only
/// extracted after the user drops them into Finder, so the system drag preview appears
/// right under the cursor while it is still inside the qzip window.
#[tauri::command]
fn start_drag_out(window: tauri::WebviewWindow, req: DragOutRequest) -> Result<u64, AppError> {
    if req.entries.is_empty() {
        return Err(AppError::invalid("没有可拖出的项目"));
    }
    if formats::detect(&req.archive).is_none() {
        return Err(AppError::unsupported("不支持的压缩包格式"));
    }
    let normalized: Vec<String> = req
        .entries
        .iter()
        .map(|e| util::normalize_entry_path(e).0)
        .filter(|e| !e.is_empty())
        .collect();
    if normalized.is_empty() {
        return Err(AppError::invalid("没有可拖出的项目"));
    }
    let mut selected: Vec<String> = Vec::new();
    for norm in &normalized {
        if normalized
            .iter()
            .any(|other| other != norm && norm.starts_with(&format!("{}/", other)))
        {
            continue;
        }
        if !selected.contains(norm) {
            selected.push(norm.clone());
        }
    }
    let mut items: Vec<DragItem> = Vec::new();
    let mut used_names: Vec<String> = Vec::new();
    for entry in selected {
        let base_name = entry.rsplit('/').next().unwrap_or("file").to_string();
        let mut name = base_name.clone();
        let mut n = 2;
        while used_names.contains(&name) {
            name = if let Some(dot) = base_name.rfind('.') {
                if dot == 0 {
                    format!("{} ({})", base_name, n)
                } else {
                    format!("{} ({}){}", &base_name[..dot], n, &base_name[dot..])
                }
            } else {
                format!("{} ({})", base_name, n)
            };
            n += 1;
        }
        used_names.push(name.clone());
        let archive = req.archive.clone();
        let password = req.password.clone();
        items.push(DragItem::promise(name, move |dest| {
            reader::extract_entry_to_path(&archive, &entry, password.as_deref(), dest)
                .map_err(|e| e.message)
        }));
    }
    tauri_plugin_dragout::start_drag(&window, items, DragOptions::default())
        .map(|session| session.id)
        .map_err(|e| AppError::new("DRAG", format!("无法开始拖出：{:?}", e)))
}

fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn finder_quick_action_files() -> (String, String) {
    let script = r#"#!/bin/bash
REQ_DIR="$HOME/Library/Application Support/com.phanthy.qzip/requests"
mkdir -p "$REQ_DIR"
REQ="$REQ_DIR/$(date +%s)-$$.req"
{
  printf 'compress\n'
  for f in "$@"; do printf '%s\n' "$f"; done
} > "$REQ"
/usr/bin/open -b com.phanthy.qzip
"#;
    let info = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>NSServices</key>
  <array>
    <dict>
      <key>NSMenuItem</key>
      <dict><key>default</key><string>以 qzip 压缩</string></dict>
      <key>NSMessage</key>
      <string>runWorkflowAsService</string>
      <key>NSRequiredContext</key>
      <dict><key>NSApplicationIdentifier</key><string>com.apple.finder</string></dict>
      <key>NSSendFileTypes</key>
      <array><string>public.item</string></array>
    </dict>
  </array>
</dict>
</plist>
"#;
    let wflow = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>AMApplicationBuild</key><string>523</string>
  <key>AMApplicationVersion</key><string>2.10</string>
  <key>AMDocumentVersion</key><string>2</string>
  <key>actions</key>
  <array>
    <dict>
      <key>action</key>
      <dict>
        <key>AMAccepts</key>
        <dict>
          <key>Container</key><string>AMAcceptWoneself_File</string>
          <key>OptionalData</key><array><string>public.item</string></array>
          <key>Types</key><array><string>com.apple.cocoa.string</string></array>
        </dict>
        <key>AMActionVersion</key><string>2.0.3</string>
        <key>AMApplication</key><array><string>Automator</string></array>
        <key>AMParameterProperties</key>
        <dict>
          <key>COMMAND_STRING</key><dict/>
          <key>CheckedForUserDefaultShell</key><dict/>
          <key>inputMethod</key><dict/>
          <key>shell</key><dict/>
          <key>source</key><dict/>
        </dict>
        <key>AMProvides</key>
        <dict>
          <key>Container</key><string>AMProvidestring</string>
          <key>Types</key><array><string>com.apple.cocoa.string</string></array>
        </dict>
        <key>ActionBundlePath</key><string>/System/Library/Automator/Run Shell Script.action</string>
        <key>ActionName</key><string>Run Shell Script</string>
        <key>ActionParameters</key>
        <dict>
          <key>COMMAND_STRING</key><string>__SCRIPT__</string>
          <key>CheckedForUserDefaultShell</key><true/>
          <key>inputMethod</key><integer>1</integer>
          <key>shell</key><string>/bin/bash</string>
          <key>source</key><string></string>
        </dict>
        <key>BundleIdentifier</key><string>com.apple.RunShellScript</string>
        <key>CFBundleVersion</key><string>2.0.3</string>
        <key>CanShowSelectedItemsWhenRun</key><false/>
        <key>CanShowWhenRun</key><true/>
        <key>Category</key><array><string>AMCategoryUtilities</string></array>
        <key>Class Name</key><string>RunShellScriptAction</string>
        <key>InputUUID</key><string>2F6C6E8E-4A4F-4D35-9B1A-0C5D1E7A9B01</string>
        <key>Keywords</key><array><string>Shell</string><string>Script</string><string>Command</string><string>Run</string><string>Unix</string></array>
        <key>OutputUUID</key><string>2F6C6E8E-4A4F-4D35-9B1A-0C5D1E7A9B02</string>
        <key>UUID</key><string>2F6C6E8E-4A4F-4D35-9B1A-0C5D1E7A9B03</string>
        <key>UnlocalizedApplications</key><array><string>Automator</string></array>
        <key>arguments</key><dict/>
        <key>isViewVisible</key><integer>1</integer>
        <key>location</key><string>309.000000:251.000000</string>
        <key>nibPath</key><string>/System/Library/Automator/Run Shell Script.action/Contents/Resources/Base.lproj/main.nib</string>
      </dict>
      <key>isEnabled</key><true/>
      <key>parameterValue</key><dict/>
    </dict>
  </array>
  <key>connectors</key><dict/>
  <key>workflowMetaData</key>
  <dict>
    <key>serviceApplicationBundleID</key><string>com.apple.finder</string>
    <key>serviceApplicationPath</key><string>/System/Library/CoreServices/Finder.app</string>
    <key>serviceInputTypeIdentifier</key><string>com.apple.Automator.fileSystemObject</string>
    <key>serviceOutputTypeIdentifier</key><string>com.apple.Automator.nothing</string>
    <key>serviceProcessesInput</key><integer>0</integer>
    <key>workflowTypeIdentifier</key><string>com.apple.Automator.servicesMenu</string>
  </dict>
</dict>
</plist>
"#;
    let wflow = wflow.replace("__SCRIPT__", &xml_escape(script));
    (info.to_string(), wflow)
}

/// Install (or refresh) a Finder Quick Action / Service named "以 qzip 压缩".
fn install_quick_action_inner() -> Result<bool, AppError> {
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var("HOME").map_err(|_| AppError::new("HOME", "无法确定用户目录"))?;
        let workflow = PathBuf::from(&home)
            .join("Library/Services")
            .join("以 qzip 压缩.workflow");
        let contents = workflow.join("Contents");
        std::fs::create_dir_all(&contents).map_err(|e| AppError::io("无法创建访达快速操作目录", e))?;
        let (info, wflow) = finder_quick_action_files();
        let info_path = contents.join("Info.plist");
        let wflow_path = contents.join("document.wflow");
        let changed = std::fs::read_to_string(&info_path).map(|s| s != info).unwrap_or(true)
            || std::fs::read_to_string(&wflow_path).map(|s| s != wflow).unwrap_or(true);
        if changed {
            std::fs::write(&info_path, info).map_err(|e| AppError::io("写入快速操作失败", e))?;
            std::fs::write(&wflow_path, wflow).map_err(|e| AppError::io("写入快速操作失败", e))?;
            let pbs = "/System/Library/CoreServices/pbs";
            if Path::new(pbs).exists() {
                let _ = Command::new(pbs).arg("-update").status();
            }
        }
        // Enable the embedded Finder Sync extension (top-level context menu items).
        let pluginkit = "/usr/bin/pluginkit";
        if let Some(bundle) = bundle_path_from_exe() {
            let appex = bundle.join("Contents/PlugIns/QZipFinderSync.appex");
            if appex.exists() && Path::new(pluginkit).exists() {
                let _ = Command::new(pluginkit).arg("-a").arg(&appex).status();
                let _ = Command::new(pluginkit).args(["-e", "use", "-i", "com.phanthy.qzip.FinderSync"]).status();
            }
        }
        Ok(changed)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(AppError::unsupported("当前平台暂不支持访达快速操作"))
    }
}

#[tauri::command]
fn install_finder_quick_action() -> Result<String, AppError> {
    install_quick_action_inner()?;
    Ok("已启用访达菜单。请在访达中右键文件夹或文件，使用「用轻zip压缩为 ZIP / 7Z」；如未出现，请在 系统设置 → 通用 → 登录项与扩展 → 访达扩展 中启用「轻zip 访达扩展」。".to_string())
}

fn requests_dirs(app: &AppHandle) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(d) = app.path().app_data_dir() {
        dirs.push(d.join("requests"));
    }
    // Requests written by the sandboxed Finder Sync extension live in its container.
    if let Ok(home) = std::env::var("HOME") {
        dirs.push(
            PathBuf::from(home)
                .join("Library/Containers/com.phanthy.qzip.FinderSync/Data/Library/Application Support/com.phanthy.qzip/requests"),
        );
    }
    dirs
}

/// Open an archive in a new window; `extract` makes the window start smart-extracting
/// right after the archive has loaded.
fn create_extract_window(app: &AppHandle, path: &str) -> Result<(), AppError> {
    if formats::detect(path).is_none() {
        return Ok(());
    }
    let state = app.state::<AppState>();
    let n = state.next_window.fetch_add(1, Ordering::SeqCst) + 1;
    let label = format!("archive-{}", n);
    let url = format!("index.html?view=archive&extract=1&archive={}", percent_encode(path));
    let window = build_window(app, &label, url, format!("{} - 轻zip", formats::file_name_of(path)), 1080.0, 700.0, 900.0, 600.0)?;
    state.archive_windows.lock().unwrap().insert(label, format!("extract:{}", n));
    let _ = window.set_focus();
    Ok(())
}

/// Process requests written by the Finder Quick Action / Service.
fn process_finder_requests(app: &AppHandle) -> usize {
    let mut files: Vec<PathBuf> = Vec::new();
    for dir in requests_dirs(app) {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            files.extend(entries.flatten().map(|e| e.path()).filter(|p| p.extension().map(|x| x == "req").unwrap_or(false)));
        }
    }
    files.sort();
    let mut handled = 0usize;
    for file in files {
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        let _ = std::fs::remove_file(&file);
        let mut lines = text.lines();
        let action = lines.next().unwrap_or("").trim().to_string();
        let mut format: Option<String> = None;
        let mut paths: Vec<String> = Vec::new();
        for line in lines {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Some(f) = line.strip_prefix("format=") {
                format = Some(f.to_string());
            } else if Path::new(line).exists() {
                paths.push(line.to_string());
            }
        }
        if paths.is_empty() {
            continue;
        }
        match action.as_str() {
            "compress" => {
                if create_new_archive_window(app, &paths, format.as_deref()).is_ok() {
                    handled += 1;
                }
            }
            "open" => {
                for p in &paths {
                    if formats::detect(p).is_some() {
                        let _ = ensure_archive_window(app, p);
                        handled += 1;
                    }
                }
            }
            "extract" => {
                for p in &paths {
                    if create_extract_window(app, p).is_ok() {
                        handled += 1;
                    }
                }
            }
            _ => {}
        }
    }
    handled
}

/// Open a fresh archive window that immediately shows the "New Archive" dialog for the
/// given source paths (used by the Finder Quick Action "以 qzip 压缩").
fn create_new_archive_window(app: &AppHandle, sources: &[String], format: Option<&str>) -> Result<(), AppError> {
    let state = app.state::<AppState>();
    let n = state.next_window.fetch_add(1, Ordering::SeqCst) + 1;
    let label = format!("archive-{}", n);
    let mut url = String::from("index.html?view=archive&new=1");
    if let Some(fmt) = format {
        if matches!(fmt, "zip" | "7z" | "tar.gz" | "tar.xz" | "tar.zst" | "tar.bz2" | "tar" | "gz" | "bz2" | "xz" | "zst") {
            url.push_str("&format=");
            url.push_str(&percent_encode(fmt));
        }
    }
    for src in sources {
        url.push_str("&sources=");
        url.push_str(&percent_encode(src));
    }
    let window = build_window(
        app,
        &label,
        url,
        "新建压缩包 - 轻zip".to_string(),
        1080.0,
        700.0,
        900.0,
        600.0,
    )?;
    state.archive_windows.lock().unwrap().insert(label, format!("new:{}", n));
    let _ = window.set_focus();
    Ok(())
}

fn build_menu(app: &tauri::App) -> tauri::Result<()> {
    let app_menu = Submenu::with_items(
        app,
        "轻zip",
        true,
        &[
            &PredefinedMenuItem::about(app, Some("关于轻zip"), None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::hide(app, None)?,
            &PredefinedMenuItem::hide_others(app, None)?,
            &PredefinedMenuItem::show_all(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::quit(app, Some("退出轻zip"))?,
        ],
    )?;
    let edit_menu = Submenu::with_items(
        app,
        "编辑",
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;
    let window_menu = Submenu::with_items(
        app,
        "窗口",
        true,
        &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::maximize(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::close_window(app, None)?,
        ],
    )?;
    let menu = Menu::with_items(app, &[&app_menu, &edit_menu, &window_menu])?;
    app.set_menu(menu)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_dragout::init())
        .manage(AppState::new())
        .setup(|app| {
            build_menu(app)?;
            cleanup_drag_temps();
            let _ = install_quick_action_inner();
            let handle = app.handle().clone();
            let startup = collect_startup_paths();
            let pending = process_finder_requests(&handle);
            if startup.is_empty() && pending == 0 {
                // When the app is launched by opening a document (Finder "Open With"),
                // macOS delivers RunEvent::Opened shortly after setup. Wait briefly, then
                // show settings only if no archive window was requested. If Opened arrives
                // even later, the auto-created settings window is closed at that point.
                let timer_handle = handle.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(900));
                    let h = timer_handle.clone();
                    let _ = timer_handle.run_on_main_thread(move || {
                        let state = h.state::<AppState>();
                        let has_archives = {
                            let mut map = state.archive_windows.lock().unwrap();
                            let labels: Vec<String> = map.keys().cloned().collect();
                            for label in labels {
                                if h.get_webview_window(&label).is_none() {
                                    map.remove(&label);
                                }
                            }
                            !map.is_empty()
                        };
                        if !has_archives && h.get_webview_window("settings").is_none() {
                            if let Err(e) = ensure_settings_window(&h, true) {
                                eprintln!("failed to create settings window: {}", e.message);
                            }
                        }
                    });
                });
            } else {
                for path in &startup {
                    if let Err(e) = ensure_archive_window(&handle, path) {
                        eprintln!("failed to create archive window: {}", e.message);
                    }
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_archive,
            preview_entry,
            delete_entries,
            start_extract,
            start_test,
            start_compress,
            start_add,
            cancel_job,
            probe_path,
            stat_paths,
            reveal_item,
            open_path,
            load_library,
            save_library,
            save_prefs,
            get_formats,
            app_info,
            open_settings_window,
            register_file_associations,
            install_finder_quick_action,
            start_drag_out
        ])
        .build(tauri::generate_context!())
        .expect("error while building qzip");

    app.run(move |app_handle, event| match event {
        RunEvent::Opened { urls } => {
            let paths: Vec<String> = urls
                .into_iter()
                .filter_map(|u| u.to_file_path().ok())
                .filter(|p| p.is_file())
                .map(|p| p.to_string_lossy().to_string())
                .filter(|p| formats::detect(p).is_some())
                .collect();
            if paths.is_empty() {
                return;
            }
            for path in &paths {
                if let Err(e) = ensure_archive_window(app_handle, path) {
                    eprintln!("failed to open archive window: {}", e.message);
                }
            }
            // If the settings window was created automatically (launch/reopen) and the
            // app was actually asked to open archive(s), close that auto settings window
            // so the user only sees the archive window(s).
            let state = app_handle.state::<AppState>();
            if state.auto_settings.swap(false, Ordering::SeqCst) {
                if let Some(settings) = app_handle.get_webview_window("settings") {
                    let _ = settings.close();
                }
            }
        }
        RunEvent::Reopen { has_visible_windows, .. } => {
            let handled = process_finder_requests(app_handle);
            if handled == 0 && !has_visible_windows {
                let _ = ensure_settings_window(app_handle, true);
            }
        }
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::Format;
    use std::fs;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    fn tracker() -> ProgressTracker {
        ProgressTracker::new("t".into(), "test", Arc::new(AtomicBool::new(false)), |_| {})
    }

    fn compress(src: &Path, dest: &Path, format: Format, password: Option<&str>, encrypt_names: bool, split: Option<u64>) -> CompressSummary {
        let req = CompressRequest {
            sources: vec![src.to_string_lossy().to_string()],
            dest: dest.to_string_lossy().to_string(),
            format: format.key().to_string(),
            level: 5,
            method: None,
            password: password.map(|s| s.to_string()),
            encrypt_names,
            split_size: split,
            comment: None,
        };
        writer::compress_archive(&req, &tracker()).unwrap()
    }

    fn extract(path: &str, dest: &Path, selected: &[&str], password: Option<&str>) -> ExtractSummary {
        let req = ExtractRequest {
            path: path.to_string(),
            dest: dest.to_string_lossy().to_string(),
            selected: selected.iter().map(|s| s.to_string()).collect(),
            password: password.map(|s| s.to_string()),
            policy: Some("rename".into()),
        };
        reader::extract_archive(&req, &tracker()).unwrap()
    }

    #[test]
    fn roundtrip_formats_and_passwords() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        fs::create_dir_all(src.join("资料/子目录")).unwrap();
        fs::write(src.join("hello.txt"), "Hello qzip 你好\n").unwrap();
        fs::write(src.join("资料/子目录/data.bin"), (0u8..=255).collect::<Vec<u8>>()).unwrap();
        fs::write(src.join("资料/big.txt"), "The quick brown fox jumps over the lazy dog.\n".repeat(3000)).unwrap();
        for (i, (fmt, method)) in [
            (Format::Zip, Some("deflate")), (Format::Zip, Some("zstd")), (Format::SevenZ, None),
            (Format::Tar, None), (Format::TarGz, None), (Format::TarBz2, None), (Format::TarXz, None), (Format::TarZst, None),
        ].iter().enumerate() {
            let dest = tmp.path().join(format!("out-{}.{}", i, fmt.default_extension()));
            let mut req = CompressRequest {
                sources: vec![src.to_string_lossy().to_string()], dest: dest.to_string_lossy().to_string(),
                format: fmt.key().to_string(), level: 5, method: method.map(|s| s.to_string()),
                password: None, encrypt_names: false, split_size: None, comment: None,
            };
            req.method = method.map(|s| s.to_string());
            let sum = writer::compress_archive(&req, &tracker()).unwrap();
            assert_eq!(sum.files, 3, "{:?} {:?}", fmt, method);
            let out = tmp.path().join(format!("x-{}", i));
            let ex = extract(&dest.to_string_lossy(), &out, &[], None);
            assert_eq!(ex.files, 3);
            assert!(fs::read_to_string(out.join("src/hello.txt")).unwrap().contains("qzip"));
            assert_eq!(fs::read(out.join("src/资料/子目录/data.bin")).unwrap(), (0u8..=255).collect::<Vec<u8>>());
        }
        // Encrypted ZIP + header-encrypted 7z.
        let z = tmp.path().join("locked.zip");
        compress(&src, &z, Format::Zip, Some("pw-密码"), false, None);
        let listing = reader::list_archive(&z.to_string_lossy(), None).unwrap();
        assert!(listing.encrypted);
        let out = tmp.path().join("locked-out");
        extract(&z.to_string_lossy(), &out, &[], Some("pw-密码"));
        assert!(out.join("src/hello.txt").is_file());
        let s7 = tmp.path().join("locked.7z");
        compress(&src, &s7, Format::SevenZ, Some("pw-7z"), true, None);
        assert_eq!(reader::list_archive(&s7.to_string_lossy(), None).unwrap_err().code, "NEED_PASSWORD");
        let out7 = tmp.path().join("locked7-out");
        extract(&s7.to_string_lossy(), &out7, &[], Some("pw-7z"));
        assert!(out7.join("src/hello.txt").is_file());
    }

    #[test]
    fn split_add_delete_and_preview() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("proj");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("a.txt"), "alpha").unwrap();
        let mut state = 0x1234_5678u32;
        let random: Vec<u8> = (0..180_000).map(|_| { state = state.wrapping_mul(1664525).wrapping_add(1013904223); (state >> 24) as u8 }).collect();
        fs::write(src.join("random.bin"), random).unwrap();
        let split = tmp.path().join("split.zip");
        let sum = compress(&src, &split, Format::Zip, None, false, Some(70 * 1024));
        assert!(sum.volumes.len() >= 2);
        let listing = reader::list_archive(&sum.output, None).unwrap();
        assert!(listing.is_split);
        let out = tmp.path().join("split-out");
        extract(&sum.output, &out, &[], None);
        assert_eq!(fs::read(out.join("proj/a.txt")).unwrap(), b"alpha");

        let zip = tmp.path().join("plain.zip");
        compress(&src.join("a.txt"), &zip, Format::Zip, None, false, None);
        fs::write(tmp.path().join("extra.txt"), "extra").unwrap();
        writer::add_to_archive(&AddRequest {
            archive: zip.to_string_lossy().to_string(),
            sources: vec![tmp.path().join("extra.txt").to_string_lossy().to_string()],
            password: None, level: 5, method: None,
        }, &tracker()).unwrap();
        let pv = reader::preview_entry(&PreviewRequest { path: zip.to_string_lossy().to_string(), entry: "extra.txt".into(), password: None }).unwrap();
        assert_eq!(pv.content.as_deref(), Some("extra"));
        reader::delete_entries(&DeleteRequest { path: zip.to_string_lossy().to_string(), entries: vec!["extra.txt".into()], password: None }).unwrap();
        let listing = reader::list_archive(&zip.to_string_lossy(), None).unwrap();
        assert!(!listing.entries.iter().any(|e| e.path == "extra.txt"));
        assert!(listing.entries.iter().any(|e| e.path == "a.txt"));
    }

    #[test]
    fn drag_promises_write_entries_to_exact_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        fs::create_dir_all(src.join("资料/子目录")).unwrap();
        fs::write(src.join("hello.txt"), "Hello drag 你好").unwrap();
        fs::write(src.join("资料/子目录/data.bin"), (0u8..=255).collect::<Vec<u8>>()).unwrap();
        let zip = tmp.path().join("drag.zip");
        compress(&src, &zip, Format::Zip, None, false, None);
        let z = zip.to_string_lossy().to_string();
        let f = tmp.path().join("drop/renamed.txt");
        reader::extract_entry_to_path(&z, "src/hello.txt", None, &f).unwrap();
        assert!(fs::read_to_string(&f).unwrap().contains("drag"));
        let n = tmp.path().join("drop/data.bin");
        reader::extract_entry_to_path(&z, "src/资料/子目录/data.bin", None, &n).unwrap();
        assert_eq!(fs::read(&n).unwrap(), (0u8..=255).collect::<Vec<u8>>());
        let d = tmp.path().join("drop/资料文件夹");
        reader::extract_entry_to_path(&z, "src/资料", None, &d).unwrap();
        assert!(d.join("子目录/data.bin").is_file());
        assert_eq!(reader::extract_entry_to_path(&z, "src/nope.txt", None, &tmp.path().join("drop/nope")).unwrap_err().code, "NOT_FOUND");
    }
}
