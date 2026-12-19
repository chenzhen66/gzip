use crate::cpu;
use crate::error::AppError;
use crate::formats::{self, Format};
use crate::model::{AddRequest, AddSummary, CompressRequest, CompressSummary};
use crate::progress::{copy_with_progress, ProgressReader, ProgressTracker};
use crate::reader::map_7z_error_pub;
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;
use walkdir::WalkDir;

#[derive(Debug, Clone)]
struct SourceItem {
    src: PathBuf,
    name: String,
    is_dir: bool,
    size: u64,
    mtime_ms: i64,
    mode: u32,
}

fn absolutize(p: &Path) -> PathBuf {
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(p)
    }
}

fn unique_root_name(base: &str, is_dir: bool, used: &mut HashSet<String>) -> String {
    if used.insert(base.to_string()) {
        return base.to_string();
    }
    for n in 2..=9999u32 {
        let candidate = if is_dir {
            format!("{} ({})", base, n)
        } else if let Some(dot) = base.rfind('.') {
            if dot == 0 {
                format!("{} ({})", base, n)
            } else {
                format!("{} ({}){}", &base[..dot], n, &base[dot..])
            }
        } else {
            format!("{} ({})", base, n)
        };
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    format!("{} ({})", base, used.len())
}

fn collect_sources(
    sources: &[String],
    exclude: &[PathBuf],
    tracker: &ProgressTracker,
) -> Result<(Vec<SourceItem>, Vec<String>), AppError> {
    let excluded: Vec<PathBuf> = exclude.iter().map(|p| absolutize(p)).collect();
    let mut items: Vec<SourceItem> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut used_names: HashSet<String> = HashSet::new();
    let mut skipped_links = 0u64;

    for raw in sources {
        if tracker.is_cancelled() {
            return Err(AppError::cancelled());
        }
        let root = absolutize(Path::new(raw));
        let meta = match fs::symlink_metadata(&root) {
            Ok(m) => m,
            Err(e) => {
                return Err(AppError::io(format!("无法读取 {}", root.display()), e));
            }
        };
        if meta.file_type().is_symlink() {
            skipped_links += 1;
            continue;
        }
        let raw_base = root
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| AppError::invalid(format!("无法确定名称：{}", root.display())))?;
        let root_is_dir = meta.is_dir();
        let root_name = unique_root_name(&raw_base, root_is_dir, &mut used_names);

        if !root_is_dir {
            if excluded.contains(&root) {
                continue;
            }
            #[cfg(unix)]
            let mode = {
                use std::os::unix::fs::PermissionsExt;
                meta.permissions().mode()
            };
            #[cfg(not(unix))]
            let mode = 0o644u32;
            items.push(SourceItem {
                src: root.clone(),
                name: root_name,
                is_dir: false,
                size: meta.len(),
                mtime_ms: meta
                    .modified()
                    .map(crate::util::system_time_to_unix_ms)
                    .unwrap_or(0),
                mode,
            });
            continue;
        }

        // Directory root itself.
        let root_meta_mode = {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                meta.permissions().mode()
            }
            #[cfg(not(unix))]
            {
                0o755u32
            }
        };
        items.push(SourceItem {
            src: root.clone(),
            name: root_name.clone(),
            is_dir: true,
            size: 0,
            mtime_ms: meta
                .modified()
                .map(crate::util::system_time_to_unix_ms)
                .unwrap_or(0),
            mode: root_meta_mode,
        });

        let walker = WalkDir::new(&root)
            .follow_links(false)
            .sort_by_file_name()
            .into_iter()
            .filter_entry(|e| !excluded.contains(&absolutize(e.path())));
        for entry in walker {
            let entry = match entry {
                Ok(e) => e,
                Err(e) => {
                    warnings.push(format!("无法读取部分目录内容：{}", e));
                    continue;
                }
            };
            if entry.depth() == 0 {
                continue;
            }
            let path = entry.path();
            if excluded.contains(&absolutize(path)) {
                continue;
            }
            let ft = entry.file_type();
            if ft.is_symlink() {
                skipped_links += 1;
                continue;
            }
            let rel = match path.strip_prefix(&root) {
                Ok(r) => r,
                Err(_) => continue,
            };
            let rel_str = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().to_string())
                .collect::<Vec<_>>()
                .join("/");
            if rel_str.is_empty() {
                continue;
            }
            let archive_name = format!("{}/{}", root_name, rel_str);
            let meta = match fs::metadata(path) {
                Ok(m) => m,
                Err(e) => {
                    warnings.push(format!("无法读取 {}：{}", archive_name, e));
                    continue;
                }
            };
            if meta.is_dir() {
                #[cfg(unix)]
                let mode = {
                    use std::os::unix::fs::PermissionsExt;
                    meta.permissions().mode()
                };
                #[cfg(not(unix))]
                let mode = 0o755u32;
                items.push(SourceItem {
                    src: path.to_path_buf(),
                    name: archive_name,
                    is_dir: true,
                    size: 0,
                    mtime_ms: meta
                        .modified()
                        .map(crate::util::system_time_to_unix_ms)
                        .unwrap_or(0),
                    mode,
                });
            } else if meta.is_file() {
                #[cfg(unix)]
                let mode = {
                    use std::os::unix::fs::PermissionsExt;
                    meta.permissions().mode()
                };
                #[cfg(not(unix))]
                let mode = 0o644u32;
                items.push(SourceItem {
                    src: path.to_path_buf(),
                    name: archive_name,
                    is_dir: false,
                    size: meta.len(),
                    mtime_ms: meta
                        .modified()
                        .map(crate::util::system_time_to_unix_ms)
                        .unwrap_or(0),
                    mode,
                });
            }
        }
    }
    if skipped_links > 0 {
        warnings.push(format!("已跳过 {} 个符号链接", skipped_links));
    }
    if items.is_empty() {
        return Err(AppError::invalid("没有可压缩的文件或文件夹"));
    }
    let total: u64 = items.iter().filter(|i| !i.is_dir).map(|i| i.size).sum();
    let files: u64 = items.iter().filter(|i| !i.is_dir).count() as u64;
    tracker.set_total(total);
    tracker.set_files_total(files);
    Ok((items, warnings))
}

