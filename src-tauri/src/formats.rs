use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    Zip,
    SevenZ,
    Rar,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
    TarZst,
    Gzip,
    Bzip2,
    Xz,
    Zstd,
}

#[derive(Clone, Debug)]
pub struct DetectedFormat {
    pub format: Format,
    pub is_split: bool,
}

impl Format {
    pub fn key(self) -> &'static str {
        match self {
            Format::Zip => "zip",
            Format::SevenZ => "7z",
            Format::Rar => "rar",
            Format::Tar => "tar",
            Format::TarGz => "tar.gz",
            Format::TarBz2 => "tar.bz2",
            Format::TarXz => "tar.xz",
            Format::TarZst => "tar.zst",
            Format::Gzip => "gz",
            Format::Bzip2 => "bz2",
            Format::Xz => "xz",
            Format::Zstd => "zst",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Format::Zip => "ZIP",
            Format::SevenZ => "7Z",
            Format::Rar => "RAR",
            Format::Tar => "TAR",
            Format::TarGz => "TAR.GZ",
            Format::TarBz2 => "TAR.BZ2",
            Format::TarXz => "TAR.XZ",
            Format::TarZst => "TAR.ZST",
            Format::Gzip => "GZIP",
            Format::Bzip2 => "BZIP2",
            Format::Xz => "XZ",
            Format::Zstd => "ZSTD",
        }
    }

    pub fn default_extension(self) -> &'static str {
        match self {
            Format::Zip => "zip",
            Format::SevenZ => "7z",
            Format::Rar => "rar",
            Format::Tar => "tar",
            Format::TarGz => "tar.gz",
            Format::TarBz2 => "tar.bz2",
            Format::TarXz => "tar.xz",
            Format::TarZst => "tar.zst",
            Format::Gzip => "gz",
            Format::Bzip2 => "bz2",
            Format::Xz => "xz",
            Format::Zstd => "zst",
        }
    }

    pub fn from_key(key: &str) -> Option<Format> {
        Some(match key {
            "zip" => Format::Zip,
            "7z" => Format::SevenZ,
            "rar" => Format::Rar,
            "tar" => Format::Tar,
            "tar.gz" | "tgz" => Format::TarGz,
            "tar.bz2" | "tbz2" => Format::TarBz2,
            "tar.xz" | "txz" => Format::TarXz,
            "tar.zst" | "tzst" => Format::TarZst,
            "gz" => Format::Gzip,
            "bz2" => Format::Bzip2,
            "xz" => Format::Xz,
            "zst" | "zstd" => Format::Zstd,
            _ => return None,
        })
    }

    pub fn can_create(self) -> bool {
        !matches!(self, Format::Rar)
    }

    pub fn is_single_stream(self) -> bool {
        matches!(self, Format::Gzip | Format::Bzip2 | Format::Xz | Format::Zstd)
    }

    pub fn supports_encryption(self) -> bool {
        matches!(self, Format::Zip | Format::SevenZ)
    }

    pub fn supports_append(self) -> bool {
        matches!(self, Format::Zip)
    }

    pub fn supports_delete(self) -> bool {
        matches!(self, Format::Zip)
    }

    pub fn supports_split(self) -> bool {
        !matches!(self, Format::Rar)
    }

}

fn detect_inner(name_lower: &str) -> Option<(Format, &'static str)> {
    // Order matters: compound tar suffixes first.
    const RULES: &[(&str, Format)] = &[
        (".tar.gz", Format::TarGz),
        (".tgz", Format::TarGz),
        (".tar.bz2", Format::TarBz2),
        (".tbz2", Format::TarBz2),
        (".tbz", Format::TarBz2),
        (".tar.xz", Format::TarXz),
        (".txz", Format::TarXz),
        (".tar.zst", Format::TarZst),
        (".tar.zstd", Format::TarZst),
        (".tzst", Format::TarZst),
        (".tar", Format::Tar),
        (".zip", Format::Zip),
        (".zipx", Format::Zip),
        (".jar", Format::Zip),
        (".7z", Format::SevenZ),
        (".rar", Format::Rar),
        (".gz", Format::Gzip),
        (".bz2", Format::Bzip2),
        (".xz", Format::Xz),
        (".zst", Format::Zstd),
        (".zstd", Format::Zstd),
    ];
    for (suffix, format) in RULES {
        if name_lower.ends_with(suffix) && name_lower.len() > suffix.len() {
            return Some((*format, suffix));
        }
    }
    None
}

pub fn file_name_of(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string())
}

/// Detect format from a path. Handles `.001` raw-split volumes.
pub fn detect(path: &str) -> Option<DetectedFormat> {
    let name = file_name_of(path);
    let lower = name.to_lowercase();
    if let Some(stem) = lower.strip_suffix(".001") {
        if stem.is_empty() {
            return None;
        }
        let (format, _) = detect_inner(stem)?;
        if format == Format::Rar {
            return None;
        }
        return Some(DetectedFormat {
            format,
            is_split: true,
        });
    }
    let (format, _) = detect_inner(&lower)?;
    Some(DetectedFormat {
        format,
        is_split: false,
    })
}

/// Strip a known archive suffix from a file name. Returns the original name if
/// no known suffix matches.
pub fn strip_extension(name: &str) -> String {
    let lower = name.to_lowercase();
    let mut working = lower.clone();
    let mut original = name.to_string();
    if let Some(stem) = lower.strip_suffix(".001") {
        if detect_inner(stem).is_some() {
            original.truncate(original.len().saturating_sub(4));
            working.truncate(working.len().saturating_sub(4));
        }
    }
    for suffix in [
        ".zipx", ".zip", ".jar", ".7z", ".rar", ".tar.gz", ".tgz", ".tar.bz2", ".tbz2", ".tbz",
        ".tar.xz", ".txz", ".tar.zst", ".tar.zstd", ".tzst", ".tar", ".gz", ".bz2", ".xz", ".zst",
        ".zstd",
    ] {
        if working.ends_with(suffix) && working.len() > suffix.len() {
            original.truncate(original.len() - suffix.len());
            return original;
        }
    }
    name.to_string()
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FormatInfo {
    pub key: &'static str,
    pub label: &'static str,
    pub extension: &'static str,
    pub can_create: bool,
    pub supports_encryption: bool,
    pub supports_append: bool,
    pub supports_delete: bool,
    pub supports_split: bool,
    pub is_single_stream: bool,
}

pub fn format_catalog() -> Vec<FormatInfo> {
    [
        Format::Zip,
        Format::SevenZ,
        Format::Tar,
        Format::TarGz,
        Format::TarBz2,
        Format::TarXz,
        Format::TarZst,
        Format::Gzip,
        Format::Bzip2,
        Format::Xz,
        Format::Zstd,
        Format::Rar,
    ]
    .into_iter()
    .map(|f| FormatInfo {
        key: f.key(),
        label: f.label(),
        extension: f.default_extension(),
        can_create: f.can_create(),
        supports_encryption: f.supports_encryption(),
        supports_append: f.supports_append(),
        supports_delete: f.supports_delete(),
        supports_split: f.supports_split(),
        is_single_stream: f.is_single_stream(),
    })
    .collect()
}
