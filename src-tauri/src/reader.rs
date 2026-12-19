use crate::error::AppError;
use crate::formats::{self, Format};
use crate::model::*;
use crate::progress::{drain_reader, ProgressTracker};
use crate::util::*;
use base64::Engine as _;
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::SystemTime;

struct MaterializedSource {
    actual: PathBuf,
    volumes: Vec<PathBuf>,
    archive_size: u64,
    _temp: Option<tempfile::TempDir>,
}

fn split_prefix(path: &str) -> Result<String, AppError> {
    let lower = path.to_lowercase();
    if !lower.ends_with(".001") {
        return Err(AppError::new(
            "INVALID",
            "分卷压缩包请从 .001 文件打开",
        ));
    }
    Ok(path[..path.len() - 4].to_string())
}

fn materialize(path: &str, is_split: bool) -> Result<MaterializedSource, AppError> {
    let p = PathBuf::from(path);
    if !p.exists() {
        return Err(AppError::new("NOT_FOUND", format!("找不到文件：{}", path)));
    }
    if !is_split {
        let archive_size = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        return Ok(MaterializedSource {
            actual: p,
            volumes: vec![PathBuf::from(path)],
            archive_size,
            _temp: None,
        });
    }
    let prefix = split_prefix(path)?;
    let mut volumes = Vec::new();
    for i in 1..=9999u32 {
        let candidate = PathBuf::from(format!("{}.{:03}", prefix, i));
        if !candidate.exists() {
            break;
        }
        volumes.push(candidate);
    }
    if volumes.is_empty() {
        return Err(AppError::new("NOT_FOUND", "未找到分卷文件"));
    }
    let temp = tempfile::Builder::new()
        .prefix("qingzip-join-")
        .tempdir()
        .map_err(|e| AppError::io("无法创建临时目录", e))?;
    let joined = temp.path().join("joined.archive");
    let mut out = File::create(&joined)?;
    let mut archive_size = 0u64;
    for v in &volumes {
        let mut f = File::open(v).map_err(|e| AppError::io(format!("无法打开分卷 {}", v.display()), e))?;
        archive_size += f.metadata().map(|m| m.len()).unwrap_or(0);
        io::copy(&mut f, &mut out).map_err(|e| AppError::io(format!("读取分卷 {} 失败", v.display()), e))?;
    }
    out.flush()?;
    drop(out);
    Ok(MaterializedSource {
        actual: joined,
        volumes,
        archive_size,
        _temp: Some(temp),
    })
}

fn decode_zip_name(raw: &[u8]) -> String {
    match std::str::from_utf8(raw) {
        Ok(s) => s.to_string(),
        Err(_) => {
            let (cow, _, _) = encoding_rs::GB18030.decode(raw);
            cow.into_owned()
        }
    }
}

fn human_method(debug_name: &str) -> String {
    match debug_name {
        "Stored" => "Store".to_string(),
        "Deflated" => "Deflate".to_string(),
        "Bzip2" => "BZip2".to_string(),
        "Zstd" => "Zstandard".to_string(),
        "Lzma" => "LZMA".to_string(),
        "Xz" => "XZ".to_string(),
        "Aes" => "AES".to_string(),
        other => other.to_string(),
    }
}

fn zip_pw(password: Option<&str>) -> Option<&str> {
    password.filter(|p| !p.is_empty())
}

fn map_zip_error(e: zip::result::ZipError, had_password: bool) -> AppError {
    use zip::result::ZipError as Z;
    match e {
        Z::InvalidPassword => AppError::bad_password(),
        Z::UnsupportedArchive(msg) if msg == Z::PASSWORD_REQUIRED => AppError::need_password(),
        Z::UnsupportedArchive(msg) => AppError::unsupported(format!("不支持的 ZIP 特性：{}", msg)),
        Z::CompressionMethodNotSupported(id) => {
            AppError::unsupported(format!("不支持的 ZIP 压缩算法（method {}）", id))
        }
        Z::InvalidArchive(msg) => AppError::archive(format!("ZIP 压缩包已损坏：{}", msg)),
        Z::FileNotFound => AppError::new("NOT_FOUND", "压缩包中找不到指定条目"),
        Z::DecompressedSizeLimitExceeded { .. } | Z::DecompressedSizeUnknown => {
            AppError::archive("ZIP 压缩包数据异常")
        }
        Z::Io(err) => {
            if had_password
                && matches!(
                    err.kind(),
                    io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput | io::ErrorKind::Other
                )
            {
                AppError::bad_password()
            } else {
                AppError::io("读取 ZIP 压缩包失败", err)
            }
        }
        _ => AppError::archive("ZIP 压缩包处理失败"),
    }
}

fn pw7(password: Option<&str>) -> sevenz_rust2::Password {
    match zip_pw(password) {
        Some(p) => sevenz_rust2::Password::new(p),
        None => sevenz_rust2::Password::empty(),
    }
}

fn map_7z_error(e: sevenz_rust2::Error, had_password: bool) -> AppError {
    use sevenz_rust2::Error as E;
    match e {
        E::PasswordRequired => AppError::need_password(),
        E::MaybeBadPassword(_) => AppError::bad_password(),
        E::ChecksumVerificationFailed | E::NextHeaderCrcMismatch => {
            if had_password {
                AppError::bad_password()
            } else {
                AppError::archive("7Z 压缩包校验失败，文件可能已损坏")
            }
        }
        E::UnsupportedCompressionMethod(m) => {
            AppError::unsupported(format!("不支持的 7Z 压缩算法：{}", m))
        }
        E::BadSignature(_) | E::UnsupportedVersion { .. } => {
            AppError::archive("不是有效的 7Z 压缩包，或文件已损坏")
        }
        E::FileNotFound => AppError::new("NOT_FOUND", "压缩包中找不到指定条目"),
        E::BadTerminatedStreamsInfo(_)
        | E::BadTerminatedUnpackInfo
        | E::BadTerminatedPackInfo(_)
        | E::BadTerminatedSubStreamsInfo
        | E::BadTerminatedHeader(_) => AppError::archive("7Z 压缩包结构损坏"),
        E::FileOpen(err, name) => AppError::io(format!("无法打开 {}", name), err),
        E::Io(err, msg) => {
            if had_password
                && matches!(
                    err.kind(),
                    io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput | io::ErrorKind::Other
                )
            {
                AppError::bad_password()
            } else if msg.is_empty() {
                AppError::io("读取 7Z 压缩包失败", err)
            } else {
                AppError::new("ARCHIVE", format!("7Z 处理失败：{}（{}）", msg, err))
            }
        }
        E::ExternalUnsupported => AppError::unsupported("7Z 使用了外部压缩器，暂不支持"),
        E::MaxMemLimited { .. } => AppError::unsupported("7Z 压缩包需要的内存超出限制"),
        E::Unsupported(msg) => AppError::unsupported(format!("不支持的 7Z 特性：{}", msg)),
        E::Other(msg) => AppError::archive(format!("7Z 处理失败：{}", msg)),
    }
}

pub fn map_7z_error_pub(e: sevenz_rust2::Error, had_password: bool) -> AppError {
    map_7z_error(e, had_password)
}