struct OutputTarget {
    temp: tempfile::NamedTempFile,
    dest: PathBuf,
    split: Option<u64>,
}

impl OutputTarget {
    fn new(dest: &str, split: Option<u64>) -> Result<Self, AppError> {
        let dest_trimmed = dest.trim();
        if dest_trimmed.is_empty() {
            return Err(AppError::invalid("请填写压缩包保存路径"));
        }
        let dest_path = absolutize(Path::new(dest_trimmed));
        if dest_path.is_dir() {
            return Err(AppError::invalid("目标路径是一个文件夹，请填写压缩包文件名"));
        }
        let parent = dest_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        fs::create_dir_all(&parent).map_err(|e| AppError::io("无法创建保存目录", e))?;
        let temp = tempfile::Builder::new()
            .prefix(".qingzip-out-")
            .tempfile_in(&parent)
            .map_err(|e| AppError::io("无法创建临时输出文件", e))?;
        let split = split.filter(|s| *s > 0);
        if let Some(s) = split {
            if s < 64 * 1024 {
                return Err(AppError::invalid("分卷大小不能小于 64 KB"));
            }
        }
        Ok(Self {
            temp,
            dest: dest_path,
            split,
        })
    }

    fn temp_path(&self) -> &Path {
        self.temp.path()
    }

    fn finish(self) -> Result<(String, Vec<String>), AppError> {
        // Ensure data is on disk before rename/split.
        if let Ok(f) = File::open(self.temp.path()) {
            let _ = f.sync_all();
        }
        if let Some(size) = self.split {
            let volumes = split_into_volumes(self.temp.path(), &self.dest, size)?;
            let primary = volumes
                .first()
                .cloned()
                .unwrap_or_else(|| self.dest.to_string_lossy().to_string());
            Ok((primary, volumes))
        } else {
            let display = self.dest.to_string_lossy().to_string();
            self.temp
                .persist(&self.dest)
                .map_err(|e| AppError::io("保存压缩包失败", e.error))?;
            Ok((display, Vec::new()))
        }
    }
}

fn volume_path(dest: &Path, n: u32) -> PathBuf {
    let mut s = dest.as_os_str().to_string_lossy().to_string();
    s.push_str(&format!(".{:03}", n));
    PathBuf::from(s)
}

fn split_into_volumes(temp: &Path, dest: &Path, size: u64) -> Result<Vec<String>, AppError> {
    let mut input = File::open(temp).map_err(|e| AppError::io("无法打开临时压缩包", e))?;
    let mut volumes = Vec::new();
    let mut buf = vec![0u8; 1024 * 1024];
    let mut n = 1u32;
    loop {
        let mut remaining = size;
        let vol = volume_path(dest, n);
        let mut out = File::create(&vol)
            .map_err(|e| AppError::io(format!("无法创建分卷 {}", vol.display()), e))?;
        let mut wrote_any = false;
        while remaining > 0 {
            let want = remaining.min(buf.len() as u64) as usize;
            let read = input
                .read(&mut buf[..want])
                .map_err(|e| AppError::io("读取临时压缩包失败", e))?;
            if read == 0 {
                break;
            }
            out.write_all(&buf[..read])
                .map_err(|e| AppError::io(format!("写入分卷 {} 失败", vol.display()), e))?;
            remaining -= read as u64;
            wrote_any = true;
        }
        out.flush()?;
        drop(out);
        if wrote_any {
            volumes.push(vol.to_string_lossy().to_string());
            n += 1;
            // If the volume wasn't filled, the input is exhausted.
            if remaining > 0 {
                break;
            }
        } else {
            let _ = fs::remove_file(&vol);
            break;
        }
    }
    // Remove stale extra volumes left over from a previous larger archive.
    let mut extra = n;
    loop {
        let p = volume_path(dest, extra);
        if p.exists() {
            let _ = fs::remove_file(&p);
            extra += 1;
            if extra > n + 500 {
                break;
            }
        } else {
            break;
        }
    }
    // Remove the un-split destination file if it exists, to avoid confusion.
    if dest.exists() && dest.is_file() {
        let _ = fs::remove_file(dest);
    }
    Ok(volumes)
}

