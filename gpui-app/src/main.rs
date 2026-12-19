use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

#[path = "../../src-tauri/src/error.rs"]
mod error;
#[path = "../../src-tauri/src/formats.rs"]
mod formats;
#[path = "../../src-tauri/src/model.rs"]
mod model;
#[path = "../../src-tauri/src/progress.rs"]
mod progress;
#[path = "../../src-tauri/src/reader.rs"]
mod reader;
#[path = "../../src-tauri/src/util.rs"]
mod util;
#[path = "../../src-tauri/src/writer.rs"]
mod writer;
#[path = "../../src-tauri/src/cpu.rs"]
mod cpu;
mod icons;

use formats::Format;
use model::*;
use progress::ProgressTracker;

#[derive(Clone, Copy, Default)]
struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == "brand.png" {
            return Ok(Some(Cow::Borrowed(include_bytes!("../../public/icon.png"))));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        gpui_kit::assets::Assets.list(path)
    }
}

#[derive(Clone, Copy)]
struct Tokens {
    bg: Rgba,
    sidebar: Rgba,
    panel: Rgba,
    panel_soft: Rgba,
    input_bg: Rgba,
    text: Rgba,
    text2: Rgba,
    text3: Rgba,
    border: Rgba,
    border_strong: Rgba,
    hover: Rgba,
    hover_strong: Rgba,
    accent: Rgba,
    accent_strong: Rgba,
    accent_soft: Rgba,
    row_hover: Rgba,
    row_selected: Rgba,
    good: Rgba,
    danger: Rgba,
    danger_soft: Rgba,
    zebra: Rgba,
    switch_bg: Rgba,
    switch_on: Rgba,
    primary_fg: Rgba,
    preview_bg: Rgba,
}

fn c(hex: u32) -> Rgba {
    rgb(hex)
}

fn ca(hex: u32) -> Rgba {
    rgba(hex)
}

fn tokens(dark: bool) -> Tokens {
    if dark {
        Tokens {
            bg: c(0x111113),
            sidebar: c(0x151517),
            panel: c(0x1b1b1e),
            panel_soft: c(0x222226),
            input_bg: c(0x17171a),
            text: c(0xf1f1f3),
            text2: c(0xa8a8b0),
            text3: c(0x75757e),
            border: ca(0xffffff14),
            border_strong: ca(0xffffff26),
            hover: ca(0xffffff0f),
            hover_strong: ca(0xffffff1a),
            accent: c(0xf2f2f4),
            accent_strong: c(0xffffff),
            accent_soft: ca(0xffffff17),
            row_hover: ca(0xffffff0a),
            row_selected: ca(0xffffff14),
            good: c(0xb8b8c0),
            danger: c(0xff6f76),
            danger_soft: ca(0xff6f7621),
            zebra: ca(0xffffff07),
            switch_bg: ca(0xffffff29),
            switch_on: c(0x6a6a76),
            primary_fg: c(0x17171a),
            preview_bg: c(0x141416),
        }
    } else {
        Tokens {
            bg: c(0xf5f5f7),
            sidebar: c(0xfafafa),
            panel: c(0xffffff),
            panel_soft: c(0xf6f6f8),
            input_bg: c(0xffffff),
            text: c(0x17171a),
            text2: c(0x5c5c64),
            text3: c(0x93939c),
            border: ca(0x00000014),
            border_strong: ca(0x00000026),
            hover: ca(0x0000000d),
            hover_strong: ca(0x00000017),
            accent: c(0x1e1e22),
            accent_strong: c(0x111114),
            accent_soft: ca(0x0000000e),
            row_hover: ca(0x00000009),
            row_selected: ca(0x0000000f),
            good: c(0x4a4a52),
            danger: c(0xd9454c),
            danger_soft: ca(0xd9454c1a),
            zebra: ca(0x00000007),
            switch_bg: ca(0x5a5a6447),
            switch_on: c(0x2e2e35),
            primary_fg: c(0xffffff),
            preview_bg: c(0xf7f7f8),
        }
    }
}

fn tracker() -> ProgressTracker {
    ProgressTracker::new("gpui".into(), "gpui", Arc::new(AtomicBool::new(false)), |_| {})
}

fn fmt_bytes(n: u64) -> String {
    if n < 1024 {
        return format!("{} B", n);
    }
    let units = ["KB", "MB", "GB", "TB"];
    let mut v = n as f64 / 1024.0;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    format!("{:.2} {}", v, units[i])
}

fn fmt_ratio(r: f64) -> String {
    if r <= 0.0 || !r.is_finite() {
        "—".into()
    } else {
        format!("{:.0}%", r * 100.0)
    }
}

fn fmt_date(ms: Option<i64>) -> String {
    let Some(ms) = ms else { return "—".into() };
    let tm = util::local_tm(ms);
    format!(
        "{:04}/{:02}/{:02} {:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min
    )
}

fn archive_display_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Settings,
    Archive,
}

#[derive(Clone)]
enum ModalAction {
    None,
    Delete(String),
}

#[derive(Clone)]
struct Notice {
    title: String,
    body: String,
    confirm_label: Option<String>,
    action: ModalAction,
    wide: bool,
}

#[derive(Clone)]
enum PasswordAction {
    Open { path: String },
    Extract {
        listing: ArchiveListing,
        dest: String,
        selected: Vec<String>,
        policy: String,
        open_after: bool,
    },
    Test,
    Preview,
    Delete { entry: String },
}

#[derive(Clone)]
struct PasswordPrompt {
    title: String,
    body: String,
    error: Option<String>,
    action: PasswordAction,
}

fn is_password_error(e: &error::AppError) -> bool {
    e.code == "NEED_PASSWORD" || e.code == "BAD_PASSWORD"
}

struct TreeRow {
    path: String,
    name: String,
    depth: usize,
    has_children: bool,
    is_root: bool,
}

#[derive(Clone)]
struct DragEntry {
    archive: String,
    entry: String,
    name: String,
    password: Option<String>,
}

fn prepare_drag_payload(value: &DragEntry) -> Option<ExternalDragPayload> {
    let base = std::env::temp_dir().join("qzip-gpui-drag");
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    let dir = base.join(format!("{}-{}", std::process::id(), nanos));
    std::fs::create_dir_all(&dir).ok()?;
    let dest = dir.join(&value.name);
    if reader::extract_entry_to_path(
        &value.archive,
        &value.entry,
        value.password.as_deref(),
        &dest,
    )
    .is_err()
    {
        let _ = std::fs::remove_dir_all(&dir);
        return None;
    }
    let is_dir = dest.is_dir();
    Some(ExternalDragPayload::Files(FileDragPaths::new([(dest, is_dir)])))
}

struct QzipApp {
    mode: Mode,
    archive: Option<ArchiveListing>,
    current_dir: String,
    selection: Option<String>,
    status: String,
    notice: Option<Notice>,
    prefs: Prefs,
    search_input: Entity<InputState>,
    search_query: String,
    password_input: Entity<InputState>,
    password: Option<String>,
    password_prompt: Option<PasswordPrompt>,
    tree_expanded: HashSet<String>,
    starred: bool,
    busy: bool,
}

impl QzipApp {
    fn new_settings(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new(Mode::Settings, None, window, cx)
    }

    fn new_archive(
        path: String,
        auto_extract: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut app = Self::new(Mode::Archive, Some(path), window, cx);
        if auto_extract && app.archive.is_some() {
            app.extract(false, cx);
        }
        app
    }