fn map_rar_error(e: unrar::error::UnrarError, had_password: bool) -> AppError {
    use unrar::error::Code;
    match e.code {
        Code::MissingPassword => AppError::need_password(),
        Code::BadPassword => AppError::bad_password(),
        Code::BadData if had_password => AppError::bad_password(),
        Code::BadData => AppError::archive("RAR 压缩包数据损坏或密码不正确"),
        Code::BadArchive | Code::UnknownFormat => {
            AppError::archive("RAR 压缩包已损坏或格式不受支持")
        }
        Code::EOpen => AppError::io("无法打开 RAR 压缩包（分卷可能不完整）", e),
        Code::ECreate => AppError::io("无法创建解压文件", e),
        Code::EWrite | Code::ERead | Code::EClose => AppError::io("RAR 解压读写失败", e),
        Code::NoMemory | Code::SmallBuf => AppError::archive("解压 RAR 时内存或缓冲区不足"),
        _ => AppError::archive(format!("RAR 解压失败：{}", e)),
    }
}

struct RawEntry {
    raw_index: Option<usize>,
    path: String,
    is_dir: bool,
    size: u64,
    size_known: bool,
    compressed_size: u64,
    modified_ms: Option<i64>,
    crc32: Option<u32>,
    method: Option<String>,
    encrypted: bool,
    implicit: bool,
}

struct RawListing {
    entries: Vec<RawEntry>,
    comment: Option<String>,
    encrypted: bool,
    methods: Vec<String>,
    warnings: Vec<String>,
    raw_count: u64,
    per_entry_compressed: bool,
}

fn zip7_method(block: &sevenz_rust2::Block) -> Option<String> {
    let mut best: Option<String> = None;
    for coder in &block.coders {
        if let Some(m) = sevenz_rust2::EncoderMethod::by_id(coder.encoder_method_id()) {
            let name = m.name();
            let display = match name {
                "AES256_SHA256" => "AES-256".to_string(),
                "LZMA2" => "LZMA2".to_string(),
                "LZMA" => "LZMA".to_string(),
                "BZIP2" => "BZip2".to_string(),
                "ZSTD" => "Zstandard".to_string(),
                "DEFLATE" => "Deflate".to_string(),
                "COPY" => "Store".to_string(),
                "PPMD" => "PPMd".to_string(),
                "BROTLI" => "Brotli".to_string(),
                "LZ4" => "LZ4".to_string(),
                other => other.to_string(),
            };
            if display == "AES-256" {
                continue;
            }
            if name.contains("BCJ") || name == "DELTA_FILTER" {
                continue;
            }
            best = Some(display);
            break;
        }
    }
    best
}

fn list_zip(actual: &Path) -> Result<RawListing, AppError> {
    let file = File::open(actual).map_err(|e| AppError::io("无法打开 ZIP 压缩包", e))?;
    let mut archive = zip::ZipArchive::new(BufReader::new(file))
        .map_err(|e| map_zip_error(e, false))?;
    let raw_comment = archive.comment().to_vec();
    let comment = if raw_comment.is_empty() {
        None
    } else {
        let s = String::from_utf8_lossy(&raw_comment).trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    };
    let mut entries = Vec::new();
    let mut methods = Vec::new();
    let mut warnings = Vec::new();
    let mut suspicious = 0u64;
    let len = archive.len();
    for i in 0..len {
        let f = archive
            .by_index_raw(i)
            .map_err(|e| map_zip_error(e, false))?;
        let raw_name = decode_zip_name(f.name_raw());
        let (norm, bad) = normalize_entry_path(&raw_name);
        if bad {
            suspicious += 1;
        }
        if norm.is_empty() {
            continue;
        }
        let is_dir = f.is_dir() || raw_name.ends_with('/') || raw_name.ends_with('\\');
        let modified_ms = f.last_modified().map(|d| zip_datetime_to_unix_ms(&d));
        let method = human_method(&format!("{:?}", f.compression()));
        if !is_dir {
            methods.push(method.clone());
        }
        entries.push(RawEntry {
            raw_index: Some(i),
            path: norm,
            is_dir,
            size: if is_dir { 0 } else { f.size() },
            size_known: true,
            compressed_size: if is_dir { 0 } else { f.compressed_size() },
            modified_ms,
            crc32: if is_dir { None } else { Some(f.crc32()) },
            method: if is_dir { None } else { Some(method) },
            encrypted: f.encrypted(),
            implicit: false,
        });
    }
    if suspicious > 0 {
        warnings.push(format!("已规范化 {} 个包含不安全路径的条目", suspicious));
    }
    Ok(RawListing {
        entries,
        comment,
        encrypted: false,
        methods,
        warnings,
        raw_count: len as u64,
        per_entry_compressed: true,
    })
}

fn list_7z(actual: &Path, password: Option<&str>) -> Result<RawListing, AppError> {
    let had_pw = zip_pw(password).is_some();
    let reader = sevenz_rust2::ArchiveReader::open(actual, pw7(password))
        .map_err(|e| map_7z_error(e, had_pw))?;
    let archive = reader.archive();
    let mut methods = Vec::new();
    let mut block_methods: Vec<Option<String>> = Vec::with_capacity(archive.blocks.len());
    let mut encrypted = false;
    for block in &archive.blocks {
        let m = zip7_method(block);
        let uses_aes = block.coders.iter().any(|c| {
            sevenz_rust2::EncoderMethod::by_id(c.encoder_method_id())
                .map(|m| m.name() == "AES256_SHA256")
                .unwrap_or(false)
        });
        if uses_aes {
            encrypted = true;
        }
        if let Some(name) = &m {
            methods.push(name.clone());
        }
        block_methods.push(m);
    }
    let mut entries = Vec::new();
    let mut warnings = Vec::new();
    let mut suspicious = 0u64;
    for (idx, f) in archive.files.iter().enumerate() {
        let (norm, bad) = normalize_entry_path(&f.name);
        if bad {
            suspicious += 1;
        }
        if norm.is_empty() {
            continue;
        }
        let is_dir = f.is_directory;
        let block_idx = archive.stream_map.file_block_index.get(idx).cloned().flatten();
        let method = if is_dir {
            None
        } else {
            block_idx
                .and_then(|b| block_methods.get(b).cloned().flatten())
                .or_else(|| Some("LZMA2".to_string()))
        };
        let modified_ms = if f.has_last_modified_date {
            Some(system_time_to_unix_ms(SystemTime::from(f.last_modified_date)))
        } else {
            None
        };
        entries.push(RawEntry {
            raw_index: Some(idx),
            path: norm,
            is_dir,
            size: if is_dir { 0 } else { f.size },
            size_known: true,
            compressed_size: if is_dir { 0 } else { f.compressed_size },
            modified_ms,
            crc32: if f.has_crc && !is_dir { Some(f.crc as u32) } else { None },
            method,
            encrypted: false,
            implicit: false,
        });
    }
    if suspicious > 0 {
        warnings.push(format!("已规范化 {} 个包含不安全路径的条目", suspicious));
    }
    if encrypted || (had_pw && !archive.files.is_empty()) {
        encrypted = true;
    }
    if !had_pw && entries.iter().any(|e| e.encrypted) {
        encrypted = true;
    }
    Ok(RawListing {
        entries,
        comment: None,
        encrypted,
        methods,
        warnings,
        raw_count: archive.files.len() as u64,
        per_entry_compressed: true,
    })
}