fn map_io_or_cancel(e: io::Error, context: &str, tracker: &ProgressTracker) -> AppError {
    if tracker.is_cancelled() {
        AppError::cancelled()
    } else {
        AppError::io(context, e)
    }
}

fn xz_mt_encoder<W: Write>(w: W, level: u32, threads: usize) -> Result<xz2::write::XzEncoder<W>, AppError> {
    let mut builder = xz2::stream::MtStreamBuilder::new();
    builder
        .threads(threads.max(1) as u32)
        .preset(level.min(9))
        .check(xz2::stream::Check::Crc64);
    let stream = builder
        .encoder()
        .map_err(|e| AppError::io("无法初始化 XZ 多线程压缩器", e))?;
    Ok(xz2::write::XzEncoder::new_stream(w, stream))
}

fn finish_buf(mut w: BufWriter<File>, context: &str) -> Result<(), AppError> {
    w.flush().map_err(|e| AppError::io(context, e))?;
    let f = w
        .into_inner()
        .map_err(|e| AppError::io(context, e.into_error()))?;
    let _ = f.sync_all();
    Ok(())
}

fn zip_method(name: Option<&str>) -> zip::CompressionMethod {
    match name.unwrap_or("deflate") {
        "store" => zip::CompressionMethod::Stored,
        "bzip2" => zip::CompressionMethod::Bzip2,
        "zstd" => zip::CompressionMethod::Zstd,
        _ => zip::CompressionMethod::Deflated,
    }
}

fn zip_level(method: zip::CompressionMethod, level: i32) -> Option<i64> {
    let l = level.clamp(0, 9);
    match method {
        zip::CompressionMethod::Stored => None,
        zip::CompressionMethod::Bzip2 => Some(l.clamp(1, 9) as i64),
        zip::CompressionMethod::Zstd => Some(l.clamp(1, 9) as i64),
        _ => Some(l as i64),
    }
}

fn write_zip_entries<W: Write + Seek>(
    zip: &mut zip::ZipWriter<W>,
    items: &[SourceItem],
    method_name: Option<&str>,
    level: i32,
    password: Option<&str>,
    tracker: &ProgressTracker,
) -> Result<(), AppError> {
    let method = zip_method(method_name);
    for item in items {
        tracker.check_cancel()?;
        tracker.set_current(&item.name);
        let mtime = crate::util::zip_datetime_from_unix_ms(item.mtime_ms);
        let base_opts = zip::write::SimpleFileOptions::default()
            .last_modified_time(mtime)
            .unix_permissions(item.mode & 0o777);
        if item.is_dir {
            let opts = base_opts
                .compression_method(zip::CompressionMethod::Stored);
            zip.add_directory(format!("{}/", item.name.trim_end_matches('/')), opts)
                .map_err(|e| map_io_or_cancel_zip(e, "写入 ZIP 目录条目失败", tracker))?;
            tracker.file_done();
            continue;
        }
        let opts = base_opts
            .compression_method(method)
            .compression_level(zip_level(method, level))
            .large_file(item.size >= 0xFFFF_FFFF);
        let file = File::open(&item.src)
            .map_err(|e| AppError::io(format!("无法打开 {}", item.src.display()), e))?;
        let mut reader = ProgressReader::new(file, tracker.clone());
        match password.filter(|p| !p.is_empty()) {
            Some(pw) => {
                let eopts = opts.with_aes_encryption(zip::AesMode::Aes256, pw);
                zip.start_file(item.name.clone(), eopts)
                    .map_err(|e| map_io_or_cancel_zip(e, "写入 ZIP 失败", tracker))?;
                io::copy(&mut reader, zip)
                    .map_err(|e| map_io_or_cancel(e, &format!("压缩 {} 失败", item.name), tracker))?;
            }
            None => {
                zip.start_file(item.name.clone(), opts)
                    .map_err(|e| map_io_or_cancel_zip(e, "写入 ZIP 失败", tracker))?;
                io::copy(&mut reader, zip)
                    .map_err(|e| map_io_or_cancel(e, &format!("压缩 {} 失败", item.name), tracker))?;
            }
        }
        tracker.file_done();
    }
    Ok(())
}

