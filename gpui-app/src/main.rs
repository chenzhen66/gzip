use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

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

use formats::Format;
use model::*;
use progress::ProgressTracker;

const PANEL: u32 = 0xffffff;
const SOFT: u32 = 0xf6f6f8;
const BORDER: u32 = 0xe6e6ea;
const TEXT: u32 = 0x17171a;
const TEXT2: u32 = 0x5c5c64;
const MUTED: u32 = 0x94949c;
const ACCENT: u32 = 0x1e1e22;

fn tracker() -> ProgressTracker {
    ProgressTracker::new("gpui".into(), "gpui", Arc::new(AtomicBool::new(false)), |_| {})
}

fn fmt_bytes(n: u64) -> String {
    if n < 1024 { return format!("{} B", n); }
    let units = ["KB", "MB", "GB", "TB"];
    let mut v = n as f64 / 1024.0;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 { v /= 1024.0; i += 1; }
    format!("{:.1} {}", v, units[i])
}

fn fmt_ratio(r: f64) -> String {
    if r <= 0.0 || !r.is_finite() { "—".into() } else { format!("{:.0}%", r * 100.0) }
}

fn fmt_date(ms: Option<i64>) -> String {
    let Some(ms) = ms else { return "—".into() };
    let tm = util::local_tm(ms);
    format!("{:04}/{:02}/{:02} {:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min)
}

#[derive(Clone)]
struct Notice {
    title: String,
    body: String,
}

struct QzipApp {
    archive: Option<ArchiveListing>,
    current_dir: String,
    selection: Option<String>,
    status: String,
    show_settings: bool,
    notice: Option<Notice>,
    prefs: Prefs,
}

impl QzipApp {
    fn new(path: Option<String>) -> Self {
        let mut app = Self {
            archive: None,
            current_dir: String::new(),
            selection: None,
            status: "就绪 · 点击「打开」选择压缩包".into(),
            show_settings: path.is_none(),
            notice: None,
            prefs: Prefs::default(),
        };
        if let Some(p) = path {
            app.load_archive(&p);
        }
        app
    }

    fn load_archive(&mut self, path: &str) {
        match reader::list_archive(path, None) {
            Ok(listing) => {
                self.status = format!("{} · {} 个文件，{} 个文件夹 · {}", listing.format_label, listing.total_files, listing.total_dirs, fmt_bytes(listing.total_compressed));
                self.archive = Some(listing);
                self.current_dir.clear();
                self.selection = None;
                self.show_settings = false;
                self.notice = None;
            }
            Err(e) => {
                self.archive = None;
                self.notice = Some(Notice { title: "无法打开压缩包".into(), body: e.message });
            }
        }
    }

    fn open_archive(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("压缩包", &["zip", "zipx", "jar", "7z", "rar", "tar", "gz", "tgz", "bz2", "tbz2", "xz", "txz", "zst", "tzst", "001"])
            .pick_file()
        {
            self.load_archive(&path.to_string_lossy());
        }
    }

    fn selected_or_all(&self) -> Vec<String> {
        let Some(l) = &self.archive else { return vec![] };
        if let Some(sel) = &self.selection {
            return l.entries.iter().filter(|e| !e.is_dir && (e.path == *sel || e.path.starts_with(&format!("{}/", sel)))).map(|e| e.path.clone()).collect();
        }
        vec![]
    }

    fn extract(&mut self, custom_dest: bool) {
        let Some(listing) = self.archive.clone() else { return };
        let selected = if self.selection.is_some() { self.selected_or_all() } else { vec![] };
        let parent = Path::new(&listing.path).parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("."));
        let dest = if custom_dest {
            match rfd::FileDialog::new().set_directory(&parent).pick_folder() {
                Some(d) => d.to_string_lossy().to_string(),
                None => return,
            }
        } else {
            let base = formats::strip_extension(&listing.name);
            let top: Vec<_> = listing.entries.iter().filter(|e| e.parent.is_empty()).collect();
            if self.selection.is_none() && top.len() == 1 && (top[0].is_dir || listing.total_files == 1) {
                parent.to_string_lossy().to_string()
            } else {
                parent.join(&base).to_string_lossy().to_string()
            }
        };
        let req = ExtractRequest { path: listing.path.clone(), dest: dest.clone(), selected, password: None, policy: Some(self.prefs.default_policy.clone()) };
        match reader::extract_archive(&req, &tracker()) {
            Ok(sum) => {
                self.status = format!("解压完成 · {} 个文件 · {} · {} 线程", sum.files, fmt_bytes(sum.bytes), sum.threads);
                self.notice = Some(Notice { title: "解压完成".into(), body: format!("已解压 {} 个文件（{}，{} 线程）\n{}", sum.files, fmt_bytes(sum.bytes), sum.threads, dest) });
            }
            Err(e) => self.notice = Some(Notice { title: "解压失败".into(), body: e.message }),
        }
    }

    fn create_archive(&mut self, format_key: &str) {
        let Some(files) = rfd::FileDialog::new().pick_files() else { return };
        if files.is_empty() { return; }
        let first = &files[0];
        let parent = first.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("."));
        let raw_name = first.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "archive".into());
        let stem = if first.is_dir() { raw_name } else { formats::strip_extension(&raw_name) };
        let ext = Format::from_key(format_key).map(|f| f.default_extension()).unwrap_or("zip");
        let dest = parent.join(format!("{}.{}", stem, ext)).to_string_lossy().to_string();
        let req = CompressRequest {
            sources: files.iter().map(|p| p.to_string_lossy().to_string()).collect(),
            dest: dest.clone(),
            format: format_key.to_string(),
            level: self.prefs.default_level,
            method: if format_key == "zip" { Some("deflate".into()) } else { None },
            password: None,
            encrypt_names: false,
            split_size: None,
            comment: None,
        };
        match writer::compress_archive(&req, &tracker()) {
            Ok(sum) => {
                self.status = format!("压缩完成 · {} 个文件 · {} → {} · {} 线程", sum.files, fmt_bytes(sum.input_bytes), fmt_bytes(sum.output_bytes), sum.threads);
                self.notice = Some(Notice { title: "压缩完成".into(), body: format!("已压缩 {} 个文件\n{} → {}（{} 线程）\n{}", sum.files, fmt_bytes(sum.input_bytes), fmt_bytes(sum.output_bytes), sum.threads, dest) });
            }
            Err(e) => self.notice = Some(Notice { title: "压缩失败".into(), body: e.message }),
        }
    }

    fn test_archive(&mut self) {
        let Some(listing) = self.archive.clone() else { return };
        let req = ArchiveRequest { path: listing.path.clone(), password: None };
        match reader::test_archive(&req, &tracker()) {
            Ok(sum) => {
                self.status = format!("测试通过 · {} 个文件 · {}", sum.files, fmt_bytes(sum.bytes));
                self.notice = Some(Notice { title: "测试通过".into(), body: format!("压缩包完整，未发现错误。\n校验 {} 个文件，共 {}", sum.files, fmt_bytes(sum.bytes)) });
            }
            Err(e) => self.notice = Some(Notice { title: "测试失败".into(), body: e.message }),
        }
    }

    fn delete_selected(&mut self) {
        let Some(listing) = self.archive.clone() else { return };
        let Some(sel) = self.selection.clone() else {
            self.notice = Some(Notice { title: "未选择条目".into(), body: "请先点击选中要删除的文件或文件夹。".into() });
            return;
        };
        let req = DeleteRequest { path: listing.path.clone(), entries: vec![sel], password: None };
        match reader::delete_entries(&req) {
            Ok(()) => self.load_archive(&listing.path),
            Err(e) => self.notice = Some(Notice { title: "删除失败".into(), body: e.message }),
        }
    }

    fn info(&mut self) {
        let Some(l) = &self.archive else { return };
        let saved = ((1.0 - l.ratio) * 100.0).round() as i64;
        self.notice = Some(Notice {
            title: "压缩包信息".into(),
            body: format!(
                "名称：{}\n路径：{}\n格式：{}   加密：{}   分卷：{}\n文件：{} 个   文件夹：{} 个\n解压后：{}   压缩后：{}   压缩比：{}（节省 {}%）\n算法：{}\n注释：{}",
                l.name, l.path, l.format_label, if l.encrypted { "是" } else { "否" }, if l.is_split { format!("{} 卷", l.volumes.len()) } else { "否".into() },
                l.total_files, l.total_dirs, fmt_bytes(l.total_size), fmt_bytes(l.total_compressed), fmt_ratio(l.ratio), saved,
                l.methods.join(" / "), l.comment.clone().unwrap_or_else(|| "无".into())
            ),
        });
    }

    fn button<F>(&self, id: &'static str, glyph: &str, label: &str, bg: u32, fg: u32, on_click: F) -> Stateful<Div>
    where
        F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap_1()
            .h(px(34.))
            .px_3()
            .rounded(px(9.))
            .bg(rgb(bg))
            .text_color(rgb(fg))
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .child(if glyph.is_empty() { label.to_string() } else { format!("{} {}", glyph, label) })
            .on_click(on_click)
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> Div {
        let mut bar = div().flex().items_center().gap_2().px_4().py_3().bg(rgb(PANEL)).border_b_1().border_color(rgb(BORDER));
        if self.show_settings || self.archive.is_none() {
            return bar
                .child(self.button("tb-open", "📂", "打开压缩包", ACCENT, 0xffffff, cx.listener(|this: &mut Self, _, _, cx| { this.open_archive(); cx.notify(); })))
                .child(self.button("tb-newzip", "🗜", "新建 ZIP", SOFT, TEXT, cx.listener(|this: &mut Self, _, _, cx| { this.create_archive("zip"); cx.notify(); })))
                .child(self.button("tb-new7z", "📦", "新建 7Z", SOFT, TEXT, cx.listener(|this: &mut Self, _, _, cx| { this.create_archive("7z"); cx.notify(); })))
                .child(div().flex_1())
                .child(self.button("tb-settings", "⚙", "设置", if self.show_settings { ACCENT } else { SOFT }, if self.show_settings { 0xffffff } else { TEXT }, cx.listener(|this: &mut Self, _, _, cx| { this.show_settings = true; cx.notify(); })));
        }
        bar = bar
            .child(self.button("tb-open", "📂", "打开", SOFT, TEXT, cx.listener(|this: &mut Self, _, _, cx| { this.open_archive(); cx.notify(); })))
            .child(self.button("tb-extract", "⬇", "解压", ACCENT, 0xffffff, cx.listener(|this: &mut Self, _, _, cx| { this.extract(false); cx.notify(); })))
            .child(self.button("tb-extract-to", "📁", "解压到…", SOFT, TEXT, cx.listener(|this: &mut Self, _, _, cx| { this.extract(true); cx.notify(); })))
            .child(self.button("tb-newzip", "🗜", "新建 ZIP", SOFT, TEXT, cx.listener(|this: &mut Self, _, _, cx| { this.create_archive("zip"); cx.notify(); })))
            .child(self.button("tb-new7z", "📦", "新建 7Z", SOFT, TEXT, cx.listener(|this: &mut Self, _, _, cx| { this.create_archive("7z"); cx.notify(); })))
            .child(self.button("tb-test", "🛡", "测试", SOFT, TEXT, cx.listener(|this: &mut Self, _, _, cx| { this.test_archive(); cx.notify(); })))
            .child(self.button("tb-delete", "🗑", "删除", SOFT, TEXT, cx.listener(|this: &mut Self, _, _, cx| { this.delete_selected(); cx.notify(); })))
            .child(self.button("tb-info", "ℹ", "信息", SOFT, TEXT, cx.listener(|this: &mut Self, _, _, cx| { this.info(); cx.notify(); })))
            .child(div().flex_1())
            .child(self.button("tb-settings", "⚙", "设置", SOFT, TEXT, cx.listener(|this: &mut Self, _, _, cx| { this.show_settings = true; cx.notify(); })));
        bar
    }

    fn render_settings(&self, cx: &mut Context<Self>) -> Div {
        let formats = ["zip", "7z", "tar.gz", "tar.zst", "tar.xz"];
        let levels = [0i32, 1, 3, 5, 7, 9];
        let policies = [("rename", "自动重命名"), ("overwrite", "覆盖"), ("skip", "跳过")];
        let mut fmt_row = div().flex().items_center().gap_2();
        for key in formats {
            let active = self.prefs.default_format == key;
            let id = match key { "zip" => "fmt-zip", "7z" => "fmt-7z", "tar.gz" => "fmt-targz", "tar.zst" => "fmt-tarzst", _ => "fmt-tarxz" };
            let label = key.to_uppercase();
            fmt_row = fmt_row.child(self.button(id, "", &label, if active { ACCENT } else { SOFT }, if active { 0xffffff } else { TEXT }, cx.listener(move |this: &mut Self, _, _, cx| { this.prefs.default_format = key.to_string(); cx.notify(); })));
        }
        let mut lvl_row = div().flex().items_center().gap_2();
        for (i, lv) in levels.iter().enumerate() {
            let active = self.prefs.default_level == *lv;
            let labels = ["存储", "最快", "较快", "标准", "较高", "极限"];
            let id = ["lvl-0", "lvl-1", "lvl-3", "lvl-5", "lvl-7", "lvl-9"][i];
            let lv = *lv;
            lvl_row = lvl_row.child(self.button(id, "", labels[i], if active { ACCENT } else { SOFT }, if active { 0xffffff } else { TEXT }, cx.listener(move |this: &mut Self, _, _, cx| { this.prefs.default_level = lv; cx.notify(); })));
        }
        let mut pol_row = div().flex().items_center().gap_2();
        for (i, (key, label)) in policies.iter().enumerate() {
            let active = self.prefs.default_policy == *key;
            let id = ["pol-rename", "pol-overwrite", "pol-skip"][i];
            let key = *key;
            pol_row = pol_row.child(self.button(id, "", label, if active { ACCENT } else { SOFT }, if active { 0xffffff } else { TEXT }, cx.listener(move |this: &mut Self, _, _, cx| { this.prefs.default_policy = key.to_string(); cx.notify(); })));
        }
        div()
            .flex_1()
            .bg(rgb(0xf5f5f7))
            .p_6()
            .flex()
            .flex_col()
            .gap_4()
            .child(div().text_xl().font_weight(FontWeight::BOLD).child("设置"))
            .child(div().text_sm().text_color(rgb(MUTED)).child("轻zip (qzip) · GPUI 原生界面 · 默认使用 CPU 占用自适应多线程压缩"))
            .child(div().bg(rgb(PANEL)).rounded(px(14.)).border_1().border_color(rgb(BORDER)).p_4().flex().flex_col().gap_3()
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("默认压缩格式")).child(fmt_row)
                .child(div().h(px(1.)).bg(rgb(BORDER)))
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("默认压缩级别")).child(lvl_row)
                .child(div().h(px(1.)).bg(rgb(BORDER)))
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("同名文件默认处理")).child(pol_row))
            .child(div().bg(rgb(PANEL)).rounded(px(14.)).border_1().border_color(rgb(BORDER)).p_4().flex().flex_col().gap_2()
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("关于"))
                .child(div().text_sm().text_color(rgb(TEXT2)).child("轻zip · qzip 1.0.0 · Apple Silicon (ARM64)"))
                .child(div().text_sm().text_color(rgb(MUTED)).child("Rust + GPUI（Metal GPU 渲染）· 不使用 WKWebView / Chromium"))
                .child(div().text_sm().text_color(rgb(MUTED)).child("支持 ZIP / 7Z / RAR / TAR / GZ / BZ2 / XZ / ZST，支持多线程压缩与 7Z 多线程解压")))
            .child(self.button("set-open", "📂", "打开压缩包", ACCENT, 0xffffff, cx.listener(|this: &mut Self, _, _, cx| { this.open_archive(); cx.notify(); })))
    }

    fn render_files(&self, cx: &mut Context<Self>) -> Div {
        let Some(listing) = self.archive.clone() else { return div(); };
        let mut entries: Vec<ArchiveEntryInfo> = listing.entries.iter().filter(|e| e.parent == self.current_dir).cloned().collect();
        entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        let mut list = div().id("file-list").flex_1().min_h(px(0.)).overflow_y_scroll().flex().flex_col().gap_1().p_3().bg(rgb(PANEL));
        list = list.child(div().flex().items_center().h(px(28.)).px_2().text_xs().text_color(rgb(MUTED)).font_weight(FontWeight::SEMIBOLD)
            .child(div().flex_1().child("名称"))
            .child(div().w(px(90.)).flex().justify_end().child("大小"))
            .child(div().w(px(90.)).flex().justify_end().child("压缩后"))
            .child(div().w(px(64.)).flex().justify_end().child("压缩比"))
            .child(div().w(px(140.)).flex().justify_end().child("修改时间"))
            .child(div().w(px(84.)).flex().justify_end().child("算法")));
        if !self.current_dir.is_empty() {
            let parent = util::parent_of(&self.current_dir);
            list = list.child(div().id("row-parent").flex().items_center().h(px(34.)).px_2().rounded(px(7.)).hover(|s| s.bg(rgb(0xf3f3f5))).on_click(cx.listener(move |this: &mut Self, _, _, cx| { this.current_dir = parent.clone(); this.selection = None; cx.notify(); }))
                .child(div().flex_1().flex().items_center().gap_2().child("📁").child("..")).child(div().w(px(90.)).flex().justify_end().text_color(rgb(MUTED)).child("—")).child(div().w(px(90.)).flex().justify_end().text_color(rgb(MUTED)).child("—")).child(div().w(px(64.)).flex().justify_end().text_color(rgb(MUTED)).child("—")).child(div().w(px(140.)).flex().justify_end().text_color(rgb(MUTED)).child("—")).child(div().w(px(84.)).flex().justify_end().text_color(rgb(MUTED)).child("—")));
        }
        if entries.is_empty() {
            list = list.child(div().flex().flex_col().items_center().justify_center().py_16().gap_2().text_color(rgb(MUTED)).child("📭").child("此文件夹为空"));
        }
        for (idx, e) in entries.iter().enumerate() {
            let path = e.path.clone();
            let is_dir = e.is_dir;
            let selected = self.selection.as_deref() == Some(e.path.as_str());
            let icon = if is_dir { "📁" } else if e.name.ends_with(".png") || e.name.ends_with(".jpg") { "🖼" } else { "📄" };
            let size = if is_dir { "—".into() } else { fmt_bytes(e.size) };
            let packed = if is_dir || !listing.compressed_known { "—".into() } else { fmt_bytes(e.compressed_size) };
            let ratio = if is_dir || !listing.compressed_known || e.size == 0 { "—".into() } else { fmt_ratio(e.compressed_size as f64 / e.size as f64) };
            let date = fmt_date(e.modified_ms);
            let method = e.method.clone().unwrap_or_else(|| "—".into());
            let row = div().id(("row", idx)).flex().items_center().h(px(34.)).px_2().rounded(px(7.)).when(selected, |d| d.bg(rgb(0xf0f0f2))).hover(|s| s.bg(rgb(0xf3f3f5)))
                .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                    if is_dir { this.current_dir = path.clone(); this.selection = None; } else { this.selection = Some(path.clone()); }
                    cx.notify();
                }))
                .child(div().flex_1().flex().items_center().gap_2().child(icon).child(e.name.clone()))
                .child(div().w(px(90.)).flex().justify_end().text_color(rgb(TEXT2)).child(size))
                .child(div().w(px(90.)).flex().justify_end().text_color(rgb(TEXT2)).child(packed))
                .child(div().w(px(64.)).flex().justify_end().text_color(rgb(TEXT2)).child(ratio))
                .child(div().w(px(140.)).flex().justify_end().text_color(rgb(MUTED)).child(date))
                .child(div().w(px(84.)).flex().justify_end().text_color(rgb(MUTED)).child(method));
            list = list.child(row);
        }
        let crumbs = if self.current_dir.is_empty() { listing.name.clone() } else { format!("{}  ›  {}", listing.name, self.current_dir.replace('/', "  ›  ")) };
        let unknown = listing.entries.iter().any(|e| !e.is_dir && !e.size_known);
        div().flex_1().min_h(px(0.)).flex().flex_col()
            .child(div().h(px(34.)).flex().items_center().justify_between().px_4().bg(rgb(SOFT)).border_b_1().border_color(rgb(BORDER)).text_sm().text_color(rgb(TEXT2)).child(crumbs).child(format!("本文件夹 {} 项", entries.len())))
            .child(list)
            .child(div().h(px(32.)).flex().items_center().justify_between().px_4().bg(rgb(SOFT)).border_t_1().border_color(rgb(BORDER)).text_xs().text_color(rgb(MUTED))
                .child(self.status.clone())
                .child(format!("文件 {} · 文件夹 {} · 解压后 {} · 压缩后 {} · 节省 {}%", listing.total_files, listing.total_dirs, if unknown { "—".into() } else { fmt_bytes(listing.total_size) }, fmt_bytes(listing.total_compressed), ((1.0 - listing.ratio) * 100.0).round() as i64)))
    }
}