fn list_rar(actual: &Path, password: Option<&str>) -> Result<RawListing, AppError> {
    let had_pw = zip_pw(password).is_some();
    let mut warnings = Vec::new();
    let mut entries = Vec::new();
    let mut suspicious = 0u64;
    let header_encrypted: bool;
    let mut raw_count = 0u64;
    {
        let opened = match zip_pw(password) {
            Some(p) => unrar::Archive::with_password(actual, &p).open_for_listing(),
            None => unrar::Archive::new(actual).open_for_listing(),
        };
        let iter = opened.map_err(|e| map_rar_error(e, had_pw))?;
        header_encrypted = iter.has_encrypted_headers();
        let mut idx = 0usize;
        for item in iter {
            let header = item.map_err(|e| map_rar_error(e, had_pw))?;
            raw_count += 1;
            let raw_name = header.filename.to_string_lossy().to_string();
            let (norm, bad) = normalize_entry_path(&raw_name);
            if bad {
                suspicious += 1;
            }
            if norm.is_empty() {
                idx += 1;
                continue;
            }
            let is_dir = header.is_directory();
            entries.push(RawEntry {
                raw_index: Some(idx),
                path: norm,
                is_dir,
                size: if is_dir { 0 } else { header.unpacked_size },
                size_known: true,
                compressed_size: 0,
                modified_ms: dos_datetime_to_unix_ms(header.file_time),
                crc32: if is_dir { None } else { Some(header.file_crc) },
                method: if is_dir {
                    None
                } else {
                    Some(match header.method {
                        0x30 => "Store".to_string(),
                        _ => "RAR".to_string(),
                    })
                },
                encrypted: header.is_encrypted() || header_encrypted,
                implicit: false,
            });
            idx += 1;
        }
    }
    if suspicious > 0 {
        warnings.push(format!("已规范化 {} 个包含不安全路径的条目", suspicious));
    }
    Ok(RawListing {
        entries,
        comment: None,
        encrypted: header_encrypted || had_pw,
        methods: vec!["RAR".to_string()],
        warnings,
        raw_count,
        per_entry_compressed: false,
    })
}

fn open_tar_reader(actual: &Path, format: Format) -> Result<Box<dyn Read>, AppError> {
    let file = File::open(actual).map_err(|e| AppError::io("无法打开压缩包", e))?;
    let reader: Box<dyn Read> = match format {
        Format::Tar => Box::new(BufReader::new(file)),
        Format::TarGz => Box::new(flate2::read::MultiGzDecoder::new(BufReader::new(file))),
        Format::TarBz2 => Box::new(bzip2::read::MultiBzDecoder::new(BufReader::new(file))),
        Format::TarXz => Box::new(xz2::read::XzDecoder::new_multi_decoder(BufReader::new(file))),
        Format::TarZst => Box::new(
            zstd::stream::read::Decoder::new(BufReader::new(file))
                .map_err(|e| AppError::archive(format!("无法初始化解压器：{}", e)))?,
        ),
        _ => return Err(AppError::invalid("不是 TAR 系列格式")),
    };
    Ok(reader)
}

fn list_tar(actual: &Path, format: Format) -> Result<RawListing, AppError> {
    let reader = open_tar_reader(actual, format)?;
    let mut archive = tar::Archive::new(reader);
    let iter = archive
        .entries()
        .map_err(|e| AppError::archive(format!("TAR 压缩包已损坏：{}", e)))?;
    let mut entries = Vec::new();
    let mut warnings = Vec::new();
    let mut suspicious = 0u64;
    let mut raw_count = 0u64;
    for item in iter {
        let entry = item.map_err(|e| AppError::archive(format!("TAR 压缩包数据损坏：{}", e)))?;
        raw_count += 1;
        let raw_name = String::from_utf8_lossy(&entry.path_bytes()).to_string();
        let (norm, bad) = normalize_entry_path(&raw_name);
        if bad {
            suspicious += 1;
        }
        if norm.is_empty() {
            continue;
        }
        let etype = entry.header().entry_type();
        let is_dir = etype.is_dir();
        let is_link = etype.is_symlink() || etype.is_hard_link();
        let size = if is_dir || is_link {
            0
        } else {
            entry.header().size().unwrap_or(0)
        };
        let modified_ms = entry.header().mtime().ok().map(|s| (s as i64) * 1000);
        entries.push(RawEntry {
            raw_index: None,
            path: norm,
            is_dir,
            size,
            size_known: true,
            compressed_size: 0,
            modified_ms,
            crc32: None,
            method: if is_dir {
                None
            } else {
                Some(format.label().to_string())
            },
            encrypted: false,
            implicit: false,
        });
    }
    if suspicious > 0 {
        warnings.push(format!("已规范化 {} 个包含不安全路径的条目", suspicious));
    }
    Ok(RawListing {
        entries,
        comment: None,
        encrypted: false,
        methods: vec![format.label().to_string()],
        warnings,
        raw_count,
        per_entry_compressed: false,
    })
}

fn gzip_isize(actual: &Path) -> Option<u64> {
    let mut f = File::open(actual).ok()?;
    let len = f.metadata().ok()?.len();
    if len < 4 {
        return None;
    }
    use std::io::{Seek, SeekFrom};
    f.seek(SeekFrom::End(-4)).ok()?;
    let mut buf = [0u8; 4];
    f.read_exact(&mut buf).ok()?;
    Some(u32::from_le_bytes(buf) as u64)
}

fn list_single(
    actual: &Path,
    display: &str,
    format: Format,
    archive_size: u64,
    volume_first: &Path,
) -> RawListing {
    let base_name = formats::strip_extension(&formats::file_name_of(display));
    let file_name = formats::file_name_of(display);
    let entry_name = if base_name != file_name && !base_name.is_empty() {
        base_name
    } else {
        format!("{}.out", file_name)
    };
    let (size, size_known) = match format {
        Format::Gzip => match gzip_isize(actual) {
            Some(s) => (s, true),
            None => (0, false),
        },
        _ => (0, false),
    };
    let modified_ms = fs::metadata(volume_first)
        .ok()
        .and_then(|m| m.modified().ok())
        .map(system_time_to_unix_ms);
    RawListing {
        entries: vec![RawEntry {
            raw_index: Some(0),
            path: entry_name,
            is_dir: false,
            size,
            size_known,
            compressed_size: archive_size,
            modified_ms,
            crc32: None,
            method: Some(format.label().to_string()),
            encrypted: false,
            implicit: false,
        }],
        comment: None,
        encrypted: false,
        methods: vec![format.label().to_string()],
        warnings: Vec::new(),
        raw_count: 1,
        per_entry_compressed: true,
    }
}