fn map_io_or_cancel_zip(e: zip::result::ZipError, context: &str, tracker: &ProgressTracker) -> AppError {
    if tracker.is_cancelled() {
        AppError::cancelled()
    } else {
        match e {
            zip::result::ZipError::Io(ioe) => AppError::io(context, ioe),
            other => AppError::new("ARCHIVE", format!("{}：{}", context, other)),
        }
    }
}

fn write_zip(
    temp_path: &Path,
    items: &[SourceItem],
    req: &CompressRequest,
    tracker: &ProgressTracker,
    threads: usize,
) -> Result<(), AppError> {
    let file = OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(temp_path)
        .map_err(|e| AppError::io("无法创建临时压缩包", e))?;
    let mut zip = zip::ZipWriter::new(BufWriter::new(file));
    if let Some(comment) = req.comment.as_deref() {
        let comment = comment.trim();
        if !comment.is_empty() {
            zip.set_comment(comment)
                .map_err(|e| map_io_or_cancel_zip(e, "写入 ZIP 注释失败", tracker))?;
        }
    }
    let files: Vec<&SourceItem> = items.iter().filter(|i| !i.is_dir).collect();
    let worker_count = threads.max(1).min(files.len().max(1));
    let password = req.password.as_deref().filter(|p| !p.is_empty());
    if files.len() > 1 && worker_count > 1 {
        // Parallel path: each worker compresses one file into its own tiny ZIP (real
        // progress via ProgressReader and cooperative cancellation), then the calling
        // thread appends the already-compressed entries in order with raw_copy_file.
        let method = zip_method(req.method.as_deref());
        let level = req.level;
        let tracker_ref = tracker;
        // Directories first (cheap, sequential).
        for item in items.iter().filter(|i| i.is_dir) {
            tracker.check_cancel()?;
            tracker.set_current(&item.name);
            let mtime = crate::util::zip_datetime_from_unix_ms(item.mtime_ms);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored)
                .last_modified_time(mtime)
                .unix_permissions(item.mode & 0o777);
            zip.add_directory(item.name.trim_end_matches('/').to_string() + "/", opts)
                .map_err(|e| map_io_or_cancel_zip(e, "写入 ZIP 目录条目失败", tracker))?;
            tracker.file_done();
        }
        tracker.set_current("正在多线程压缩…");
        let parent = temp_path.parent().unwrap_or_else(|| Path::new("."));
        let scratch = tempfile::Builder::new()
            .prefix(".qzip-workers-")
            .tempdir_in(parent)
            .map_err(|e| AppError::io("无法创建多线程临时目录", e))?;
        let next = AtomicUsize::new(0);
        let results: Vec<Result<tempfile::NamedTempFile, AppError>> = std::thread::scope(|scope| {
            let mut handles = Vec::new();
            for _ in 0..worker_count {
                let next_ref = &next;
                let files_ref = &files;
                let scratch_path = scratch.path();
                handles.push(scope.spawn(move || -> Vec<(usize, Result<tempfile::NamedTempFile, AppError>)> {
                    let mut out = Vec::new();
                    loop {
                        if tracker_ref.is_cancelled() {
                            break;
                        }
                        let idx = next_ref.fetch_add(1, Ordering::SeqCst);
                        if idx >= files_ref.len() {
                            break;
                        }
                        let item = files_ref[idx];
                        let res = (|| -> Result<tempfile::NamedTempFile, AppError> {
                            tracker_ref.check_cancel()?;
                            let tmp = tempfile::Builder::new()
                                .prefix("part-")
                                .tempfile_in(scratch_path)
                                .map_err(|e| AppError::io("无法创建分块临时文件", e))?;
                            {
                                let file = OpenOptions::new()
                                    .write(true)
                                    .truncate(true)
                                    .open(tmp.path())
                                    .map_err(|e| AppError::io("无法打开分块临时文件", e))?;
                                let mut part = zip::ZipWriter::new(BufWriter::new(file));
                                let mtime = crate::util::zip_datetime_from_unix_ms(item.mtime_ms);
                                let opts = zip::write::SimpleFileOptions::default()
                                    .compression_method(method)
                                    .compression_level(zip_level(method, level))
                                    .last_modified_time(mtime)
                                    .unix_permissions(item.mode & 0o777)
                                    .large_file(item.size >= 0xFFFF_FFFF);
                                let src = File::open(&item.src)
                                    .map_err(|e| AppError::io(format!("无法打开 {}", item.src.display()), e))?;
                                let mut reader = ProgressReader::new(src, tracker_ref.clone());
                                match password {
                                    Some(pw) => {
                                        let eopts = opts.with_aes_encryption(zip::AesMode::Aes256, pw);
                                        part.start_file(item.name.clone(), eopts)
                                            .map_err(|e| map_io_or_cancel_zip(e, "写入 ZIP 失败", tracker_ref))?;
                                        io::copy(&mut reader, &mut part).map_err(|e| {
                                            map_io_or_cancel(e, &format!("压缩 {} 失败", item.name), tracker_ref)
                                        })?;
                                    }
                                    None => {
                                        part.start_file(item.name.clone(), opts)
                                            .map_err(|e| map_io_or_cancel_zip(e, "写入 ZIP 失败", tracker_ref))?;
                                        io::copy(&mut reader, &mut part).map_err(|e| {
                                            map_io_or_cancel(e, &format!("压缩 {} 失败", item.name), tracker_ref)
                                        })?;
                                    }
                                }
                                let bw = part
                                    .finish()
                                    .map_err(|e| map_io_or_cancel_zip(e, "完成分块 ZIP 失败", tracker_ref))?;
                                finish_buf(bw, "写入分块 ZIP 失败")?;
                            }
                            Ok(tmp)
                        })();
                        let failed = res.is_err();
                        out.push((idx, res));
                        if failed {
                            break;
                        }
                    }
                    out
                }));
            }
            let mut all: Vec<Option<Result<tempfile::NamedTempFile, AppError>>> =
                (0..files.len()).map(|_| None).collect();
            for handle in handles {
                match handle.join() {
                    Ok(list) => {
                        for (idx, res) in list {
                            all[idx] = Some(res);
                        }
                    }
                    Err(_) => {
                        return vec![Err(AppError::new("INTERNAL", "ZIP 压缩线程异常退出"))];
                    }
                }
            }
            all.into_iter()
                .map(|slot| slot.unwrap_or_else(|| Err(AppError::cancelled())))
                .collect()
        });
        let prepared = results.into_iter().collect::<Result<Vec<_>, AppError>>()?;
        for (idx, tmp) in prepared.into_iter().enumerate() {
            if tracker.is_cancelled() {
                return Err(AppError::cancelled());
            }
            let _ = idx;
            let part_file = File::open(tmp.path()).map_err(|e| AppError::io("无法读取分块 ZIP", e))?;
            let mut part_archive =
                zip::ZipArchive::new(BufReader::new(part_file)).map_err(|e| map_io_or_cancel_zip(e, "读取分块 ZIP 失败", tracker))?;
            let entry = part_archive
                .by_index_raw(0)
                .map_err(|e| map_io_or_cancel_zip(e, "读取分块 ZIP 条目失败", tracker))?;
            zip.raw_copy_file(entry)
                .map_err(|e| map_io_or_cancel_zip(e, "合并 ZIP 条目失败", tracker))?;
            tracker.file_done();
        }
    } else {
        write_zip_entries(
            &mut zip,
            items,
            req.method.as_deref(),
            req.level,
            password,
            tracker,
        )?;
    }
    let buf = zip
        .finish()
        .map_err(|e| map_io_or_cancel_zip(e, "完成 ZIP 压缩包失败", tracker))?;
    finish_buf(buf, "写入 ZIP 压缩包失败")?;
    Ok(())
}