impl Render for QzipApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self.archive.as_ref().map(|a| a.name.clone()).unwrap_or_else(|| "轻zip".into());
        let body = if self.show_settings || self.archive.is_none() { self.render_settings(cx) } else { self.render_files(cx) };
        let mut root = div().size_full().bg(rgb(PANEL)).text_color(rgb(TEXT)).font_family("PingFang SC").flex().flex_col()
            .child(div().h(px(48.)).px_4().flex().items_center().justify_between().bg(rgb(PANEL)).border_b_1().border_color(rgb(BORDER))
                .child(div().flex().items_center().gap_2().child("🗜").child(div().text_lg().font_weight(FontWeight::BOLD).child("轻zip")).child(div().text_xs().text_color(rgb(MUTED)).child("qzip · GPUI")).child(div().text_sm().text_color(rgb(TEXT2)).child(format!("  {}", title))))
                .child(div().text_xs().text_color(rgb(MUTED)).child("Rust + GPUI · Metal 原生渲染")))
            .child(self.render_toolbar(cx))
            .child(body);
        if let Some(n) = &self.notice {
            let title = n.title.clone();
            let body = n.body.clone();
            root = root.child(div().absolute().inset_0().flex().items_center().justify_center().bg(rgba(0x00000066)).child(
                div().w(px(540.)).bg(rgb(PANEL)).rounded(px(16.)).border_1().border_color(rgb(BORDER)).p_6().flex().flex_col().gap_3()
                    .child(div().text_lg().font_weight(FontWeight::BOLD).child(title))
                    .child(div().text_sm().text_color(rgb(TEXT2)).child(body))
                    .child(div().flex().justify_end().child(self.button("notice-ok", "", "完成", ACCENT, 0xffffff, cx.listener(|this: &mut Self, _, _, cx| { this.notice = None; cx.notify(); }))))
            ));
        }
        root
    }
}

fn main() {
    let initial = std::env::args().skip(1).find(|a| !a.starts_with('-') && Path::new(a).is_file());
    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        let bounds = Bounds::centered(None, size(px(1080.), px(700.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions { title: Some("轻zip".into()), ..Default::default() }),
            ..Default::default()
        };
        let initial = initial.clone();
        gpui_kit::open_window(options, cx, move |_window, cx| cx.new(|_| QzipApp::new(initial.clone()))).detach_and_log_err(cx);
        cx.activate(true);
    });
}