    fn new_compressing(
        req: CompressRequest,
        dest: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut app = Self::new(Mode::Archive, None, window, cx);
        let dest_for_task = dest.clone();
        app.busy = true;
        app.status = "正在压缩…".into();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { writer::compress_archive(&req, &tracker()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match res {
                    Ok(sum) => {
                        this.load_archive_sync(&dest_for_task);
                        this.status = format!(
                            "压缩完成 · {} 个文件 · {} → {} · {} 线程",
                            sum.files,
                            fmt_bytes(sum.input_bytes),
                            fmt_bytes(sum.output_bytes),
                            sum.threads
                        );
                        this.notice = Some(Notice {
                            title: "压缩完成".into(),
                            body: format!(
                                "已压缩 {} 个文件\n{} → {}（{} 线程）\n{}",
                                sum.files,
                                fmt_bytes(sum.input_bytes),
                                fmt_bytes(sum.output_bytes),
                                sum.threads,
                                dest_for_task
                            ),
                            confirm_label: None,
                            action: ModalAction::None,
                            wide: false,
                        });
                    }
                    Err(e) => {
                        this.notice = Some(Notice {
                            title: "压缩失败".into(),
                            body: e.message,
                            confirm_label: None,
                            action: ModalAction::None,
                            wide: false,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
        app
    }

    fn new(mode: Mode, path: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("搜索当前文件夹"));
        let input_for_sub = search_input.clone();
        cx.subscribe(&search_input, move |this: &mut Self, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.search_query = input_for_sub.read(cx).value().to_string();
                cx.notify();
            }
        })
        .detach();
        let password_input = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("输入密码")
        });
        cx.subscribe(&password_input, move |this: &mut Self, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.submit_password(cx);
            }
        })
        .detach();
        let mut app = Self {
            mode,
            archive: None,
            current_dir: String::new(),
            selection: None,
            status: String::new(),
            notice: None,
            prefs: Prefs::default(),
            search_input,
            search_query: String::new(),
            password_input,
            password: None,
            password_prompt: None,
            tree_expanded: HashSet::from([String::new()]),
            starred: false,
            busy: false,
        };
        if let Some(p) = path {
            app.load_archive_sync(&p);
        }
        app
    }

    fn is_dark(&self, window: &Window) -> bool {
        match self.prefs.theme.as_str() {
            "dark" => true,
            "light" => false,
            _ => matches!(
                window.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        }
    }

    fn show_password_prompt(
        &mut self,
        title: &str,
        body: String,
        is_bad: bool,
        action: PasswordAction,
    ) {
        self.password = None;
        self.password_prompt = Some(PasswordPrompt {
            title: title.to_string(),
            body,
            error: if is_bad {
                Some("密码不正确，请重试".into())
            } else {
                None
            },
            action,
        });
    }

    fn submit_password(&mut self, cx: &mut Context<Self>) {
        let Some(prompt) = self.password_prompt.take() else {
            return;
        };
        let value = self.password_input.read(cx).value().to_string();
        if value.is_empty() {
            self.password_prompt = Some(PasswordPrompt {
                error: Some("请输入密码".into()),
                ..prompt
            });
            cx.notify();
            return;
        }
        self.password = Some(value);
        self.notice = None;
        match prompt.action {
            PasswordAction::Open { path } => self.load_archive_async(&path, cx),
            PasswordAction::Extract {
                listing,
                dest,
                selected,
                policy,
                open_after,
            } => self.start_extract(listing, dest, selected, policy, open_after, cx),
            PasswordAction::Test => self.test_archive(cx),
            PasswordAction::Preview => self.preview_selected(cx),
            PasswordAction::Delete { entry } => self.delete_path(&entry, cx),
        }
        cx.notify();
    }

    fn load_archive_sync(&mut self, path: &str) {
        match reader::list_archive(path, self.password.as_deref()) {
            Ok(listing) => {
                self.password_prompt = None;
                self.apply_listing(listing);
            }
            Err(e) if is_password_error(&e) => {
                self.archive = None;
                let is_bad = e.code == "BAD_PASSWORD";
                self.show_password_prompt(
                    "需要密码",
                    format!(
                        "「{}」已加密，请输入密码以继续。",
                        archive_display_name(path)
                    ),
                    is_bad,
                    PasswordAction::Open {
                        path: path.to_string(),
                    },
                );
            }
            Err(e) => {
                self.archive = None;
                self.notice = Some(Notice {
                    title: "无法打开压缩包".into(),
                    body: e.message,
                    confirm_label: None,
                    action: ModalAction::None,
                    wide: false,
                });
            }
        }
    }

    fn apply_listing(&mut self, listing: ArchiveListing) {
        let summary = format!(
            "{} · {} 个文件，{} 个文件夹 · {}",
            listing.format_label,
            listing.total_files,
            listing.total_dirs,
            fmt_bytes(listing.total_compressed)
        );
        self.status = listing.comment.clone().unwrap_or(summary);
        self.archive = Some(listing);
        self.current_dir.clear();
        self.selection = None;
        self.search_query.clear();
        self.tree_expanded.clear();
        self.tree_expanded.insert(String::new());
        self.busy = false;
    }

    fn load_archive_async(&mut self, path: &str, cx: &mut Context<Self>) {
        let path = path.to_string();
        let pw = self.password.clone();
        self.busy = true;
        self.status = "正在读取压缩包…".into();
        cx.spawn(async move |this, cx| {
            let p = path.clone();
            let pw2 = pw.clone();
            let res = cx
                .background_executor()
                .spawn(async move { reader::list_archive(&p, pw2.as_deref()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match res {
                    Ok(listing) => {
                        this.password_prompt = None;
                        this.apply_listing(listing);
                    }
                    Err(e) if is_password_error(&e) => {
                        let is_bad = e.code == "BAD_PASSWORD";
                        this.show_password_prompt(
                            "需要密码",
                            format!(
                                "「{}」已加密，请输入密码以继续。",
                                archive_display_name(&path)
                            ),
                            is_bad,
                            PasswordAction::Open { path: path.clone() },
                        );
                    }
                    Err(e) => {
                        this.notice = Some(Notice {
                            title: "无法打开压缩包".into(),
                            body: e.message,
                            confirm_label: None,
                            action: ModalAction::None,
                            wide: false,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_archive_dialog(&mut self, cx: &mut Context<Self>) {
        let mode = self.mode;
        cx.spawn(async move |this, cx| {
            let picked = rfd::AsyncFileDialog::new()
                .add_filter(
                    "压缩包",
                    &[
                        "zip", "zipx", "jar", "7z", "rar", "tar", "gz", "tgz", "bz2", "tbz2",
                        "xz", "txz", "zst", "tzst", "001",
                    ],
                )
                .pick_file()
                .await;
            let Some(handle) = picked else { return };
            let path = handle.path().to_string_lossy().to_string();
            let _ = this.update(cx, |this, cx| {
                if mode == Mode::Settings {
                    open_archive_window(path.clone(), false, cx);
                } else {
                    this.password = None;
                    this.load_archive_async(&path, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_archive_dialog_for_archive(&mut self, cx: &mut Context<Self>) {
        self.open_archive_dialog(cx);
    }

    fn selected_or_all(&self) -> Vec<String> {
        let Some(l) = &self.archive else { return vec![] };
        if let Some(sel) = &self.selection {
            return l
                .entries
                .iter()
                .filter(|e| {
                    !e.is_dir
                        && (e.path == *sel || e.path.starts_with(&format!("{}/", sel)))
                })
                .map(|e| e.path.clone())
                .collect();
        }
        vec![]
    }

    fn extract(&mut self, custom_dest: bool, cx: &mut Context<Self>) {
        let Some(listing) = self.archive.clone() else { return };
        let selected = if self.selection.is_some() {
            self.selected_or_all()
        } else {
            vec![]
        };
        let parent = Path::new(&listing.path)
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        let policy = self.prefs.default_policy.clone();
        let open_after = self.prefs.open_after_extract;
        if custom_dest {
            cx.spawn(async move |this, cx| {
                let picked = rfd::AsyncFileDialog::new()
                    .set_directory(&parent)
                    .pick_folder()
                    .await;
                let Some(folder) = picked else { return };
                let dest = folder.path().to_string_lossy().to_string();
                let _ = this.update(cx, |this, cx| {
                    this.start_extract(listing, dest, selected, policy, open_after, cx);
                    cx.notify();
                });
            })
            .detach();
        } else {
            let base = formats::strip_extension(&listing.name);
            let top: Vec<_> = listing
                .entries
                .iter()
                .filter(|e| e.parent.is_empty())
                .collect();
            let dest = if self.selection.is_none()
                && top.len() == 1
                && (top[0].is_dir || listing.total_files == 1)
            {
                parent.to_string_lossy().to_string()
            } else {
                parent.join(&base).to_string_lossy().to_string()
            };
            self.start_extract(listing, dest, selected, policy, open_after, cx);
        }
    }

    fn start_extract(
        &mut self,
        listing: ArchiveListing,
        dest: String,
        selected: Vec<String>,
        policy: String,
        open_after: bool,
        cx: &mut Context<Self>,
    ) {
        let pw = self.password.clone();
        let listing_name = listing.name.clone();
        let retry = PasswordAction::Extract {
            listing: listing.clone(),
            dest: dest.clone(),
            selected: selected.clone(),
            policy: policy.clone(),
            open_after,
        };
        self.busy = true;
        self.status = "正在解压…".into();
        cx.spawn(async move |this, cx| {
            let dest_for_task = dest.clone();
            let path = listing.path.clone();
            let res = cx
                .background_executor()
                .spawn(async move {
                    let req = ExtractRequest {
                        path,
                        dest: dest_for_task,
                        selected,
                        password: pw,
                        policy: Some(policy),
                    };
                    reader::extract_archive(&req, &tracker())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match res {
                    Ok(sum) => {
                        this.status = format!(
                            "解压完成 · {} 个文件 · {} · {} 线程",
                            sum.files,
                            fmt_bytes(sum.bytes),
                            sum.threads
                        );
                        if open_after {
                            let _ = Command::new("open").arg(&dest).spawn();
                        }
                        this.notice = Some(Notice {
                            title: "解压完成".into(),
                            body: format!(
                                "已解压 {} 个文件（{}，{} 线程）\n{}",
                                sum.files,
                                fmt_bytes(sum.bytes),
                                sum.threads,
                                dest
                            ),
                            confirm_label: None,
                            action: ModalAction::None,
                            wide: false,
                        });
                    }
                    Err(e) if is_password_error(&e) => {
                        let is_bad = e.code == "BAD_PASSWORD";
                        this.show_password_prompt(
                            "需要密码",
                            format!("「{}」已加密，请输入密码以继续。", listing_name),
                            is_bad,
                            retry.clone(),
                        );
                    }
                    Err(e) => {
                        this.notice = Some(Notice {
                            title: "解压失败".into(),
                            body: e.message,
                            confirm_label: None,
                            action: ModalAction::None,
                            wide: false,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn create_archive(&mut self, format_key: &'static str, cx: &mut Context<Self>) {
        let level = self.prefs.default_level;
        cx.spawn(async move |this, cx| {
            let picked = rfd::AsyncFileDialog::new().pick_files().await;
            let Some(files) = picked else { return };
            let paths: Vec<PathBuf> = files.into_iter().map(|f| f.path().to_path_buf()).collect();
            if paths.is_empty() {
                return;
            }
            let _ = this.update(cx, |this, cx| {
                let first = &paths[0];
                let parent = first
                    .parent()
                    .map(|p| p.to_path_buf())
                    .unwrap_or_else(|| PathBuf::from("."));
                let raw_name = first
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "archive".into());
                let stem = if first.is_dir() {
                    raw_name
                } else {
                    formats::strip_extension(&raw_name)
                };
                let ext = Format::from_key(format_key)
                    .map(|f| f.default_extension())
                    .unwrap_or("zip");
                let dest = parent.join(format!("{}.{}", stem, ext)).to_string_lossy().to_string();
                let req = CompressRequest {
                    sources: paths
                        .iter()
                        .map(|p| p.to_string_lossy().to_string())
                        .collect(),
                    dest: dest.clone(),
                    format: format_key.to_string(),
                    level,
                    method: if format_key == "zip" {
                        Some("deflate".into())
                    } else {
                        None
                    },
                    password: None,
                    encrypt_names: false,
                    split_size: None,
                    comment: None,
                };
                this.run_compress(req, dest, cx);
            });
        })
        .detach();
    }

    fn run_compress(&mut self, req: CompressRequest, dest: String, cx: &mut Context<Self>) {
        self.busy = true;
        self.status = "正在压缩…".into();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { writer::compress_archive(&req, &tracker()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match res {
                    Ok(sum) => {
                        this.status = format!(
                            "压缩完成 · {} 个文件 · {} → {} · {} 线程",
                            sum.files,
                            fmt_bytes(sum.input_bytes),
                            fmt_bytes(sum.output_bytes),
                            sum.threads
                        );
                        this.notice = Some(Notice {
                            title: "压缩完成".into(),
                            body: format!(
                                "已压缩 {} 个文件\n{} → {}（{} 线程）\n{}",
                                sum.files,
                                fmt_bytes(sum.input_bytes),
                                fmt_bytes(sum.output_bytes),
                                sum.threads,
                                dest
                            ),
                            confirm_label: None,
                            action: ModalAction::None,
                            wide: false,
                        });
                    }
                    Err(e) => {
                        this.notice = Some(Notice {
                            title: "压缩失败".into(),
                            body: e.message,
                            confirm_label: None,
                            action: ModalAction::None,
                            wide: false,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn add_files(&mut self, cx: &mut Context<Self>) {
        let Some(listing) = self.archive.clone() else { return };
        if listing.format != "zip" {
            self.notice = Some(Notice {
                title: "无法添加".into(),
                body: "当前仅支持向 ZIP 压缩包直接添加文件；其他格式请新建压缩包。".into(),
                confirm_label: None,
                action: ModalAction::None,
                wide: false,
            });
            return;
        }
        let level = self.prefs.default_level;
        cx.spawn(async move |this, cx| {
            let picked = rfd::AsyncFileDialog::new().pick_files().await;
            let Some(files) = picked else { return };
            let sources: Vec<String> = files
                .into_iter()
                .map(|f| f.path().to_string_lossy().to_string())
                .collect();
            if sources.is_empty() {
                return;
            }
            let _ = this.update(cx, |this, cx| {
                let path = listing.path.clone();
                let pw = this.password.clone();
                this.busy = true;
                this.status = "正在添加文件…".into();
                cx.notify();
                cx.spawn(async move |this, cx| {
                    let archive = path.clone();
                    let res = cx
                        .background_executor()
                        .spawn(async move {
                            let req = AddRequest {
                                archive,
                                sources,
                                password: pw,
                                level,
                                method: Some("deflate".into()),
                            };
                            writer::add_to_archive(&req, &tracker())
                        })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        this.busy = false;
                        match res {
                            Ok(sum) => {
                                this.status = format!(
                                    "已添加 {} 个文件 · {}",
                                    sum.added_files,
                                    fmt_bytes(sum.added_bytes)
                                );
                                this.load_archive_async(&path, cx);
                            }
                            Err(e) => {
                                this.notice = Some(Notice {
                                    title: "添加失败".into(),
                                    body: e.message,
                                    confirm_label: None,
                                    action: ModalAction::None,
                                    wide: false,
                                });
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            });
        })
        .detach();
    }

    fn test_archive(&mut self, cx: &mut Context<Self>) {
        let Some(listing) = self.archive.clone() else { return };
        let pw = self.password.clone();
        let listing_name = listing.name.clone();
        self.busy = true;
        self.status = "正在测试压缩包…".into();
        cx.spawn(async move |this, cx| {
            let path = listing.path.clone();
            let res = cx
                .background_executor()
                .spawn(async move {
                    let req = ArchiveRequest {
                        path,
                        password: pw,
                    };
                    reader::test_archive(&req, &tracker())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match res {
                    Ok(sum) => {
                        this.status = format!(
                            "测试通过 · {} 个文件 · {}",
                            sum.files,
                            fmt_bytes(sum.bytes)
                        );
                        this.notice = Some(Notice {
                            title: "测试通过".into(),
                            body: format!(
                                "压缩包完整，未发现错误。\n校验 {} 个文件，共 {}",
                                sum.files,
                                fmt_bytes(sum.bytes)
                            ),
                            confirm_label: None,
                            action: ModalAction::None,
                            wide: false,
                        });
                    }
                    Err(e) if is_password_error(&e) => {
                        let is_bad = e.code == "BAD_PASSWORD";
                        this.show_password_prompt(
                            "需要密码",
                            format!("「{}」已加密，请输入密码以继续。", listing_name),
                            is_bad,
                            PasswordAction::Test,
                        );
                    }
                    Err(e) => {
                        this.status = "测试失败".into();
                        this.notice = Some(Notice {
                            title: "测试失败".into(),
                            body: e.message,
                            confirm_label: None,
                            action: ModalAction::None,
                            wide: false,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn preview_selected(&mut self, cx: &mut Context<Self>) {
        let Some(listing) = self.archive.clone() else { return };
        let Some(sel) = self.selection.clone() else {
            self.notice = Some(Notice {
                title: "未选择文件".into(),
                body: "请先点击选中要预览的文件。".into(),
                confirm_label: None,
                action: ModalAction::None,
                wide: false,
            });
            return;
        };
        let Some(entry_name) = listing
            .entries
            .iter()
            .find(|e| e.path == sel)
            .map(|e| (e.name.clone(), e.is_dir))
        else {
            return;
        };
        let (name, is_dir) = entry_name;
        if is_dir {
            self.notice = Some(Notice {
                title: "无法预览".into(),
                body: "选中的是文件夹，请选择具体文件。".into(),
                confirm_label: None,
                action: ModalAction::None,
                wide: false,
            });
            return;
        }
        self.busy = true;
        self.status = "正在读取预览…".into();
        let pw = self.password.clone();
        let listing_name = listing.name.clone();
        cx.spawn(async move |this, cx| {
            let req = PreviewRequest {
                path: listing.path.clone(),
                entry: sel.clone(),
                password: pw,
            };
            let res = cx
                .background_executor()
                .spawn(async move { reader::preview_entry(&req) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match res {
                    Ok(preview) => {
                        this.status = format!("预览 · {} · {}", preview.name, fmt_bytes(preview.size));
                        let body = if let Some(content) = preview.content {
                            let mut text: String = content.chars().take(24000).collect();
                            if preview.truncated {
                                text.push_str("\n\n（文件过大，仅显示前 256 KB）");
                            }
                            text
                        } else {
                            preview
                                .message
                                .unwrap_or_else(|| "该文件类型暂不支持文本预览。".into())
                        };
                        this.notice = Some(Notice {
                            title: format!("预览 · {}", preview.name),
                            body,
                            confirm_label: None,
                            action: ModalAction::None,
                            wide: true,
                        });
                    }
                    Err(e) if is_password_error(&e) => {
                        let is_bad = e.code == "BAD_PASSWORD";
                        this.show_password_prompt(
                            "需要密码",
                            format!("「{}」已加密，请输入密码以继续。", listing_name),
                            is_bad,
                            PasswordAction::Preview,
                        );
                    }
                    Err(e) => {
                        this.notice = Some(Notice {
                            title: format!("无法预览 {}", name),
                            body: e.message,
                            confirm_label: None,
                            action: ModalAction::None,
                            wide: false,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn prompt_delete_selected(&mut self) {
        let Some(listing) = self.archive.clone() else { return };
        let Some(sel) = self.selection.clone() else {
            self.notice = Some(Notice {
                title: "未选择条目".into(),
                body: "请先点击选中要删除的文件或文件夹。".into(),
                confirm_label: None,
                action: ModalAction::None,
                wide: false,
            });
            return;
        };
        let name = listing
            .entries
            .iter()
            .find(|e| e.path == sel)
            .map(|e| e.name.clone())
            .unwrap_or_else(|| sel.clone());
        self.notice = Some(Notice {
            title: "删除条目".into(),
            body: format!(
                "确定要从压缩包「{}」中删除「{}」吗？\n此操作不可恢复。",
                listing.name, name
            ),
            confirm_label: Some("删除".into()),
            action: ModalAction::Delete(sel),
            wide: false,
        });
    }

    fn delete_path(&mut self, entry: &str, cx: &mut Context<Self>) {
        let Some(listing) = self.archive.clone() else { return };
        let path = listing.path.clone();
        let entry = entry.to_string();
        let pw = self.password.clone();
        let listing_name = listing.name.clone();
        self.busy = true;
        self.status = "正在删除条目…".into();
        cx.spawn(async move |this, cx| {
            let archive = path.clone();
            let pw2 = pw.clone();
            let entry_for_req = entry.clone();
            let res = cx
                .background_executor()
                .spawn(async move {
                    let req = DeleteRequest {
                        path: archive,
                        entries: vec![entry_for_req],
                        password: pw2,
                    };
                    reader::delete_entries(&req)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match res {
                    Ok(()) => {
                        this.selection = None;
                        this.load_archive_async(&path, cx);
                    }
                    Err(e) if is_password_error(&e) => {
                        let is_bad = e.code == "BAD_PASSWORD";
                        this.show_password_prompt(
                            "需要密码",
                            format!("「{}」已加密，请输入密码以继续。", listing_name),
                            is_bad,
                            PasswordAction::Delete {
                                entry: entry.clone(),
                            },
                        );
                    }
                    Err(e) => {
                        this.notice = Some(Notice {
                            title: "删除失败".into(),
                            body: e.message,
                            confirm_label: None,
                            action: ModalAction::None,
                            wide: false,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn info(&mut self) {
        let Some(l) = &self.archive else { return };
        let saved = ((1.0 - l.ratio) * 100.0).round() as i64;
        self.notice = Some(Notice {
            title: "压缩包信息".into(),
            body: format!(
                "名称：{}\n路径：{}\n格式：{}   加密：{}   分卷：{}\n文件：{} 个   文件夹：{} 个\n解压后：{}   压缩后：{}   压缩比：{}（节省 {}%）\n算法：{}\n注释：{}",
                l.name,
                l.path,
                l.format_label,
                if l.encrypted { "是" } else { "否" },
                if l.is_split {
                    format!("{} 卷", l.volumes.len())
                } else {
                    "否".into()
                },
                l.total_files,
                l.total_dirs,
                fmt_bytes(l.total_size),
                fmt_bytes(l.total_compressed),
                fmt_ratio(l.ratio),
                saved,
                if l.methods.is_empty() {
                    "—".into()
                } else {
                    l.methods.join(" / ")
                },
                l.comment.clone().unwrap_or_else(|| "无".into())
            ),
            confirm_label: None,
            action: ModalAction::None,
            wide: false,
        });
    }

    fn reveal_in_finder(&mut self) {
        let Some(l) = &self.archive else { return };
        let _ = Command::new("open").arg("-R").arg(&l.path).spawn();
    }

    fn register_file_association(&mut self) {
        let lsregister = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";
        let app_bundle = std::env::current_exe()
            .ok()
            .and_then(|p| {
                // .../qzip-gpui.app/Contents/MacOS/qzip-gpui -> .../qzip-gpui.app
                p.parent()
                    .and_then(|p| p.parent())
                    .and_then(|p| p.parent())
                    .map(|p| p.to_path_buf())
            });
        if let Some(bundle) = app_bundle {
            let status = Command::new(lsregister).arg("-f").arg(bundle).status();
            self.notice = Some(Notice {
                title: "文件关联".into(),
                body: if status.map(|s| s.success()).unwrap_or(false) {
                    "已刷新系统文件关联登记。\n现在可以在访达中通过「打开方式 → 轻zip」打开压缩包。".into()
                } else {
                    "无法调用系统 lsregister，请手动将轻zip 拖入「应用程序」文件夹后启动一次。".into()
                },
                confirm_label: None,
                action: ModalAction::None,
                wide: false,
            });
        }
    }

    fn finder_extension(&mut self) {
        let app_bundle = std::env::current_exe()
            .ok()
            .and_then(|p| {
                p.parent()
                    .and_then(|p| p.parent())
                    .and_then(|p| p.parent())
                    .map(|p| p.to_path_buf())
            });
        let mut ok = false;
        if let Some(bundle) = app_bundle {
            let appex = bundle.join("Contents/PlugIns/QZipFinderSync.appex");
            if appex.exists() {
                let add_ok = Command::new("/usr/bin/pluginkit")
                    .arg("-a")
                    .arg(&appex)
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                let use_ok = Command::new("/usr/bin/pluginkit")
                    .args(["-e", "use", "-i", "com.phanthy.qzip.FinderSync"])
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                ok = add_ok && use_ok;
            }
        }
        self.notice = Some(Notice {
            title: "访达右键菜单".into(),
            body: if ok {
                "已启用访达右键扩展。\n若菜单未立即出现，请在 系统设置 → 通用 → 登录项与扩展 → 访达扩展 中确认已开启「轻zip 访达扩展」。".into()
            } else {
                "未找到内置的访达右键扩展。\n请将 qzip-gpui.app 放入「应用程序」文件夹后重试。".into()
            },
            confirm_label: None,
            action: ModalAction::None,
            wide: false,
        });
    }

    fn tree_rows(&self) -> Vec<TreeRow> {
        let Some(l) = &self.archive else { return vec![] };
        let mut children: HashMap<String, Vec<(String, String)>> = HashMap::new();
        let mut seen: HashSet<String> = HashSet::new();
        for e in &l.entries {
            if !self.prefs.show_hidden_files {
                let hidden = e.path.split('/').any(|part| part.starts_with('.'));
                if hidden {
                    continue;
                }
            }
            let mut p = if e.is_dir {
                e.path.clone()
            } else {
                e.parent.clone()
            };
            while !p.is_empty() {
                if seen.insert(p.clone()) {
                    let parent = util::parent_of(&p);
                    let name = util::name_of(&p);
                    children.entry(parent).or_default().push((name, p.clone()));
                }
                p = util::parent_of(&p);
            }
        }
        for list in children.values_mut() {
            list.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
        }
        let mut rows = Vec::new();
        fn walk(
            path: &str,
            name: &str,
            depth: usize,
            children: &HashMap<String, Vec<(String, String)>>,
            expanded: &HashSet<String>,
            rows: &mut Vec<TreeRow>,
        ) {
            let kids = children.get(path);
            let has_children = kids.map(|v| !v.is_empty()).unwrap_or(false);
            rows.push(TreeRow {
                path: path.to_string(),
                name: name.to_string(),
                depth,
                has_children,
                is_root: path.is_empty(),
            });
            if expanded.contains(path) {
                if let Some(list) = kids {
                    for (n, p) in list {
                        walk(p, n, depth + 1, children, expanded, rows);
                    }
                }
            }
        }
        walk(
            "",
            &l.name,
            0,
            &children,
            &self.tree_expanded,
            &mut rows,
        );
        rows
    }

    fn is_dir_path(&self, path: &str) -> bool {
        let Some(l) = &self.archive else { return false };
        l.entries.iter().any(|e| e.is_dir && e.path == path)
            || l.entries.iter().any(|e| {
                !e.is_dir
                    && (e.parent == path || e.parent.starts_with(&format!("{}/", path)))
            })
    }

    fn navigate_to(&mut self, path: String) {
        self.current_dir = path;
        self.selection = None;
        self.busy = false;
        let mut p = self.current_dir.clone();
        while !p.is_empty() {
            self.tree_expanded.insert(p.clone());
            p = util::parent_of(&p);
        }
    }

    fn render_toolbar(&self, t: &Tokens, cx: &mut Context<Self>) -> Div {
        let mut tools = div().flex().items_center().gap(px(1.)).flex_1().min_w(px(0.));
        tools = tools
            .child(tool_button(
                t,
                "tb-open",
                "folderOpen",
                0xf2a93b,
                "打开",
                cx.listener(|this: &mut Self, _, _, cx| {
                    this.open_archive_dialog_for_archive(cx);
                    cx.notify();
                }),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(tool_button(
                        t,
                        "tb-extract",
                        "extract",
                        0xf27a3d,
                        "解压",
                        cx.listener(|this: &mut Self, _, _, cx| {
                            this.extract(false, cx);
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .id("tb-extract-caret")
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(22.))
                            .h(px(62.))
                            .rounded(px(8.))
                            .cursor_pointer()
                            .hover(|s| s.bg(t.hover))
                            .child(icons::icon("caretDown", 15., t.text3))
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.extract(true, cx);
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .w(px(1.))
                    .h(px(42.))
                    .mx(px(7.))
                    .bg(t.border_strong),
            )
            .child(tool_button(
                t,
                "tb-new",
                "archive",
                0x7c5cff,
                "新建",
                cx.listener(|this: &mut Self, _, _, cx| {
                    this.create_archive("zip", cx);
                    cx.notify();
                }),
            ))
            .child(tool_button(
                t,
                "tb-add",
                "add",
                0x3b9bff,
                "添加",
                cx.listener(|this: &mut Self, _, _, cx| {
                    this.add_files(cx);
                    cx.notify();
                }),
            ))
            .child(tool_button(
                t,
                "tb-delete",
                "trash",
                0xf05d5e,
                "删除",
                cx.listener(|this: &mut Self, _, _, cx| {
                    this.prompt_delete_selected();
                    cx.notify();
                }),
            ))
            .child(tool_button(
                t,
                "tb-test",
                "shield",
                0x5b6cff,
                "测试",
                cx.listener(|this: &mut Self, _, _, cx| {
                    this.test_archive(cx);
                    cx.notify();
                }),
            ))
            .child(tool_button(
                t,
                "tb-preview",
                "eye",
                0xe0569b,
                "查看",
                cx.listener(|this: &mut Self, _, _, cx| {
                    this.preview_selected(cx);
                    cx.notify();
                }),
            ))
            .child(tool_button(
                t,
                "tb-more",
                "more",
                0x6e6e73,
                "更多",
                cx.listener(|this: &mut Self, _, _, cx| {
                    this.info();
                    cx.notify();
                }),
            ));

        let mut search = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .w(px(178.))
            .h(px(32.))
            .mr(px(6.))
            .px(px(10.))
            .rounded(px(9.))
            .bg(t.panel_soft)
            .border_1()
            .border_color(t.border)
            .child(icons::icon("search", 15., t.text3))
            .child(
                Input::new(&self.search_input)
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .flex_1()
                    .min_w(px(0.))
                    .h(px(24.))
                    .text_size(px(12.5))
                    .text_color(t.text),
            );
        if !self.search_query.is_empty() {
            search = search.child(
                div()
                    .id("search-clear")
                    .size(px(18.))
                    .rounded(px(5.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .child(icons::icon("close", 12., t.text3))
                    .on_click(cx.listener(|this: &mut Self, _, window, cx| {
                        this.search_query.clear();
                        let input = this.search_input.clone();
                        input.update(cx, |state, cx| state.set_value("", window, cx));
                        cx.notify();
                    })),
            );
        }

        let right = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(search)
            .child(tool_button(
                t,
                "tb-reveal",
                "folderOpen",
                0xf2a93b,
                "访达",
                cx.listener(|this: &mut Self, _, _, cx| {
                    this.reveal_in_finder();
                    cx.notify();
                }),
            ))
            .child(tool_button(
                t,
                "tb-close",
                "close",
                0x6e6e73,
                "关闭",
                cx.listener(|_this: &mut Self, _, window, _cx| {
                    window.remove_window();
                }),
            ));

        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .h(px(78.))
            .px(px(12.))
            .bg(t.panel)
            .border_b_1()
            .border_color(t.border)
            .child(tools)
            .child(right)
    }

    fn render_tree(&self, t: &Tokens, cx: &mut Context<Self>) -> Div {
        let rows = self.tree_rows();
        let mut tree = div()
            .id("tree-scroll")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .px(px(6.))
            .pt(px(7.))
            .pb(px(14.));
        for (idx, row) in rows.into_iter().enumerate() {
            let active = row.path == self.current_dir;
            let expanded = self.tree_expanded.contains(&row.path);
            let path_for_caret = row.path.clone();
            let path_for_row = row.path.clone();
            let has_children = row.has_children;
            let caret: AnyElement = if has_children {
                div()
                    .id(("tree-caret", idx))
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(20.))
                    .h(px(24.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover_strong))
                    .child(icons::icon(
                        if expanded { "chevronDown" } else { "chevronRight" },
                        13.,
                        t.text3,
                    ))
                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                        if !this.tree_expanded.remove(&path_for_caret) {
                            this.tree_expanded.insert(path_for_caret.clone());
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(20.))
                    .h(px(24.))
                    .into_any_element()
            };
            let (ico, ico_color) = if row.is_root {
                ("archive", c(0x7c5cff))
            } else {
                ("folder", c(0x3b9bff))
            };
            let text_color = if active { t.accent_strong } else { t.text2 };
            let tree_row = div()
                .id(("tree-row", idx))
                .flex()
                .items_center()
                .gap(px(4.))
                .h(px(32.))
                .pl(px(4. + row.depth as f32 * 14.))
                .pr(px(8.))
                .rounded(px(8.))
                .cursor_pointer()
                .when(active, |d| d.bg(t.accent_soft))
                .hover(|s| s.bg(if active { t.accent_soft } else { t.hover }))
                .text_color(text_color)
                .text_size(px(12.8))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .child(caret)
                .child(icons::icon(ico, 16., ico_color))
                .child(div().flex_1().min_w(px(0.)).truncate().child(row.name))
                .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                    if this.is_dir_path(&path_for_row) || path_for_row.is_empty() {
                        this.navigate_to(path_for_row.clone());
                    } else {
                        this.current_dir = path_for_row.clone();
                        this.selection = None;
                    }
                    cx.notify();
                }));
            tree = tree.child(tree_row);
        }

        div()
            .flex()
            .flex_col()
            .w(px(230.))
            .flex_none()
            .min_h(px(0.))
            .bg(t.panel_soft)
            .border_r_1()
            .border_color(t.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(35.))
                    .pl(px(15.))
                    .pr(px(8.))
                    .border_b_1()
                    .border_color(t.border)
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.text3)
                    .child("目录")
                    .child(
                        div()
                            .size(px(24.))
                            .rounded(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon("layers", 14., t.text3)),
                    ),
            )
            .child(tree)
    }

    fn render_crumbs(&self, t: &Tokens, listing: &ArchiveListing, cx: &mut Context<Self>) -> Div {
        let mut crumbs = div()
            .flex()
            .items_center()
            .gap(px(1.))
            .flex_1()
            .min_w(px(0.))
            .overflow_hidden();
        let root_active = self.current_dir.is_empty();
        crumbs = crumbs.child(
            div()
                .id("crumb-root")
                .flex()
                .items_center()
                .gap(px(5.))
                .h(px(25.))
                .px(px(7.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.text)
                .hover(|s| s.bg(t.hover))
                .child(icons::icon("archive", 15., c(0x7c5cff)))
                .child(div().max_w(px(190.)).truncate().child(listing.name.clone()))
                .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                    this.navigate_to(String::new());
                    cx.notify();
                })),
        );
        let mut acc = String::new();
        let parts: Vec<String> = if self.current_dir.is_empty() {
            vec![]
        } else {
            self.current_dir.split('/').map(|s| s.to_string()).collect()
        };
        for (i, part) in parts.iter().enumerate() {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(part);
            let path = acc.clone();
            let is_last = i + 1 == parts.len();
            let active = is_last && !root_active;
            crumbs = crumbs.child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(t.text3)
                    .child(icons::icon("chevronRight", 14., t.text3)),
            );
            crumbs = crumbs.child(
                div()
                    .id(("crumb", i))
                    .flex()
                    .items_center()
                    .h(px(25.))
                    .px(px(7.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if active { t.text } else { t.text2 })
                    .hover(|s| s.bg(t.hover).text_color(t.text))
                    .child(div().max_w(px(190.)).truncate().child(part.clone()))
                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                        this.navigate_to(path.clone());
                        cx.notify();
                    })),
            );
        }
        crumbs
    }

    fn render_files(&self, t: &Tokens, cx: &mut Context<Self>) -> Div {
        let Some(listing) = self.archive.clone() else {
            return div();
        };
        let query = self.search_query.trim().to_lowercase();
        let mut entries: Vec<ArchiveEntryInfo> = listing
            .entries
            .iter()
            .filter(|e| e.parent == self.current_dir)
            .filter(|e| {
                let hidden_ok = self.prefs.show_hidden_files || !e.name.starts_with('.');
                let search_ok = query.is_empty() || e.name.to_lowercase().contains(&query);
                hidden_ok && search_ok
            })
            .cloned()
            .collect();
        entries.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });

        let list_head = div()
            .flex()
            .items_center()
            .h(px(34.))
            .px(px(14.))
            .gap(px(8.))
            .bg(t.panel_soft)
            .border_b_1()
            .border_color(t.border)
            .text_size(px(11.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(t.text3)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .flex_1()
                    .min_w(px(170.))
                    .child("名称")
                    .child(icons::icon("chevronUp", 11., t.text3)),
            )
            .child(div().w(px(92.)).flex().justify_end().child("大小"))
            .child(div().w(px(92.)).flex().justify_end().child("压缩后"))
            .child(div().w(px(70.)).flex().justify_end().child("压缩比"))
            .child(div().w(px(140.)).flex().justify_end().child("修改时间"))
            .child(div().w(px(84.)).flex().justify_end().child("算法"));

        let mut body = div()
            .id("file-list")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .px(px(6.))
            .pt(px(2.))
            .pb(px(10.));

        if !self.current_dir.is_empty() {
            let parent = util::parent_of(&self.current_dir);
            body = body.child(
                div()
                    .id("row-parent")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(35.))
                    .px(px(8.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.row_hover))
                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                        this.navigate_to(parent.clone());
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .flex_1()
                            .min_w(px(170.))
                            .child(file_icon_tile("folderOpen", c(0x2f8fe8), ca(0x3a9af021), 26., 16.))
                            .child(
                                div()
                                    .text_size(px(12.8))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text2)
                                    .child(".."),
                            ),
                    )
                    .child(empty_cell(t, 92., "—", true))
                    .child(empty_cell(t, 92., "—", true))
                    .child(empty_cell(t, 70., "—", true))
                    .child(empty_cell(t, 140., "—", true))
                    .child(empty_cell(t, 84., "—", true)),
            );
        }

        if entries.is_empty() {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(10.))
                    .py(px(62.))
                    .text_size(px(13.))
                    .text_color(t.text3)
                    .child(
                        div()
                            .size(px(52.))
                            .rounded(px(16.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(t.panel_soft)
                            .border_1()
                            .border_color(t.border)
                            .child(icons::icon("folderOpen", 26., t.text3)),
                    )
                    .child("此文件夹为空"),
            );
        }

        for (idx, e) in entries.iter().enumerate() {
            let path = e.path.clone();
            let selectable_path = e.path.clone();
            let is_dir = e.is_dir;
            let selected = self.selection.as_deref() == Some(e.path.as_str());
            let (icon_name, ico_color, ico_bg) = icons::file_icon_spec(&e.name, is_dir);
            let size = if is_dir {
                "—".into()
            } else {
                fmt_bytes(e.size)
            };
            let packed = if is_dir || !listing.compressed_known {
                "—".into()
            } else {
                fmt_bytes(e.compressed_size)
            };
            let ratio = if is_dir || !listing.compressed_known || e.size == 0 {
                "—".into()
            } else {
                fmt_ratio(e.compressed_size as f64 / e.size as f64)
            };
            let date = fmt_date(e.modified_ms);
            let method = e.method.clone().unwrap_or_else(|| "—".into());
            let drag_value = DragEntry {
                archive: listing.path.clone(),
                entry: e.path.clone(),
                name: e.name.clone(),
                password: self.password.clone(),
            };
            let row = div()
                .id(("row", idx))
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(35.))
                .px(px(8.))
                .rounded(px(6.))
                .cursor_pointer()
                .when(selected, |d| {
                    d.bg(t.row_selected)
                        .border_l_3()
                        .border_color(t.accent)
                })
                .when(!selected && idx % 2 == 1, |d| d.bg(t.zebra))
                .hover(|s| s.bg(t.row_hover))
                .on_drag(drag_value, |_, _, _, cx| cx.new(|_| Empty))
                .external_drag_payload(|value: &DragEntry, _, _| prepare_drag_payload(value))
                .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                    if is_dir {
                        this.navigate_to(path.clone());
                    } else {
                        this.selection = Some(selectable_path.clone());
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .flex_1()
                        .min_w(px(170.))
                        .child(file_icon_tile(icon_name, c(ico_color), rgba(ico_bg), 26., 16.))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_size(px(12.8))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(t.text)
                                .child(e.name.clone()),
                        ),
                )
                .child(cell(t, 92., size, true, t.text2))
                .child(cell(t, 92., packed, true, t.text2))
                .child(cell(t, 70., ratio, true, t.text2))
                .child(cell(t, 140., date, true, t.text3))
                .child(cell(t, 84., method, true, t.text3));
            body = body.child(row);
        }

        let count = entries.len();
        let crumbs = self.render_crumbs(t, &listing, cx);
        let list_head_bar = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .h(px(35.))
            .px(px(14.))
            .bg(t.panel)
            .border_b_1()
            .border_color(t.border)
            .child(crumbs)
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.5))
                    .text_color(t.text3)
                    .child(format!("本文件夹 {} 项", count)),
            );

        div()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .flex()
            .flex_col()
            .bg(t.panel)
            .child(list_head_bar)
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .flex_col()
                    .child(list_head)
                    .child(body),
            )
    }

    fn render_statusbar(&self, t: &Tokens, listing: &ArchiveListing) -> Div {
        let saved = ((1.0 - listing.ratio) * 100.0).round() as i64;
        let unknown = listing
            .entries
            .iter()
            .any(|e| !e.is_dir && !e.size_known);
        let left_text = if self.status.is_empty() {
            listing
                .comment
                .clone()
                .unwrap_or_else(|| "就绪".into())
        } else {
            self.status.clone()
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(14.))
            .h(px(33.))
            .px(px(14.))
            .bg(t.panel_soft)
            .border_t_1()
            .border_color(t.border)
            .text_size(px(11.8))
            .text_color(t.text2)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_color(t.text3)
                    .child(left_text),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .whitespace_nowrap()
                    .child(icons::icon("file", 13., t.text2))
                    .child(format!("文件：{}", listing.total_files))
                    .child(icons::icon("folder", 13., t.text2))
                    .child(format!("文件夹：{}", listing.total_dirs))
                    .child(format!(
                        "解压后：{}",
                        if unknown {
                            "—".into()
                        } else {
                            fmt_bytes(listing.total_size)
                        }
                    ))
                    .child(format!("压缩后：{}", fmt_bytes(listing.total_compressed)))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text)
                            .child(format!("节省 {}%", saved)),
                    ),
            )
    }

    fn render_archive_titlebar(
        &self,
        t: &Tokens,
        listing: &ArchiveListing,
        cx: &mut Context<Self>,
    ) -> Div {
        let badge_text = listing.format_label.clone();
        let (badge_fg, badge_bg) = format_badge_colors(&listing.format);
        let mut left = div()
            .flex()
            .flex_1()
            .min_w(px(0.))
            .items_center()
            .gap(px(8.))
            .on_mouse_down(MouseButton::Left, |_, window, _| {
                window.start_window_move();
            })
            .child(
                div()
                    .flex_none()
                    .size(px(25.))
                    .rounded(px(7.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(badge_bg)
                    .text_color(badge_fg)
                    .text_size(px(8.))
                    .font_weight(FontWeight::BOLD)
                    .child(truncate_badge(badge_text)),
            )
            .child(
                div()
                    .min_w(px(0.))
                    .truncate()
                    .text_size(px(14.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.text)
                    .child(listing.name.clone()),
            );
        if listing.encrypted {
            left = left.child(icons::icon("lock", 15., c(0xe0a020)));
        }
        let stat = if listing.comment.is_some() {
            "含注释".to_string()
        } else if listing.encrypted {
            "已加密".to_string()
        } else {
            String::new()
        };
        if !stat.is_empty() {
            left = left.child(
                div()
                    .flex_none()
                    .text_size(px(11.5))
                    .text_color(t.text3)
                    .child(stat),
            );
        }
        let star = div()
            .id("tb-star")
            .size(px(30.))
            .rounded(px(8.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .when(self.starred, |d| d.bg(ca(0xd99a1c21)))
            .hover(|s| s.bg(t.hover))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                this.starred = !this.starred;
                cx.notify();
            }))
            .child(icons::icon(
                if self.starred { "starFill" } else { "star" },
                17.,
                if self.starred { c(0xf5b301) } else { c(0xc9c9d0) },
            ));
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .h(px(50.))
            .pl(px(84.))
            .pr(px(12.))
            .pt(px(8.))
            .flex_none()
            .bg(t.panel)
            .border_b_1()
            .border_color(t.border)
            .on_mouse_down(MouseButton::Left, |_, window, _| {
                window.start_window_move();
            })
            .child(left)
            .child(div().flex_none().flex().items_center().gap(px(4.)).child(star))
    }

    fn render_archive(
        &self,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(listing) = self.archive.clone() else {
            return div();
        };
        let _ = window;
        let titlebar = self.render_archive_titlebar(t, &listing, cx);
        let toolbar = self.render_toolbar(t, cx);
        let tree = self.render_tree(t, cx);
        let files = self.render_files(t, cx);
        let statusbar = self.render_statusbar(t, &listing);
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.panel)
            .text_color(t.text)
            .child(titlebar)
            .child(toolbar)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .bg(t.panel)
                    .child(tree)
                    .child(files),
            )
            .child(statusbar)
    }

    fn setting_row(
        &self,
        t: &Tokens,
        title: &str,
        desc: &str,
        control: impl IntoElement,
    ) -> Div {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(14.))
            .py(px(8.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text)
                            .child(title.to_string()),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(t.text3)
                            .child(desc.to_string()),
                    ),
            )
            .child(control)
    }

    fn select_box<F>(
        &self,
        t: &Tokens,
        id: &'static str,
        label: String,
        _cx: &mut Context<Self>,
        on_click: F,
    ) -> Stateful<Div>
    where
        F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    {
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .w(px(172.))
            .h(px(32.))
            .px(px(11.))
            .rounded(px(9.))
            .border_1()
            .border_color(t.border_strong)
            .bg(t.input_bg)
            .text_size(px(12.5))
            .text_color(t.text)
            .cursor_pointer()
            .hover(|s| s.bg(t.panel_soft))
            .on_click(on_click)
            .child(div().min_w(px(0.)).truncate().child(label))
            .child(icons::icon("caretDown", 12., c(0x899ba3)))
    }

    fn toggle_switch<F>(
        t: &Tokens,
        id: &'static str,
        on: bool,
        on_click: F,
    ) -> Stateful<Div>
    where
        F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    {
        let knob_left = if on { 18. } else { 2. };
        div()
            .id(id)
            .relative()
            .flex_none()
            .w(px(40.))
            .h(px(24.))
            .rounded(px(99.))
            .bg(if on { t.switch_on } else { t.switch_bg })
            .cursor_pointer()
            .on_click(on_click)
            .child(
                div()
                    .absolute()
                    .top(px(2.))
                    .left(px(knob_left))
                    .size(px(20.))
                    .rounded(px(99.))
                    .bg(c(0xffffff))
                    .shadow(vec![BoxShadow {
                        color: ca(0x00000040).into(),
                        offset: point(px(0.), px(1.)),
                        blur_radius: px(3.),
                        spread_radius: px(0.),
                        inset: false,
                    }]),
            )
    }

    fn render_settings(
        &self,
        t: &Tokens,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let formats = [
            ("zip", "ZIP"),
            ("7z", "7Z"),
            ("tar.gz", "TAR.GZ"),
            ("tar.zst", "TAR.ZST"),
            ("tar.xz", "TAR.XZ"),
        ];
        let fmt_label = formats
            .iter()
            .find(|(k, _)| *k == self.prefs.default_format)
            .map(|(_, l)| *l)
            .unwrap_or("ZIP");
        let levels = [
            (0, "存储 — 仅打包"),
            (1, "最快 — 最大速度"),
            (3, "较快"),
            (5, "标准 — 速度与体积平衡"),
            (7, "较高"),
            (9, "极限 — 最小体积"),
        ];
        let lvl_label = levels
            .iter()
            .find(|(v, _)| *v == self.prefs.default_level)
            .map(|(_, l)| *l)
            .unwrap_or("标准 — 速度与体积平衡");
        let policies = [("rename", "自动重命名"), ("overwrite", "覆盖"), ("skip", "跳过")];
        let policy_label = policies
            .iter()
            .find(|(k, _)| *k == self.prefs.default_policy)
            .map(|(_, l)| *l)
            .unwrap_or("自动重命名");
        let themes = [("system", "跟随系统"), ("light", "浅色"), ("dark", "深色")];
        let theme_label = themes
            .iter()
            .find(|(k, _)| *k == self.prefs.theme)
            .map(|(_, l)| *l)
            .unwrap_or("跟随系统");

        let format_select = self.select_box(
            t,
            "set-format",
            fmt_label.to_string(),
            cx,
            cx.listener(|this: &mut Self, _, _, cx| {
                let keys = ["zip", "7z", "tar.gz", "tar.zst", "tar.xz"];
                let idx = keys
                    .iter()
                    .position(|k| *k == this.prefs.default_format)
                    .unwrap_or(0);
                this.prefs.default_format = keys[(idx + 1) % keys.len()].to_string();
                cx.notify();
            }),
        );
        let level_select = self.select_box(
            t,
            "set-level",
            lvl_label.to_string(),
            cx,
            cx.listener(|this: &mut Self, _, _, cx| {
                let values = [0, 1, 3, 5, 7, 9];
                let idx = values
                    .iter()
                    .position(|v| *v == this.prefs.default_level)
                    .unwrap_or(3);
                this.prefs.default_level = values[(idx + 1) % values.len()];
                cx.notify();
            }),
        );
        let policy_select = self.select_box(
            t,
            "set-policy",
            policy_label.to_string(),
            cx,
            cx.listener(|this: &mut Self, _, _, cx| {
                let keys = ["rename", "overwrite", "skip"];
                let idx = keys
                    .iter()
                    .position(|k| *k == this.prefs.default_policy)
                    .unwrap_or(0);
                this.prefs.default_policy = keys[(idx + 1) % keys.len()].to_string();
                cx.notify();
            }),
        );
        let theme_select = self.select_box(
            t,
            "set-theme",
            theme_label.to_string(),
            cx,
            cx.listener(|this: &mut Self, _, _, cx| {
                let keys = ["system", "light", "dark"];
                let idx = keys
                    .iter()
                    .position(|k| *k == this.prefs.theme)
                    .unwrap_or(0);
                this.prefs.theme = keys[(idx + 1) % keys.len()].to_string();
                cx.notify();
            }),
        );
        let open_after_switch = Self::toggle_switch(
            t,
            "set-open-after",
            self.prefs.open_after_extract,
            cx.listener(|this: &mut Self, _, _, cx| {
                this.prefs.open_after_extract = !this.prefs.open_after_extract;
                cx.notify();
            }),
        );
        let hidden_switch = Self::toggle_switch(
            t,
            "set-hidden",
            self.prefs.show_hidden_files,
            cx.listener(|this: &mut Self, _, _, cx| {
                this.prefs.show_hidden_files = !this.prefs.show_hidden_files;
                cx.notify();
            }),
        );

        let divider = || div().h(px(1.)).bg(t.border).flex_none();

        let section_title = |title: &str| {
            div()
                .mt(px(9.))
                .mb(px(4.))
                .ml(px(2.))
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(t.text3)
                .child(title.to_string())
        };

        let card = |children: Vec<AnyElement>| {
            let mut card = div()
                .flex()
                .flex_col()
                .px(px(14.))
                .py(px(2.))
                .rounded(px(12.))
                .border_1()
                .border_color(t.border)
                .bg(t.panel);
            for child in children {
                card = card.child(child);
            }
            card
        };

        let card_compress = card(vec![
            self.setting_row(
                t,
                "默认压缩格式",
                "新建压缩包时预先选中的格式",
                format_select,
            )
            .into_any_element(),
            divider().into_any_element(),
            self.setting_row(
                t,
                "默认压缩级别",
                "新建压缩包时预先选中的级别",
                level_select,
            )
            .into_any_element(),
        ]);
        let card_extract = card(vec![
            self.setting_row(
                t,
                "同名文件默认处理",
                "一键解压时遇到同名文件的做法",
                policy_select,
            )
            .into_any_element(),
            divider().into_any_element(),
            self.setting_row(
                t,
                "解压完成后自动打开文件夹",
                "完成后在访达中打开解压目标位置",
                open_after_switch,
            )
            .into_any_element(),
        ]);
        let card_appearance = card(vec![
            self.setting_row(t, "主题", "跟随系统，或固定为浅色 / 深色外观", theme_select)
                .into_any_element(),
            divider().into_any_element(),
            self.setting_row(
                t,
                "在列表中显示隐藏文件",
                "显示名称以「.」开头的文件和文件夹",
                hidden_switch,
            )
            .into_any_element(),
        ]);

        let assoc = div()
            .flex()
            .items_center()
            .gap(px(11.))
            .px(px(11.))
            .py(px(8.))
            .rounded(px(12.))
            .border_1()
            .border_color(t.border)
            .bg(t.panel)
            .child(
                div()
                    .flex_none()
                    .size(px(34.))
                    .rounded(px(10.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(ca(0xf2a93b21))
                    .child(icons::icon("link", 17., c(0xf27a3d))),
            )
            .child(
                div()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text)
                            .child("在访达中右键压缩包 → 打开方式 → 轻zip"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(t.text3)
                            .child("若「打开方式」中没有轻zip，点击左下角「注册文件关联」刷新系统登记。"),
                    ),
            );

        let about = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(11.))
            .py(px(8.))
            .rounded(px(12.))
            .border_1()
            .border_color(t.border)
            .bg(t.panel)
            .child(
                img("brand.png")
                    .flex_none()
                    .size(px(36.))
                    .rounded(px(10.)),
            )
            .child(
                div()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text)
                            .child("轻zip · qzip 1.0.0"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(t.text3)
                            .child("原生 Rust 引擎 · Apple Silicon (ARM64) · 不含 Chromium"),
                    ),
            );

        let footer = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .mt(px(10.))
            .pt(px(12.))
            .border_t_1()
            .border_color(t.border)
            .flex_none()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .child(secondary_button(
                        t,
                        "set-open",
                        "folderOpen",
                        0xf2a93b,
                        "打开压缩包",
                        cx.listener(|this: &mut Self, _, _, cx| {
                            this.open_archive_dialog(cx);
                            cx.notify();
                        }),
                    ))
                    .child(secondary_button(
                        t,
                        "set-register",
                        "link",
                        0xf27a3d,
                        "注册文件关联",
                        cx.listener(|this: &mut Self, _, _, cx| {
                            this.register_file_association();
                            cx.notify();
                        }),
                    ))
                    .child(secondary_button(
                        t,
                        "set-finder",
                        "folderPlus",
                        0xf2a93b,
                        "启用访达右键菜单",
                        cx.listener(|this: &mut Self, _, _, cx| {
                            this.finder_extension();
                            cx.notify();
                        }),
                    )),
            )
            .child(primary_button(
                t,
                "set-done",
                "完成",
                cx.listener(|_this: &mut Self, _, window, _cx| {
                    window.remove_window();
                }),
            ));

        let titlebar = div()
            .flex()
            .items_center()
            .h(px(52.))
            .pt(px(8.))
            .pl(px(84.))
            .pr(px(16.))
            .flex_none()
            .bg(t.panel)
            .border_b_1()
            .border_color(t.border)
            .on_mouse_down(MouseButton::Left, |_, window, _| {
                window.start_window_move();
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .child(
                        img("brand.png")
                            .flex_none()
                            .size(px(28.))
                            .rounded(px(8.)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.text)
                                    .child("轻zip"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text3)
                                    .child("qzip"),
                            ),
                    ),
            );

        div()
            .flex()
            .flex_col()
            .h_full()
            .bg(t.bg)
            .child(titlebar)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .px(px(24.))
                    .pt(px(16.))
                    .pb(px(14.))
                    .child(
                        div()
                            .mb(px(10.))
                            .flex_none()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text)
                            .child("设置"),
                    )
                    .child(
                        div()
                            .id("settings-scroll")
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .child(section_title("压缩"))
                            .child(card_compress)
                            .child(section_title("解压"))
                            .child(card_extract)
                            .child(section_title("外观与列表"))
                            .child(card_appearance)
                            .child(section_title("文件关联"))
                            .child(assoc)
                            .child(section_title("关于"))
                            .child(about),
                    )
                    .child(footer),
            )
    }

    fn render_password_modal(&self, t: &Tokens, cx: &mut Context<Self>) -> Option<Div> {
        let prompt = self.password_prompt.as_ref()?;
        let title = prompt.title.clone();
        let body = prompt.body.clone();
        let error = prompt.error.clone();
        let mut card = div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(12.))
            .w(px(420.))
            .bg(t.panel)
            .rounded(px(16.))
            .border_1()
            .border_color(t.border)
            .p(px(22.))
            .shadow(vec![BoxShadow {
                color: ca(0x0a1c2626).into(),
                offset: point(px(0.), px(18.)),
                blur_radius: px(55.),
                spread_radius: px(0.),
                inset: false,
            }])
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text)
                            .child(title),
                    )
                    .child(
                        div()
                            .id("pw-modal-close")
                            .size(px(26.))
                            .rounded(px(7.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(t.hover))
                            .child(icons::icon("close", 15., t.text3))
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.password_prompt = None;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(t.text2)
                    .child(body),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(38.))
                    .px(px(12.))
                    .rounded(px(10.))
                    .bg(t.input_bg)
                    .border_1()
                    .border_color(t.border_strong)
                    .child(
                        Input::new(&self.password_input)
                            .appearance(false)
                            .bordered(false)
                            .focus_bordered(false)
                            .flex_1()
                            .min_w(px(0.))
                            .h(px(26.))
                            .text_size(px(13.))
                            .text_color(t.text),
                    ),
            );
        if let Some(err) = error {
            card = card.child(
                div()
                    .text_size(px(12.))
                    .text_color(t.danger)
                    .child(err),
            );
        }
        card = card.child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(8.))
                .child(secondary_button(
                    t,
                    "pw-modal-cancel",
                    "",
                    0x000000,
                    "取消",
                    cx.listener(|this: &mut Self, _, _, cx| {
                        this.password_prompt = None;
                        cx.notify();
                    }),
                ))
                .child(primary_button(
                    t,
                    "pw-modal-ok",
                    "确定",
                    cx.listener(|this: &mut Self, _, _, cx| {
                        this.submit_password(cx);
                        cx.notify();
                    }),
                )),
        );
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(ca(0x00000066))
                .child(card),
        )
    }

    fn render_modal(&self, t: &Tokens, cx: &mut Context<Self>) -> Option<Div> {
        let n = self.notice.as_ref()?;
        let title = n.title.clone();
        let body = n.body.clone();
        let confirm_label = n.confirm_label.clone();
        let action = n.action.clone();
        let width = if n.wide { 720. } else { 520. };
        let close = div()
            .id("modal-close")
            .size(px(26.))
            .rounded(px(7.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(t.hover))
            .child(icons::icon("close", 15., t.text3))
            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                this.notice = None;
                cx.notify();
            }));

        let mut card = div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(12.))
            .w(px(width))
            .bg(t.panel)
            .rounded(px(16.))
            .border_1()
            .border_color(t.border)
            .p(px(22.))
            .shadow(vec![BoxShadow {
                color: ca(0x0a1c2626).into(),
                offset: point(px(0.), px(18.)),
                blur_radius: px(55.),
                spread_radius: px(0.),
                inset: false,
            }])
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text)
                            .child(title),
                    )
                    .child(close),
            )
            .child(
                div()
                    .id("modal-body")
                    .max_h(px(430.))
                    .overflow_y_scroll()
                    .text_size(px(13.))
                    .text_color(t.text2)
                    .child(body),
            );

        let mut buttons = div().flex().items_center().justify_end().gap(px(8.));
        if confirm_label.is_some() {
            buttons = buttons.child(secondary_button(
                t,
                "modal-cancel",
                "",
                0x000000,
                "取消",
                cx.listener(|this: &mut Self, _, _, cx| {
                    this.notice = None;
                    cx.notify();
                }),
            ));
        }
        let label = confirm_label.unwrap_or_else(|| "完成".into());
        buttons = buttons.child(primary_button(
            t,
            "modal-ok",
            &label,
            cx.listener(move |this: &mut Self, _, _, cx| {
                this.notice = None;
                match action.clone() {
                    ModalAction::Delete(path) => this.delete_path(&path, cx),
                    ModalAction::None => {}
                }
                cx.notify();
            }),
        ));
        card = card.child(buttons);

        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(ca(0x00000066))
                .child(card),
        )
    }
}

fn truncate_badge(text: String) -> String {
    if text.chars().count() > 6 {
        text.chars().take(6).collect()
    } else {
        text
    }
}

fn format_badge_colors(format: &str) -> (Rgba, Rgba) {
    match format.to_lowercase().as_str() {
        "zip" => (c(0xb07a18), ca(0xd99a1c24)),
        "7z" => (c(0x6b56c9), ca(0x6b56c91f)),
        "rar" => (c(0x2a6fdb), ca(0x2a6fdb1f)),
        "gz" | "gzip" | "bz2" | "bzip2" | "xz" | "zst" | "zstd" => (c(0x3b7d6e), ca(0x3b7d6e1f)),
        _ => (c(0x6b56c9), ca(0x6b56c91f)),
    }
}

fn tool_button<F>(
    t: &Tokens,
    id: &'static str,
    icon_name: &'static str,
    color: u32,
    label: &'static str,
    on_click: F,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    div()
        .id(id)
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(3.))
        .h(px(62.))
        .min_w(px(58.))
        .px(px(8.))
        .pt(px(4.))
        .pb(px(5.))
        .rounded(px(10.))
        .cursor_pointer()
        .text_color(t.text2)
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|s| s.bg(t.hover).text_color(t.text))
        .on_click(on_click)
        .child(icons::icon(icon_name, 27., c(color)))
        .child(div().whitespace_nowrap().child(label))
}

fn secondary_button<F>(
    t: &Tokens,
    id: &'static str,
    icon_name: &'static str,
    icon_color: u32,
    label: &str,
    on_click: F,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let mut b = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .h(px(32.))
        .px(px(12.))
        .rounded(px(9.))
        .bg(t.panel)
        .border_1()
        .border_color(t.border_strong)
        .text_size(px(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.text)
        .cursor_pointer()
        .hover(|s| s.bg(t.panel_soft));
    if !icon_name.is_empty() {
        b = b.child(icons::icon(icon_name, 15., c(icon_color)));
    }
    b.child(label.to_string()).on_click(on_click)
}

fn primary_button<F>(
    t: &Tokens,
    id: &'static str,
    label: &str,
    on_click: F,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(32.))
        .px(px(14.))
        .rounded(px(9.))
        .bg(t.accent)
        .text_size(px(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.primary_fg)
        .cursor_pointer()
        .hover(|s| s.opacity(0.9))
        .on_click(on_click)
        .child(label.to_string())
}

fn file_icon_tile(
    icon_name: &str,
    color: Rgba,
    bg: Rgba,
    tile: f32,
    icon_size: f32,
) -> Div {
    div()
        .flex_none()
        .size(px(tile))
        .rounded(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .bg(bg)
        .child(icons::icon(icon_name, icon_size, color))
}

fn cell(_t: &Tokens, width: f32, text: String, right: bool, color: Rgba) -> Div {
    div()
        .flex_none()
        .w(px(width))
        .flex()
        .when(right, |d| d.justify_end())
        .truncate()
        .text_size(px(12.2))
        .text_color(color)
        .child(text)
}

fn empty_cell(t: &Tokens, width: f32, text: &str, right: bool) -> Div {
    cell(t, width, text.to_string(), right, t.text3)
}

impl Render for QzipApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = self.is_dark(window);
        let t = tokens(dark);
        let mut root = div()
            .relative()
            .size_full()
            .bg(if self.mode == Mode::Settings { t.bg } else { t.panel })
            .text_color(t.text)
            .font_family("PingFang SC")
            .flex()
            .flex_col();
        match self.mode {
            Mode::Settings => {
                root = root.child(self.render_settings(&t, window, cx));
            }
            Mode::Archive => {
                if self.archive.is_some() {
                    root = root.child(self.render_archive(&t, window, cx));
                } else {
                    root = root.child(self.render_empty_archive(&t, window, cx));
                }
            }
        }
        if let Some(modal) = self.render_modal(&t, cx) {
            root = root.child(modal);
        }
        if let Some(modal) = self.render_password_modal(&t, cx) {
            root = root.child(modal);
        }
        root
    }
}

impl QzipApp {
    fn render_empty_archive(
        &self,
        t: &Tokens,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let titlebar = div()
            .flex()
            .items_center()
            .h(px(50.))
            .pt(px(8.))
            .pl(px(84.))
            .pr(px(12.))
            .flex_none()
            .bg(t.panel)
            .border_b_1()
            .border_color(t.border)
            .on_mouse_down(MouseButton::Left, |_, window, _| {
                window.start_window_move();
            })
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.text)
                    .child("轻zip"),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.panel)
            .text_color(t.text)
            .child(titlebar)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .size(px(64.))
                            .rounded(px(20.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(t.panel_soft)
                            .border_1()
                            .border_color(t.border)
                            .child(icons::icon("archive", 30., c(0x7c5cff))),
                    )
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text)
                            .child("没有打开的压缩包"),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(t.text3)
                            .child("点击下方按钮选择一个压缩包"),
                    )
                    .child(primary_button(
                        t,
                        "empty-open",
                        "打开压缩包",
                        cx.listener(|this: &mut Self, _, _, cx| {
                            this.open_archive_dialog(cx);
                            cx.notify();
                        }),
                    )),
            )
    }
}

fn open_settings_window(cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(560.), px(760.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("轻zip".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(16.), px(20.))),
        }),
        app_owns_titlebar_drag: true,
        is_resizable: false,
        ..Default::default()
    };
    gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| QzipApp::new_settings(window, cx))
    })
    .detach_and_log_err(cx);
}

fn archive_window_options(cx: &mut App) -> WindowOptions {
    let bounds = Bounds::centered(None, size(px(1080.), px(700.)), cx);
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(900.), px(600.))),
        titlebar: Some(TitlebarOptions {
            title: Some("轻zip".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(16.), px(19.))),
        }),
        app_owns_titlebar_drag: true,
        is_resizable: true,
        ..Default::default()
    }
}

fn open_archive_window(path: String, auto_extract: bool, cx: &mut App) {
    let options = archive_window_options(cx);
    gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| QzipApp::new_archive(path.clone(), auto_extract, window, cx))
    })
    .detach_and_log_err(cx);
}

fn open_compress_window(req: CompressRequest, dest: String, cx: &mut App) {
    let options = archive_window_options(cx);
    gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| QzipApp::new_compressing(req.clone(), dest.clone(), window, cx))
    })
    .detach_and_log_err(cx);
}

struct FinderRequest {
    action: String,
    format: Option<String>,
    paths: Vec<String>,
}

fn take_finder_requests() -> Vec<FinderRequest> {
    let mut dirs = Vec::new();
    if let Ok(home) = std::env::var("HOME") {
        dirs.push(
            PathBuf::from(&home)
                .join("Library/Containers/com.phanthy.qzip.FinderSync/Data/Library/Application Support/com.phanthy.qzip/requests"),
        );
        dirs.push(PathBuf::from(&home).join("Library/Application Support/com.phanthy.qzip/requests"));
    }
    let mut files = Vec::new();
    for dir in dirs {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            files.extend(
                entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().map(|x| x == "req").unwrap_or(false)),
            );
        }
    }
    files.sort();
    let mut out = Vec::new();
    for file in files {
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        let _ = std::fs::remove_file(&file);
        let mut lines = text.lines();
        let action = lines.next().unwrap_or("").trim().to_string();
        let mut format = None;
        let mut paths = Vec::new();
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
        if !action.is_empty() && !paths.is_empty() {
            out.push(FinderRequest { action, format, paths });
        }
    }
    out
}

fn handle_finder_request(req: FinderRequest, cx: &mut App) {
    match req.action.as_str() {
        "compress" => {
            let first = PathBuf::from(&req.paths[0]);
            let parent = first
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| PathBuf::from("."));
            let raw_name = first
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "archive".into());
            let stem = if first.is_dir() {
                raw_name
            } else {
                formats::strip_extension(&raw_name)
            };
            let format_key = match req.format.as_deref() {
                Some("7z") => "7z",
                Some("tar.gz") => "tar.gz",
                Some("tar.zst") => "tar.zst",
                Some("tar.xz") => "tar.xz",
                _ => "zip",
            }
            .to_string();
            let ext = Format::from_key(&format_key)
                .map(|f| f.default_extension())
                .unwrap_or("zip");
            let dest = parent
                .join(format!("{}.{}", stem, ext))
                .to_string_lossy()
                .to_string();
            let prefs = Prefs::default();
            let compress_req = CompressRequest {
                sources: req.paths.clone(),
                dest: dest.clone(),
                format: format_key.clone(),
                level: prefs.default_level,
                method: if format_key == "zip" {
                    Some("deflate".into())
                } else {
                    None
                },
                password: None,
                encrypt_names: false,
                split_size: None,
                comment: None,
            };
            open_compress_window(compress_req, dest, cx);
        }
        "open" => {
            for p in &req.paths {
                if formats::detect(p).is_some() {
                    open_archive_window(p.clone(), false, cx);
                }
            }
        }
        "extract" => {
            for p in &req.paths {
                if formats::detect(p).is_some() {
                    open_archive_window(p.clone(), true, cx);
                }
            }
        }
        _ => {}
    }
}

fn main() {
    let cli_files: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-') && Path::new(a).is_file())
        .collect();
    let app = gpui_kit::application().with_assets(AppAssets);
    app.on_reopen(|cx| {
        let requests = take_finder_requests();
        if requests.is_empty() {
            return;
        }
        for req in requests {
            handle_finder_request(req, cx);
        }
        cx.activate(true);
    });
    app.run(move |cx| {
        gpui_kit::init(cx);
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join("qzip-gpui-drag"));
        cx.spawn(async move |cx| loop {
            cx.background_executor().timer(Duration::from_millis(600)).await;
            let requests = take_finder_requests();
            if requests.is_empty() {
                continue;
            }
            cx.update(|cx| {
                for req in requests {
                    handle_finder_request(req, cx);
                }
                cx.activate(true);
            });
        })
        .detach();
        let mut opened = 0usize;
        for req in take_finder_requests() {
            handle_finder_request(req, cx);
            opened += 1;
        }
        for path in &cli_files {
            open_archive_window(path.clone(), false, cx);
            opened += 1;
        }
        if opened == 0 {
            open_settings_window(cx);
        }
        cx.activate(true);
    });
}