fn write_7z(
    temp_path: &Path,
    items: &[SourceItem],
    req: &CompressRequest,
    tracker: &ProgressTracker,
    threads: usize,
) -> Result<(), AppError> {
    let mut sz = sevenz_rust2::ArchiveWriter::create(temp_path).map_err(|e| {
        if tracker.is_cancelled() {
            AppError::cancelled()
        } else {
            map_7z_error_pub(e, false)
        }
    })?;
    let level = req.level.clamp(0, 9) as u32;
    let pw = req.password.as_deref().filter(|p| !p.is_empty());
    match pw {
        Some(pw) => {
            use sevenz_rust2::encoder_options::{AesEncoderOptions, Lzma2Options};
            use sevenz_rust2::Password;
            sz.set_encrypt_header(req.encrypt_names);
            sz.set_content_methods(vec![
                AesEncoderOptions::new(Password::new(pw)).into(),
                Lzma2Options::from_level_mt(level, threads.max(1) as u32, 1 << 19).into(),
            ]);
        }
        None => {
            use sevenz_rust2::encoder_options::Lzma2Options;
            sz.set_encrypt_header(false);
            sz.set_content_methods(vec![Lzma2Options::from_level_mt(level, threads.max(1) as u32, 1 << 19).into()]);
        }
    }
    for item in items {
        tracker.check_cancel()?;
        tracker.set_current(&item.name);
        let entry = sevenz_rust2::ArchiveEntry::from_path(&item.src, item.name.clone());
        if item.is_dir {
            sz.push_archive_entry::<ProgressReader<File>>(entry, None)
                .map_err(|e| {
                    if tracker.is_cancelled() {
                        AppError::cancelled()
                    } else {
                        map_7z_error_pub(e, false)
                    }
                })?;
        } else {
            let file = File::open(&item.src)
                .map_err(|e| AppError::io(format!("无法打开 {}", item.src.display()), e))?;
            let reader = ProgressReader::new(file, tracker.clone());
            sz.push_archive_entry(entry, Some(reader)).map_err(|e| {
                if tracker.is_cancelled() {
                    AppError::cancelled()
                } else {
                    map_7z_error_pub(e, false)
                }
            })?;
        }
        tracker.file_done();
    }
    let file = sz.finish().map_err(|e| {
        if tracker.is_cancelled() {
            AppError::cancelled()
        } else {
            AppError::io("完成 7Z 压缩包失败", e)
        }
    })?;
    let _ = file.sync_all();
    Ok(())
}