fn build_listing(
    display_path: &str,
    format: Format,
    raw: RawListing,
    archive_size: u64,
    volumes: Vec<String>,
    is_split: bool,
) -> ArchiveListing {
    let raw_count = raw.raw_count;
    let mut dir_paths: HashSet<String> = HashSet::new();
    let mut known_paths: HashSet<String> = HashSet::new();
    for e in &raw.entries {
        known_paths.insert(e.path.clone());
        if e.is_dir {
            dir_paths.insert(e.path.clone());
        }
    }
    // Add implicit parent directories.
    let explicit_paths: Vec<String> = raw.entries.iter().map(|e| e.path.clone()).collect();
    for p in &explicit_paths {
        let mut parent = parent_of(p);
        while !parent.is_empty() {
            if dir_paths.insert(parent.clone()) && !known_paths.contains(&parent) {
                known_paths.insert(parent.clone());
            }
            parent = parent_of(&parent);
        }
    }

    let mut map: BTreeMap<String, ArchiveEntryInfo> = BTreeMap::new();
    for d in &dir_paths {
        map.insert(
            d.clone(),
            ArchiveEntryInfo {
                path: d.clone(),
                name: name_of(d),
                parent: parent_of(d),
                is_dir: true,
                size: 0,
                size_known: true,
                compressed_size: 0,
                modified_ms: None,
                crc32: None,
                method: None,
                encrypted: false,
                raw_index: None,
                implicit: true,
            },
        );
    }
    let mut encrypted_any = raw.encrypted;
    for e in raw.entries {
        if e.is_dir || dir_paths.contains(&e.path) {
            // Explicit directory metadata overrides implicit directory.
            if e.is_dir {
                encrypted_any |= e.encrypted;
                map.insert(
                    e.path.clone(),
                    ArchiveEntryInfo {
                        name: name_of(&e.path),
                        parent: parent_of(&e.path),
                        path: e.path,
                        is_dir: true,
                        size: 0,
                        size_known: true,
                        compressed_size: 0,
                        modified_ms: e.modified_ms,
                        crc32: None,
                        method: None,
                        encrypted: e.encrypted,
                        raw_index: e.raw_index,
                        implicit: e.implicit,
                    },
                );
            }
            continue;
        }
        encrypted_any |= e.encrypted;
        map.insert(
            e.path.clone(),
            ArchiveEntryInfo {
                name: name_of(&e.path),
                parent: parent_of(&e.path),
                path: e.path,
                is_dir: false,
                size: e.size,
                size_known: e.size_known,
                compressed_size: e.compressed_size,
                modified_ms: e.modified_ms,
                crc32: e.crc32,
                method: e.method,
                encrypted: e.encrypted,
                raw_index: e.raw_index,
                implicit: false,
            },
        );
    }

    let entries: Vec<ArchiveEntryInfo> = map.into_values().collect();
    let mut total_files = 0u64;
    let mut total_dirs = 0u64;
    let mut total_size = 0u64;
    let mut per_entry_compressed = 0u64;
    for e in &entries {
        if e.is_dir {
            total_dirs += 1;
        } else {
            total_files += 1;
            total_size += e.size;
            per_entry_compressed += e.compressed_size;
        }
    }
    let total_compressed = if raw.per_entry_compressed && per_entry_compressed > 0 {
        per_entry_compressed
    } else {
        archive_size
    };
    let ratio = if total_size > 0 {
        total_compressed as f64 / total_size as f64
    } else {
        0.0
    };
    let mut methods: Vec<String> = Vec::new();
    for m in raw.methods {
        if !m.is_empty() && !methods.contains(&m) {
            methods.push(m);
        }
    }
    ArchiveListing {
        path: display_path.to_string(),
        name: formats::file_name_of(display_path),
        format: format.key().to_string(),
        format_label: format.label().to_string(),
        entries,
        total_files,
        total_dirs,
        total_size,
        total_compressed,
        compressed_known: raw.per_entry_compressed,
        archive_size,
        ratio: (ratio * 10000.0).round() / 10000.0,
        comment: raw.comment,
        encrypted: encrypted_any,
        is_split,
        volumes,
        methods,
        warnings: raw.warnings,
        entry_count_raw: raw_count,
    }
}

pub fn list_archive(path: &str, password: Option<&str>) -> Result<ArchiveListing, AppError> {
    let det = formats::detect(path).ok_or_else(|| {
        AppError::unsupported("不支持的压缩包格式（支持 ZIP、7Z、RAR、TAR、GZ、BZ2、XZ、ZST）")
    })?;
    let src = materialize(path, det.is_split)?;
    let volume_names: Vec<String> = src
        .volumes
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    let raw = match det.format {
        Format::Zip => list_zip(&src.actual)?,
        Format::SevenZ => list_7z(&src.actual, password)?,
        Format::Rar => list_rar(&src.actual, password)?,
        Format::Tar | Format::TarGz | Format::TarBz2 | Format::TarXz | Format::TarZst => {
            list_tar(&src.actual, det.format)?
        }
        Format::Gzip | Format::Bzip2 | Format::Xz | Format::Zstd => list_single(
            &src.actual,
            path,
            det.format,
            src.archive_size,
            &src.volumes[0],
        ),
    };
    Ok(build_listing(
        path,
        det.format,
        raw,
        src.archive_size,
        volume_names,
        det.is_split,
    ))
}

struct ExtractCtx<'a> {
    tracker: &'a ProgressTracker,
    dest: Option<&'a Path>,
    selected: &'a [String],
    policy: &'a str,
    had_password: bool,
    summary: ExtractSummary,
}

impl<'a> ExtractCtx<'a> {
    fn wants(&self, rel: &str) -> bool {
        selection_matches(self.selected, rel)
    }

    fn ensure_dir(&mut self, rel: &str) -> Result<(), AppError> {
        if rel.is_empty() {
            return Ok(());
        }
        if let Some(dest) = self.dest {
            let target = safe_join(dest, rel)?;
            if target.exists() {
                if target.is_dir() {
                    self.summary.dirs += 1;
                    return Ok(());
                }
                match self.policy {
                    "skip" => {
                        self.summary.skipped += 1;
                        return Ok(());
                    }
                    "rename" => {
                        if let Some(alt) = resolve_conflict(dest, rel, "rename", true)? {
                            fs::create_dir_all(&alt)
                                .map_err(|e| AppError::io("无法创建文件夹", e))?;
                            self.summary.dirs += 1;
                        } else {
                            self.summary.skipped += 1;
                        }
                        return Ok(());
                    }
                    _ => {
                        return Err(AppError::io(
                            "无法创建文件夹：同名文件已存在",
                            target.display(),
                        ));
                    }
                }
            }
            fs::create_dir_all(&target).map_err(|e| AppError::io("无法创建文件夹", e))?;
        }
        self.summary.dirs += 1;
        Ok(())
    }