enum TarOut {
    Plain(BufWriter<File>),
    Gz(flate2::write::GzEncoder<BufWriter<File>>),
    Bz(bzip2::write::BzEncoder<BufWriter<File>>),
    Xz(xz2::write::XzEncoder<BufWriter<File>>),
    Zst(zstd::stream::write::Encoder<'static, BufWriter<File>>),
}

impl Write for TarOut {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            TarOut::Plain(w) => w.write(buf),
            TarOut::Gz(w) => w.write(buf),
            TarOut::Bz(w) => w.write(buf),
            TarOut::Xz(w) => w.write(buf),
            TarOut::Zst(w) => w.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            TarOut::Plain(w) => w.flush(),
            TarOut::Gz(w) => w.flush(),
            TarOut::Bz(w) => w.flush(),
            TarOut::Xz(w) => w.flush(),
            TarOut::Zst(w) => w.flush(),
        }
    }
}

fn finish_tar_out(out: TarOut) -> Result<(), AppError> {
    match out {
        TarOut::Plain(w) => finish_buf(w, "写入 TAR 归档失败"),
        TarOut::Gz(w) => {
            let bw = w.finish().map_err(|e| AppError::io("完成 GZIP 压缩失败", e))?;
            finish_buf(bw, "写入 TAR.GZ 失败")
        }
        TarOut::Bz(w) => {
            let bw = w.finish().map_err(|e| AppError::io("完成 BZIP2 压缩失败", e))?;
            finish_buf(bw, "写入 TAR.BZ2 失败")
        }
        TarOut::Xz(w) => {
            let bw = w.finish().map_err(|e| AppError::io("完成 XZ 压缩失败", e))?;
            finish_buf(bw, "写入 TAR.XZ 失败")
        }
        TarOut::Zst(w) => {
            let bw = w.finish().map_err(|e| AppError::io("完成 ZSTD 压缩失败", e))?;
            finish_buf(bw, "写入 TAR.ZST 失败")
        }
    }
}

fn write_tar(
    temp_path: &Path,
    format: Format,
    items: &[SourceItem],
    level: i32,
    tracker: &ProgressTracker,
    threads: usize,
) -> Result<(), AppError> {
    let bw = || -> Result<BufWriter<File>, AppError> {
        let f = OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(temp_path)
            .map_err(|e| AppError::io("无法创建临时压缩包", e))?;
        Ok(BufWriter::new(f))
    };
    let out = match format {
        Format::Tar => TarOut::Plain(bw()?),
        Format::TarGz => TarOut::Gz(flate2::write::GzEncoder::new(
            bw()?,
            flate2::Compression::new(level.clamp(0, 9) as u32),
        )),
        Format::TarBz2 => TarOut::Bz(bzip2::write::BzEncoder::new(
            bw()?,
            bzip2::Compression::new(level.clamp(1, 9) as u32),
        )),
        Format::TarXz => TarOut::Xz(xz_mt_encoder(
            bw()?,
            level.clamp(0, 9) as u32,
            threads,
        )?),
        Format::TarZst => {
            let mut enc = zstd::stream::write::Encoder::new(bw()?, level.clamp(1, 9))
                .map_err(|e| AppError::io("无法初始化 ZSTD 压缩器", e))?;
            enc.multithread(threads.max(1) as u32)
                .map_err(|e| AppError::io("无法启用 ZSTD 多线程", e))?;
            TarOut::Zst(enc)
        }
        _ => return Err(AppError::invalid("不是 TAR 系列格式")),
    };
    let mut builder = tar::Builder::new(out);
    for item in items {
        tracker.check_cancel()?;
        tracker.set_current(&item.name);
        if item.is_dir {
            builder
                .append_dir(&item.name, &item.src)
                .map_err(|e| map_io_or_cancel(e, &format!("写入目录 {} 失败", item.name), tracker))?;
            tracker.file_done();
            continue;
        }
        let meta = fs::metadata(&item.src)
            .map_err(|e| AppError::io(format!("无法读取 {}", item.src.display()), e))?;
        let mut header = tar::Header::new_gnu();
        header.set_metadata(&meta);
        header.set_size(meta.len());
        header.set_cksum();
        let file = File::open(&item.src)
            .map_err(|e| AppError::io(format!("无法打开 {}", item.src.display()), e))?;
        let reader = ProgressReader::new(file, tracker.clone());
        builder
            .append_data(&mut header, &item.name, reader)
            .map_err(|e| map_io_or_cancel(e, &format!("归档 {} 失败", item.name), tracker))?;
        tracker.file_done();
    }
    let out = builder
        .into_inner()
        .map_err(|e| map_io_or_cancel(e, "完成 TAR 归档失败", tracker))?;
    finish_tar_out(out)?;
    Ok(())
}