    fn process_file<R: Read + ?Sized>(
        &mut self,
        reader: &mut R,
        rel: &str,
        mode: Option<u32>,
        mtime_ms: Option<i64>,
        encrypted: bool,
    ) -> Result<(), AppError> {
        // Test mode: stream to sink and verify checksums.
        if self.dest.is_none() {
            let mut sink = io::sink();
            let mut buf = vec![0u8; 256 * 1024];
            let mut total = 0u64;
            loop {
                self.tracker.check_cancel()?;
                let n = reader.read(&mut buf).map_err(|e| {
                    if encrypted && self.had_password {
                        AppError::bad_password()
                    } else {
                        AppError::archive(format!("解压「{}」失败：{}", rel, e))
                    }
                })?;
                if n == 0 {
                    break;
                }
                sink.write_all(&buf[..n])?;
                self.tracker.advance(n as u64);
                total += n as u64;
            }
            self.summary.files += 1;
            self.summary.bytes += total;
            self.tracker.file_done();
            return Ok(());
        }
        let dest = self.dest.unwrap();
        let target = match resolve_conflict(dest, rel, self.policy, false)? {
            Some(t) => t,
            None => {
                let drained = drain_reader(reader, self.tracker)?;
                self.tracker.advance(drained);
                self.summary.skipped += 1;
                return Ok(());
            }
        };
        if target.exists() && target.is_dir() {
            return Err(AppError::io(
                "无法写入文件：目标位置已存在同名文件夹",
                target.display(),
            ));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| AppError::io("无法创建文件夹", e))?;
        }
        let mut out = File::create(&target)
            .map_err(|e| AppError::io(format!("无法创建文件 {}", target.display()), e))?;
        let mut buf = vec![0u8; 256 * 1024];
        let mut written = 0u64;
        let result: Result<u64, AppError> = (|| {
            loop {
                self.tracker.check_cancel()?;
                let n = reader.read(&mut buf).map_err(|e| {
                    if encrypted && self.had_password {
                        AppError::bad_password()
                    } else {
                        AppError::archive(format!("解压「{}」失败：{}", rel, e))
                    }
                })?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n])
                    .map_err(|e| AppError::io(format!("写入 {} 失败", target.display()), e))?;
                self.tracker.advance(n as u64);
                written += n as u64;
            }
            Ok(written)
        })();
        drop(out);
        let written = match result {
            Ok(w) => w,
            Err(e) => {
                let _ = fs::remove_file(&target);
                return Err(e);
            }
        };
        apply_metadata(&target, mode, mtime_ms);
        self.summary.files += 1;
        self.summary.bytes += written;
        self.tracker.file_done();
        Ok(())
    }

    fn process_symlink(&mut self, rel: &str, link: &str) -> Result<(), AppError> {
        if self.dest.is_none() {
            self.summary.links += 1;
            self.summary.files += 1;
            return Ok(());
        }
        if !symlink_stays_inside(&parent_of(rel), link) {
            self.summary.skipped += 1;
            return Ok(());
        }
        let dest = self.dest.unwrap();
        let target = match resolve_conflict(dest, rel, self.policy, false)? {
            Some(t) => t,
            None => {
                self.summary.skipped += 1;
                return Ok(());
            }
        };
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| AppError::io("无法创建文件夹", e))?;
        }
        if target.exists() || target.symlink_metadata().is_ok() {
            if self.policy != "overwrite" {
                self.summary.skipped += 1;
                return Ok(());
            }
            let _ = fs::remove_file(&target);
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(link, &target)
            .map_err(|e| AppError::io("无法创建符号链接", e))?;
        self.summary.links += 1;
        self.summary.files += 1;
        self.tracker.file_done();
        Ok(())
    }

    fn process_hardlink(&mut self, rel: &str, link: &str) -> Result<(), AppError> {
        if self.dest.is_none() {
            self.summary.links += 1;
            self.summary.files += 1;
            return Ok(());
        }
        if link.starts_with('/') || link.contains("..") {
            self.summary.skipped += 1;
            return Ok(());
        }
        let dest = self.dest.unwrap();
        let (link_rel, _) = normalize_entry_path(link);
        let source = safe_join(dest, &link_rel)?;
        if !source.is_file() {
            self.summary.skipped += 1;
            return Ok(());
        }
        let target = match resolve_conflict(dest, rel, self.policy, false)? {
            Some(t) => t,
            None => {
                self.summary.skipped += 1;
                return Ok(());
            }
        };
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| AppError::io("无法创建文件夹", e))?;
        }
        if target.exists() {
            let _ = fs::remove_file(&target);
        }
        if fs::hard_link(&source, &target).is_ok() {
            self.summary.links += 1;
            self.summary.files += 1;
        } else {
            self.summary.skipped += 1;
        }
        self.tracker.file_done();
        Ok(())
    }
}

fn symlink_stays_inside(parent_rel: &str, link: &str) -> bool {
    if link.starts_with('/') || link.is_empty() {
        return false;
    }
    let mut depth = parent_rel.split('/').filter(|s| !s.is_empty()).count() as i32;
    for part in link.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => depth += 1,
        }
    }
    true
}

#[allow(deprecated)]
fn apply_metadata(path: &Path, mode: Option<u32>, mtime_ms: Option<i64>) {
    #[cfg(unix)]
    if let Some(m) = mode {
        use std::os::unix::fs::PermissionsExt;
        let perms = m & 0o777;
        if perms != 0 {
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(perms));
        }
    }
    let _ = mode;
    if let Some(ms) = mtime_ms {
        let t = filetime::FileTime::from_unix_time(ms.div_euclid(1000), (ms.rem_euclid(1000) as u32) * 1_000_000);
        let _ = filetime::set_file_mtime(path, t);
    }
}

fn extract_zip(
    src: &MaterializedSource,
    ctx: &mut ExtractCtx,
    password: Option<&str>,
) -> Result<(), AppError> {
    let file = File::open(&src.actual).map_err(|e| AppError::io("无法打开 ZIP 压缩包", e))?;
    let mut archive =
        zip::ZipArchive::new(BufReader::new(file)).map_err(|e| map_zip_error(e, ctx.had_password))?;
    let len = archive.len();
    let pw = zip_pw(password);
    for i in 0..len {
        ctx.tracker.check_cancel()?;
        let (rel, is_dir, encrypted, mode, mtime_ms, name) = {
            let f = archive
                .by_index_raw(i)
                .map_err(|e| map_zip_error(e, ctx.had_password))?;
            let raw_name = decode_zip_name(f.name_raw());
            let (rel, _) = normalize_entry_path(&raw_name);
            let is_dir = f.is_dir() || raw_name.ends_with('/') || raw_name.ends_with('\\');
            (
                rel,
                is_dir,
                f.encrypted(),
                f.unix_mode(),
                f.last_modified().map(|d| zip_datetime_to_unix_ms(&d)),
                raw_name,
            )
        };
        if rel.is_empty() {
            continue;
        }
        if !ctx.wants(&rel) {
            continue;
        }
        ctx.tracker.set_current(&rel);
        if is_dir {
            ctx.ensure_dir(&rel)?;
            continue;
        }
        if encrypted && pw.is_none() {
            return Err(AppError::need_password());
        }
        let mut f = if encrypted {
            archive
                .by_index_decrypt(i, pw.unwrap_or("").as_bytes())
                .map_err(|e| map_zip_error(e, ctx.had_password))?
        } else {
            archive
                .by_index(i)
                .map_err(|e| map_zip_error(e, ctx.had_password))?
        };
        let _ = name;
        // Reject symlink entries on unix to avoid escaping the destination.
        #[cfg(unix)]
        if let Some(m) = mode {
            if (m & 0o170000) == 0o120000 {
                let mut link = String::new();
                let _ = f.read_to_string(&mut link);
                ctx.process_symlink(&rel, &link)?;
                continue;
            }
        }
        ctx.process_file(&mut f, &rel, mode, mtime_ms, encrypted)?;
    }
    Ok(())
}

fn extract_7z(
    src: &MaterializedSource,
    ctx: &mut ExtractCtx,
    password: Option<&str>,
    threads: u32,
) -> Result<(), AppError> {
    let mut reader = sevenz_rust2::ArchiveReader::open(&src.actual, pw7(password))
        .map_err(|e| map_7z_error(e, ctx.had_password))?;
    reader.set_thread_count(threads.max(1));
    let mut user_error: Option<AppError> = None;
    let res = reader.for_each_entries(|entry, r| {
        if ctx.tracker.is_cancelled() {
            user_error = Some(AppError::cancelled());
            return Err(sevenz_rust2::Error::Other("cancelled".into()));
        }
        let (rel, _) = normalize_entry_path(&entry.name);
        if rel.is_empty() {
            return Ok(true);
        }
        let wanted = ctx.wants(&rel);
        if entry.is_directory {
            if wanted {
                if let Err(e) = ctx.ensure_dir(&rel) {
                    user_error = Some(e);
                    return Err(sevenz_rust2::Error::Other("stop".into()));
                }
            }
            return Ok(true);
        }
        if wanted {
            ctx.tracker.set_current(&rel);
            let mtime_ms = if entry.has_last_modified_date {
                Some(system_time_to_unix_ms(SystemTime::from(
                    entry.last_modified_date,
                )))
            } else {
                None
            };
            if let Err(e) = ctx.process_file(r, &rel, None, mtime_ms, ctx.had_password) {
                user_error = Some(e);
                return Err(sevenz_rust2::Error::Other("stop".into()));
            }
        } else if let Err(e) = drain_reader(r, ctx.tracker) {
            user_error = Some(e);
            return Err(sevenz_rust2::Error::Other("stop".into()));
        }
        Ok(true)
    });
    if let Some(e) = user_error {
        return Err(e);
    }
    res.map_err(|e| map_7z_error(e, ctx.had_password))?;
    Ok(())
}

fn extract_rar(
    src: &MaterializedSource,
    ctx: &mut ExtractCtx,
    password: Option<&str>,
) -> Result<(), AppError> {
    let actual = src.actual.clone();
    let mut open = match zip_pw(password) {
        Some(p) => unrar::Archive::with_password(&actual, &p).open_for_processing(),
        None => unrar::Archive::new(&actual).open_for_processing(),
    }
    .map_err(|e| map_rar_error(e, ctx.had_password))?;

    loop {
        ctx.tracker.check_cancel()?;
        let header = match open.read_header() {
            Ok(Some(h)) => h,
            Ok(None) => break,
            Err(e) => return Err(map_rar_error(e, ctx.had_password)),
        };
        let raw_name = header.entry().filename.to_string_lossy().to_string();
        let is_dir = header.entry().is_directory();
        let size = header.entry().unpacked_size;
        let encrypted = header.entry().is_encrypted();
        let file_time = header.entry().file_time;
        let (rel, _) = normalize_entry_path(&raw_name);
        if rel.is_empty() {
            open = header.skip().map_err(|e| map_rar_error(e, ctx.had_password))?;
            continue;
        }
        let wanted = ctx.wants(&rel);
        if is_dir {
            if wanted {
                ctx.ensure_dir(&rel)?;
            }
            open = header.skip().map_err(|e| map_rar_error(e, ctx.had_password))?;
            continue;
        }
        if wanted && encrypted && zip_pw(password).is_none() {
            return Err(AppError::need_password());
        }
        if !wanted {
            open = header.skip().map_err(|e| map_rar_error(e, ctx.had_password))?;
            continue;
        }
        ctx.tracker.set_current(&rel);
        let mtime_ms = dos_datetime_to_unix_ms(file_time);
        if ctx.dest.is_none() {
            open = header.test().map_err(|e| map_rar_error(e, ctx.had_password))?;
            ctx.tracker.advance(size);
            ctx.summary.files += 1;
            ctx.summary.bytes += size;
            ctx.tracker.file_done();
        } else {
            let dest = ctx.dest.unwrap();
            let target = match resolve_conflict(dest, &rel, ctx.policy, false)? {
                Some(t) => t,
                None => {
                    ctx.summary.skipped += 1;
                    open = header.skip().map_err(|e| map_rar_error(e, ctx.had_password))?;
                    ctx.tracker.advance(size);
                    continue;
                }
            };
            if target.exists() && target.is_dir() {
                return Err(AppError::io(
                    "无法写入文件：目标位置已存在同名文件夹",
                    target.display(),
                ));
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| AppError::io("无法创建文件夹", e))?;
            }
            if target.exists() {
                let _ = fs::remove_file(&target);
            }
            open = header
                .extract_to(&target)
                .map_err(|e| map_rar_error(e, ctx.had_password))?;
            // Guard against RAR archives that create symlinks pointing outside the destination.
            if let Ok(meta) = target.symlink_metadata() {
                if meta.file_type().is_symlink() {
                    let link = fs::read_link(&target)
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default();
                    if !symlink_stays_inside(&parent_of(&rel), &link) {
                        let _ = fs::remove_file(&target);
                        ctx.summary.skipped += 1;
                        ctx.tracker.advance(size);
                        continue;
                    }
                    ctx.summary.links += 1;
                    ctx.summary.files += 1;
                    ctx.tracker.advance(size);
                    ctx.tracker.file_done();
                    continue;
                }
            }
            apply_metadata(&target, None, mtime_ms);
            ctx.summary.files += 1;
            ctx.summary.bytes += size;
            ctx.tracker.advance(size);
            ctx.tracker.file_done();
        }
    }
    Ok(())
}

fn extract_tar(
    src: &MaterializedSource,
    format: Format,
    ctx: &mut ExtractCtx,
) -> Result<(), AppError> {
    let reader = open_tar_reader(&src.actual, format)?;
    let mut archive = tar::Archive::new(reader);
    let iter = archive
        .entries()
        .map_err(|e| AppError::archive(format!("TAR 压缩包已损坏：{}", e)))?;
    for item in iter {
        ctx.tracker.check_cancel()?;
        let mut entry =
            item.map_err(|e| AppError::archive(format!("TAR 压缩包数据损坏：{}", e)))?;
        let raw_name = String::from_utf8_lossy(&entry.path_bytes()).to_string();
        let (rel, _) = normalize_entry_path(&raw_name);
        if rel.is_empty() {
            continue;
        }
        if !ctx.wants(&rel) {
            continue;
        }
        let etype = entry.header().entry_type();
        let mode = entry.header().mode().ok();
        let mtime_ms = entry.header().mtime().ok().map(|s| (s as i64) * 1000);
        if etype.is_dir() {
            ctx.tracker.set_current(&format!("{}/", rel));
            ctx.ensure_dir(&rel)?;
            continue;
        }
        if etype.is_symlink() {
            let link = entry
                .link_name()
                .ok()
                .flatten()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            ctx.process_symlink(&rel, &link)?;
            continue;
        }
        if etype.is_hard_link() {
            let link = entry
                .link_name()
                .ok()
                .flatten()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            ctx.process_hardlink(&rel, &link)?;
            continue;
        }
        if etype.is_file() || etype == tar::EntryType::Continuous {
            ctx.tracker.set_current(&rel);
            ctx.process_file(&mut entry, &rel, mode, mtime_ms, false)?;
        } else {
            ctx.summary.skipped += 1;
        }
    }
    Ok(())
}

fn open_single_reader(actual: &Path, format: Format) -> Result<Box<dyn Read>, AppError> {
    let file = File::open(actual).map_err(|e| AppError::io("无法打开压缩文件", e))?;
    let reader: Box<dyn Read> = match format {
        Format::Gzip => Box::new(flate2::read::MultiGzDecoder::new(BufReader::new(file))),
        Format::Bzip2 => Box::new(bzip2::read::MultiBzDecoder::new(BufReader::new(file))),
        Format::Xz => Box::new(xz2::read::XzDecoder::new_multi_decoder(BufReader::new(file))),
        Format::Zstd => Box::new(
            zstd::stream::read::Decoder::new(BufReader::new(file))
                .map_err(|e| AppError::archive(format!("无法初始化解压器：{}", e)))?,
        ),
        _ => return Err(AppError::invalid("不是单文件压缩格式")),
    };
    Ok(reader)
}