fn write_single(
    temp_path: &Path,
    format: Format,
    items: &[SourceItem],
    level: i32,
    tracker: &ProgressTracker,
    threads: usize,
) -> Result<(), AppError> {
    if items.len() != 1 || items[0].is_dir {
        return Err(AppError::invalid(
            "GZ、BZ2、XZ、ZST 格式一次只能压缩一个文件；多个文件请选择 ZIP、7Z 或 TAR",
        ));
    }
    let item = &items[0];
    tracker.set_files_total(1);
    tracker.set_total(item.size);
    tracker.set_current(&item.name);
    let file = File::open(&item.src)
        .map_err(|e| AppError::io(format!("无法打开 {}", item.src.display()), e))?;
    let mut reader = ProgressReader::new(file, tracker.clone());
    let open_out = || -> Result<BufWriter<File>, AppError> {
        let f = File::create(temp_path).map_err(|e| AppError::io("无法创建临时压缩文件", e))?;
        Ok(BufWriter::new(f))
    };
    let l = level.clamp(0, 9);
    match format {
        Format::Gzip => {
            let mut enc = flate2::write::GzEncoder::new(
                open_out()?,
                flate2::Compression::new(l as u32),
            );
            copy_with_progress(&mut reader, &mut enc, tracker, 128 * 1024)?;
            let bw = enc
                .finish()
                .map_err(|e| map_io_or_cancel(e, "完成 GZIP 压缩失败", tracker))?;
            finish_buf(bw, "写入 GZIP 文件失败")?;
        }
        Format::Bzip2 => {
            let mut enc = bzip2::write::BzEncoder::new(
                open_out()?,
                bzip2::Compression::new(l.clamp(1, 9) as u32),
            );
            copy_with_progress(&mut reader, &mut enc, tracker, 128 * 1024)?;
            let bw = enc
                .finish()
                .map_err(|e| map_io_or_cancel(e, "完成 BZIP2 压缩失败", tracker))?;
            finish_buf(bw, "写入 BZIP2 文件失败")?;
        }
        Format::Xz => {
            let mut enc = xz_mt_encoder(open_out()?, l as u32, threads)?;
            copy_with_progress(&mut reader, &mut enc, tracker, 128 * 1024)?;
            let bw = enc
                .finish()
                .map_err(|e| map_io_or_cancel(e, "完成 XZ 压缩失败", tracker))?;
            finish_buf(bw, "写入 XZ 文件失败")?;
        }
        Format::Zstd => {
            let mut enc = zstd::stream::write::Encoder::new(open_out()?, l.clamp(1, 9))
                .map_err(|e| AppError::io("无法初始化 ZSTD 压缩器", e))?;
            enc.multithread(threads.max(1) as u32)
                .map_err(|e| AppError::io("无法启用 ZSTD 多线程", e))?;
            copy_with_progress(&mut reader, &mut enc, tracker, 128 * 1024)?;
            let bw = enc
                .finish()
                .map_err(|e| map_io_or_cancel(e, "完成 ZSTD 压缩失败", tracker))?;
            finish_buf(bw, "写入 ZSTD 文件失败")?;
        }
        _ => return Err(AppError::invalid("不是单文件压缩格式")),
    }
    tracker.file_done();
    Ok(())
}