fn extract_single(
    src: &MaterializedSource,
    display: &str,
    format: Format,
    ctx: &mut ExtractCtx,
) -> Result<(), AppError> {
    let file_name = formats::file_name_of(display);
    let base_name = formats::strip_extension(&file_name);
    let out_name = if base_name != file_name && !base_name.is_empty() {
        base_name
    } else {
        format!("{}.out", file_name)
    };
    if !ctx.wants(&out_name) && !ctx.selected.is_empty() {
        return Ok(());
    }
    let mtime_ms = fs::metadata(&src.volumes[0])
        .ok()
        .and_then(|m| m.modified().ok())
        .map(system_time_to_unix_ms);
    ctx.tracker.set_current(&out_name);
    let mut reader = open_single_reader(&src.actual, format)?;
    ctx.process_file(&mut reader, &out_name, None, mtime_ms, false)?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn extract_impl(
    path: &str,
    format: Format,
    is_split: bool,
    dest: Option<&Path>,
    selected: &[String],
    password: Option<&str>,
    policy: &str,
    tracker: &ProgressTracker,
) -> Result<ExtractSummary, AppError> {
    let src = materialize(path, is_split)?;
    let had_password = zip_pw(password).is_some();
    if let Some(d) = dest {
        fs::create_dir_all(d).map_err(|e| AppError::io("无法创建目标文件夹", e))?;
    }
    let mut ctx = ExtractCtx {
        tracker,
        dest,
        selected,
        policy,
        had_password,
        summary: ExtractSummary {
            dest: dest.map(|d| d.to_string_lossy().to_string()),
            files: 0,
            dirs: 0,
            bytes: 0,
            skipped: 0,
            links: 0,
            elapsed_ms: 0,
            threads: 1,
            test_only: dest.is_none(),
            test_passed: false,
        },
    };
    tracker.set_phase(if dest.is_some() { "正在解压" } else { "正在测试" });
    match format {
        Format::Zip => extract_zip(&src, &mut ctx, password)?,
        Format::SevenZ => {
            let threads = crate::cpu::recommend_threads() as u32;
            ctx.summary.threads = threads;
            extract_7z(&src, &mut ctx, password, threads)?;
        }
        Format::Rar => extract_rar(&src, &mut ctx, password)?,
        Format::Tar | Format::TarGz | Format::TarBz2 | Format::TarXz | Format::TarZst => {
            extract_tar(&src, format, &mut ctx)?
        }
        Format::Gzip | Format::Bzip2 | Format::Xz | Format::Zstd => {
            extract_single(&src, path, format, &mut ctx)?
        }
    }
    if desc_is_test(dest) {
        ctx.summary.test_passed = true;
    }
    Ok(ctx.summary)
}

fn desc_is_test(dest: Option<&Path>) -> bool {
    dest.is_none()
}

fn prepare_extract_progress(
    path: &str,
    password: Option<&str>,
    selected: &[String],
    tracker: &ProgressTracker,
) -> Result<(), AppError> {
    let Ok(listing) = list_archive(path, password) else {
        return Ok(());
    };
    let mut total = 0u64;
    let mut files = 0u64;
    for e in &listing.entries {
        if !e.is_dir && selection_matches(selected, &e.path) {
            total += e.size;
            files += 1;
        }
    }
    tracker.set_total(total);
    tracker.set_files_total(files);
    Ok(())
}

fn run_extract_job(
    path: &str,
    dest: Option<&Path>,
    selected: &[String],
    password: Option<&str>,
    policy: &str,
    tracker: &ProgressTracker,
) -> Result<ExtractSummary, AppError> {
    let started = std::time::Instant::now();
    let det = formats::detect(path).ok_or_else(|| AppError::unsupported("不支持的压缩包格式"))?;
    // Use the listing for totals when possible. Errors from listing (e.g. tar
    // reading issues) are surfaced by extract_impl with richer context.
    let _ = prepare_extract_progress(path, password, selected, tracker);
    let mut summary = extract_impl(
        path,
        det.format,
        det.is_split,
        dest,
        selected,
        password,
        policy,
        tracker,
    )?;
    summary.elapsed_ms = started.elapsed().as_millis() as u64;
    Ok(summary)
}

pub fn extract_archive(
    req: &ExtractRequest,
    tracker: &ProgressTracker,
) -> Result<ExtractSummary, AppError> {
    if req.dest.trim().is_empty() {
        return Err(AppError::invalid("请选择解压目标文件夹"));
    }
    let dest = PathBuf::from(req.dest.trim());
    let policy = normalize_policy(req.policy.as_deref());
    let password = req.password.as_deref().filter(|p| !p.is_empty());
    run_extract_job(
        &req.path,
        Some(&dest),
        &req.selected,
        password,
        &policy,
        tracker,
    )
}

pub fn test_archive(req: &ArchiveRequest, tracker: &ProgressTracker) -> Result<ExtractSummary, AppError> {
    let password = req.password.as_deref().filter(|p| !p.is_empty());
    run_extract_job(&req.path, None, &[], password, "rename", tracker)
}

pub fn preview_entry(req: &PreviewRequest) -> Result<PreviewResult, AppError> {
    let det = formats::detect(&req.path).ok_or_else(|| AppError::unsupported("不支持的压缩包格式"))?;
    let temp = tempfile::Builder::new()
        .prefix("qingzip-preview-")
        .tempdir()
        .map_err(|e| AppError::io("无法创建临时目录", e))?;
    let cancel = Arc::new(AtomicBool::new(false));
    let tracker = ProgressTracker::new("preview".into(), "preview", cancel, |_| {});
    let password = req.password.as_deref().filter(|p| !p.is_empty());
    let selected = vec![req.entry.clone()];
    let summary = extract_impl(
        &req.path,
        det.format,
        det.is_split,
        Some(temp.path()),
        &selected,
        password,
        "overwrite",
        &tracker,
    )?;
    if summary.files == 0 {
        return Err(AppError::new("NOT_FOUND", "压缩包中找不到该文件"));
    }
    let extracted = safe_join(temp.path(), &req.entry)?;
    let extracted = if extracted.exists() {
        extracted
    } else {
        // Single stream archives name their output after the archive file.
        let base = formats::strip_extension(&formats::file_name_of(&req.path));
        let candidate = temp.path().join(&base);
        if candidate.exists() {
            candidate
        } else {
            return Err(AppError::new("NOT_FOUND", "无法定位预览文件"));
        }
    };
    build_preview(&extracted, &req.entry)
}

fn ext_lower(name: &str) -> String {
    name.rsplit('.').next().unwrap_or("").to_lowercase()
}

fn image_mime(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "avif" => "image/avif",
        "heic" | "heif" => "image/heic",
        _ => return None,
    })
}

fn is_text_ext(ext: &str) -> bool {
    matches!(
        ext,
        "txt" | "md" | "markdown" | "json" | "jsonc" | "xml" | "yaml" | "yml" | "toml" | "ini"
            | "cfg" | "conf" | "log" | "csv" | "tsv" | "rs" | "py" | "js" | "mjs" | "cjs" | "ts"
            | "tsx" | "jsx" | "html" | "htm" | "css" | "scss" | "less" | "sh" | "zsh" | "bash"
            | "zshrc" | "c" | "h" | "cpp" | "hpp" | "cc" | "go" | "java" | "kt" | "kts" | "swift"
            | "m" | "mm" | "gradle" | "properties" | "sql" | "env" | "gitignore" | "dockerfile"
            | "makefile" | "lock" | "srt" | "vtt" | "rtf" | "nfo" | "diff" | "patch" | "vue"
            | "svelte" | "rb" | "php" | "pl" | "lua" | "r" | "wxml" | "wxss"
    )
}

fn looks_like_text(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(8192)];
    if sample.contains(&0) {
        return false;
    }
    let text = match std::str::from_utf8(sample) {
        Ok(t) => t,
        Err(_) => return false,
    };
    let total = text.chars().count().max(1);
    let bad = text
        .chars()
        .filter(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t' | '\x0c'))
        .count();
    (bad as f64 / total as f64) < 0.02
}

fn hexdump(bytes: &[u8]) -> String {
    let mut out = String::new();
    for (row, chunk) in bytes.chunks(16).enumerate() {
        out.push_str(&format!("{:08x}  ", row * 16));
        for i in 0..16 {
            if let Some(b) = chunk.get(i) {
                out.push_str(&format!("{:02x} ", b));
            } else {
                out.push_str("   ");
            }
            if i == 7 {
                out.push(' ');
            }
        }
        out.push_str(" |");
        for b in chunk {
            let c = *b;
            if (0x20..0x7f).contains(&c) {
                out.push(c as char);
            } else {
                out.push('.');
            }
        }
        out.push_str("|\n");
    }
    out
}

fn build_preview(path: &Path, entry: &str) -> Result<PreviewResult, AppError> {
    let meta = fs::metadata(path).map_err(|e| AppError::io("无法读取预览文件", e))?;
    let size = meta.len();
    let name = name_of(entry);
    let ext = ext_lower(&name);
    if let Some(mime) = image_mime(&ext) {
        if size > 20 * 1024 * 1024 {
            return Ok(PreviewResult {
                kind: "binary".to_string(),
                name,
                size,
                truncated: true,
                content: None,
                mime: Some(mime.to_string()),
                message: Some("图片大于 20 MB，已跳过预览".to_string()),
            });
        }
        let bytes = fs::read(path).map_err(|e| AppError::io("读取图片失败", e))?;
        let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
        return Ok(PreviewResult {
            kind: "image".to_string(),
            name,
            size,
            truncated: false,
            content: Some(encoded),
            mime: Some(mime.to_string()),
            message: None,
        });
    }
    const TEXT_LIMIT: usize = 256 * 1024;
    let file = File::open(path).map_err(|e| AppError::io("无法打开预览文件", e))?;
    let mut buf = Vec::new();
    file.take((TEXT_LIMIT + 4096) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| AppError::io("读取预览文件失败", e))?;
    let truncated = size > buf.len() as u64;
    if is_text_ext(&ext) || looks_like_text(&buf) {
        let shown = &buf[..buf.len().min(TEXT_LIMIT)];
        let text = String::from_utf8_lossy(shown).to_string();
        return Ok(PreviewResult {
            kind: "text".to_string(),
            name,
            size,
            truncated,
            content: Some(text),
            mime: Some("text/plain".to_string()),
            message: if truncated {
                Some("文件较大，仅显示前 256 KB".to_string())
            } else {
                None
            },
        });
    }
    let shown = &buf[..buf.len().min(1024)];
    Ok(PreviewResult {
        kind: "binary".to_string(),
        name,
        size,
        truncated: size > 1024,
        content: Some(hexdump(shown)),
        mime: Some("application/octet-stream".to_string()),
        message: Some("二进制文件，显示前 1 KB 的内容".to_string()),
    })
}

pub fn delete_entries(req: &DeleteRequest) -> Result<(), AppError> {
    let det = formats::detect(&req.path).ok_or_else(|| AppError::unsupported("不支持的压缩包格式"))?;
    if det.format != Format::Zip || det.is_split {
        return Err(AppError::unsupported(
            "当前仅支持从普通 ZIP 压缩包中直接删除条目；其他格式请解压后重新压缩",
        ));
    }
    let targets: Vec<String> = req
        .entries
        .iter()
        .map(|e| normalize_entry_path(e).0)
        .filter(|e| !e.is_empty())
        .collect();
    if targets.is_empty() {
        return Err(AppError::invalid("没有选中要删除的条目"));
    }
    let path = PathBuf::from(&req.path);
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let mut temp = tempfile::Builder::new()
        .prefix(".qingzip-del-")
        .tempfile_in(&parent)
        .map_err(|e| AppError::io("无法创建临时文件", e))?;
    {
        let file = File::open(&path).map_err(|e| AppError::io("无法打开 ZIP 压缩包", e))?;
        let mut archive =
            zip::ZipArchive::new(BufReader::new(file)).map_err(|e| map_zip_error(e, false))?;
        let comment = archive.comment().to_vec();
        let mut writer = zip::ZipWriter::new(temp.as_file_mut());
        if !comment.is_empty() {
            let _ = writer.set_raw_comment(comment.into_boxed_slice());
        }
        for i in 0..archive.len() {
            let raw_name = {
                let f = archive
                    .by_index_raw(i)
                    .map_err(|e| map_zip_error(e, false))?;
                decode_zip_name(f.name_raw())
            };
            let (rel, _) = normalize_entry_path(&raw_name);
            if !rel.is_empty() && selection_matches(&targets, &rel) {
                continue;
            }
            let f = archive
                .by_index_raw(i)
                .map_err(|e| map_zip_error(e, false))?;
            writer
                .raw_copy_file(f)
                .map_err(|e| map_zip_error(e, false))?;
        }
        let file = writer.finish().map_err(|e| map_zip_error(e, false))?;
        file.flush().map_err(|e| AppError::io("写入 ZIP 失败", e))?;
    }
    temp.persist(&path)
        .map_err(|e| AppError::io("替换压缩包失败", e.error))?;
    Ok(())
}

fn copy_recursive(src: &Path, dst: &Path) -> Result<(), AppError> {
    let meta = fs::symlink_metadata(src).map_err(|e| AppError::io("读取拖出内容失败", e))?;
    if meta.file_type().is_symlink() {
        #[cfg(unix)]
        {
            let target = fs::read_link(src).map_err(|e| AppError::io("读取符号链接失败", e))?;
            std::os::unix::fs::symlink(target, dst).map_err(|e| AppError::io("写入拖出内容失败", e))?;
        }
        return Ok(());
    }
    if meta.is_dir() {
        fs::create_dir_all(dst).map_err(|e| AppError::io("写入拖出文件夹失败", e))?;
        for entry in fs::read_dir(src).map_err(|e| AppError::io("读取拖出文件夹失败", e))? {
            let entry = entry.map_err(|e| AppError::io("读取拖出文件夹失败", e))?;
            copy_recursive(&entry.path(), &dst.join(entry.file_name()))?;
        }
    } else {
        fs::copy(src, dst).map_err(|e| AppError::io("写入拖出文件失败", e))?;
    }
    Ok(())
}

/// Extract one archive entry and place it exactly at `dest` (used by Finder drag-out
/// file promises; runs only after the user drops the item).
pub fn extract_entry_to_path(
    archive: &str,
    entry: &str,
    password: Option<&str>,
    dest: &Path,
) -> Result<(), AppError> {
    let det = formats::detect(archive).ok_or_else(|| AppError::unsupported("不支持的压缩包格式"))?;
    let (norm, _) = normalize_entry_path(entry);
    if norm.is_empty() {
        return Err(AppError::invalid("无效的拖出条目"));
    }
    let base = std::env::temp_dir().join("qzip-drag");
    fs::create_dir_all(&base).map_err(|e| AppError::io("无法创建拖出临时目录", e))?;
    let tmp = tempfile::Builder::new()
        .prefix("item-")
        .tempdir_in(&base)
        .map_err(|e| AppError::io("无法创建拖出临时目录", e))?;
    let cancel = Arc::new(AtomicBool::new(false));
    let tracker = ProgressTracker::new("drag".to_string(), "drag", cancel, |_| {});
    let selected = vec![norm.clone()];
    let _ = extract_impl(
        archive,
        det.format,
        det.is_split,
        Some(tmp.path()),
        &selected,
        password.filter(|p| !p.is_empty()),
        "overwrite",
        &tracker,
    )?;
    let src = safe_join(tmp.path(), &norm)?;
    if !src.exists() {
        return Err(AppError::new("NOT_FOUND", "找不到可拖出的项目"));
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io("无法创建目标文件夹", e))?;
    }
    if dest.exists() {
        let _ = if dest.is_dir() {
            fs::remove_dir_all(dest)
        } else {
            fs::remove_file(dest)
        };
    }
    if fs::rename(&src, dest).is_err() {
        copy_recursive(&src, dest)?;
    }
    Ok(())
}