pub fn compress_archive(
    req: &CompressRequest,
    tracker: &ProgressTracker,
) -> Result<CompressSummary, AppError> {
    let started = Instant::now();
    let format = Format::from_key(req.format.trim())
        .ok_or_else(|| AppError::invalid("未知的压缩格式"))?;
    if !format.can_create() {
        return Err(AppError::unsupported(format!(
            "{} 格式仅支持解压，不能用于压缩；请选择 ZIP、7Z 或 TAR",
            format.label()
        )));
    }
    if req.sources.is_empty() {
        return Err(AppError::invalid("请先添加要压缩的文件或文件夹"));
    }
    let dest = req.dest.trim().to_string();
    let target = OutputTarget::new(&dest, req.split_size)?;
    let exclude = vec![absolutize(Path::new(&dest))];
    let (items, mut warnings) = collect_sources(&req.sources, &exclude, tracker)?;
    if format.is_single_stream() {
        if items.len() != 1 || items[0].is_dir {
            return Err(AppError::invalid(format!(
                "{} 格式一次只能压缩一个文件；多个文件请选择 ZIP、7Z 或 TAR",
                format.label()
            )));
        }
    }
    tracker.set_phase("正在压缩");
    let threads = cpu::recommend_threads();
    let file_count = items.iter().filter(|i| !i.is_dir).count();
    let threads_used: u32 = match format {
        Format::SevenZ | Format::TarXz | Format::TarZst | Format::Xz | Format::Zstd => threads as u32,
        Format::Zip => {
            if threads > 1 && file_count > 1 {
                threads as u32
            } else {
                1
            }
        }
        _ => 1,
    };
    let temp_path = target.temp_path().to_path_buf();
    match format {
        Format::Zip => write_zip(&temp_path, &items, req, tracker, threads)?,
        Format::SevenZ => write_7z(&temp_path, &items, req, tracker, threads)?,
        Format::Tar | Format::TarGz | Format::TarBz2 | Format::TarXz | Format::TarZst => {
            write_tar(&temp_path, format, &items, req.level, tracker, threads)?
        }
        Format::Gzip | Format::Bzip2 | Format::Xz | Format::Zstd => {
            write_single(&temp_path, format, &items, req.level, tracker, threads)?
        }
        Format::Rar => unreachable!(),
    }
    tracker.check_cancel()?;
    let output_bytes = fs::metadata(target.temp_path()).map(|m| m.len()).unwrap_or(0);
    let (output, volumes) = target.finish()?;
    if req.split_size.is_some() {
        warnings.push(format!("已生成 {} 个分卷（.001 格式）", volumes.len()));
    }
    let input_bytes: u64 = items.iter().filter(|i| !i.is_dir).map(|i| i.size).sum();
    let files = items.iter().filter(|i| !i.is_dir).count() as u64;
    let dirs = items.iter().filter(|i| i.is_dir).count() as u64;
    Ok(CompressSummary {
        output,
        volumes,
        files,
        dirs,
        input_bytes,
        output_bytes,
        elapsed_ms: started.elapsed().as_millis() as u64,
        threads: threads_used,
        format: format.key().to_string(),
        warnings,
    })
}

pub fn add_to_archive(
    req: &AddRequest,
    tracker: &ProgressTracker,
) -> Result<AddSummary, AppError> {
    let started = Instant::now();
    let det = formats::detect(&req.archive)
        .ok_or_else(|| AppError::unsupported("不支持的压缩包格式"))?;
    if det.format != Format::Zip {
        return Err(AppError::unsupported(
            "当前仅支持向 ZIP 压缩包直接添加文件；其他格式请新建压缩包",
        ));
    }
    if det.is_split {
        return Err(AppError::unsupported("分卷压缩包暂不支持直接添加文件"));
    }
    if req.sources.is_empty() {
        return Err(AppError::invalid("请选择要添加的文件或文件夹"));
    }
    let archive_path = absolutize(Path::new(&req.archive));
    if !archive_path.is_file() {
        return Err(AppError::new("NOT_FOUND", "找不到要修改的压缩包"));
    }
    // Collect sources before creating the temp copy so it can't be picked up.
    let (items, warnings) = collect_sources(&req.sources, &[archive_path.clone()], tracker)?;
    let parent = archive_path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let temp = tempfile::Builder::new()
        .prefix(".qingzip-add-")
        .tempfile_in(&parent)
        .map_err(|e| AppError::io("无法创建临时文件", e))?;
    fs::copy(&archive_path, temp.path())
        .map_err(|e| AppError::io("复制压缩包失败（请检查磁盘空间与权限）", e))?;
    tracker.set_phase("正在添加");
    {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(temp.path())
            .map_err(|e| AppError::io("无法打开临时压缩包", e))?;
        let mut zip = zip::ZipWriter::new_append(file)
            .map_err(|e| map_io_or_cancel_zip(e, "无法追加到 ZIP 压缩包", tracker))?;
        write_zip_entries(
            &mut zip,
            &items,
            req.method.as_deref(),
            req.level,
            req.password.as_deref().filter(|p| !p.is_empty()),
            tracker,
        )?;
        let mut file = zip
            .finish()
            .map_err(|e| map_io_or_cancel_zip(e, "完成 ZIP 压缩包失败", tracker))?;
        file.flush()
            .map_err(|e| AppError::io("写入 ZIP 压缩包失败", e))?;
        let _ = file.sync_all();
    }
    tracker.check_cancel()?;
    temp.persist(&archive_path)
        .map_err(|e| AppError::io("替换压缩包失败", e.error))?;
    let added_bytes: u64 = items.iter().filter(|i| !i.is_dir).map(|i| i.size).sum();
    Ok(AddSummary {
        output: req.archive.clone(),
        added_files: items.iter().filter(|i| !i.is_dir).count() as u64,
        added_dirs: items.iter().filter(|i| i.is_dir).count() as u64,
        added_bytes,
        elapsed_ms: started.elapsed().as_millis() as u64,
        warnings,
    })
}
