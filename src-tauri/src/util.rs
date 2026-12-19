use crate::error::AppError;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn system_time_to_unix_ms(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_millis() as i64,
        Err(e) => -(e.duration().as_millis() as i64),
    }
}

fn unix_secs_to_tm(secs: i64) -> libc::tm {
    unsafe {
        let t = secs as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm
    }
}

fn tm_to_unix_secs(year: i32, month: i32, day: i32, hour: i32, min: i32, sec: i32) -> Option<i64> {
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        tm.tm_year = year - 1900;
        tm.tm_mon = month - 1;
        tm.tm_mday = day;
        tm.tm_hour = hour;
        tm.tm_min = min;
        tm.tm_sec = sec;
        tm.tm_isdst = -1;
        let t = libc::mktime(&mut tm);
        if t == -1 {
            None
        } else {
            Some(t as i64)
        }
    }
}

/// Local `tm` for a UNIX timestamp in milliseconds.
pub fn local_tm(ms: i64) -> libc::tm {
    unix_secs_to_tm(ms.div_euclid(1000))
}

pub fn zip_datetime_from_unix_ms(ms: i64) -> zip::DateTime {
    let tm = local_tm(ms);
    let year = (tm.tm_year + 1900).clamp(1980, 2107) as u16;
    let month = (tm.tm_mon + 1).clamp(1, 12) as u8;
    let day = tm.tm_mday.clamp(1, 31) as u8;
    let hour = tm.tm_hour.clamp(0, 23) as u8;
    let minute = tm.tm_min.clamp(0, 59) as u8;
    let second = tm.tm_sec.clamp(0, 59) as u8;
    zip::DateTime::from_date_and_time(year, month, day, hour, minute, second)
        .unwrap_or_else(|_| zip::DateTime::from_date_and_time(1980, 1, 1, 0, 0, 0).unwrap())
}

pub fn zip_datetime_to_unix_ms(dt: &zip::DateTime) -> i64 {
    tm_to_unix_secs(
        dt.year() as i32,
        dt.month() as i32,
        dt.day() as i32,
        dt.hour() as i32,
        dt.minute() as i32,
        dt.second() as i32,
    )
    .map(|s| s * 1000)
    .unwrap_or(0)
}

/// Convert DOS date/time packed in a u32 (RAR) to UNIX milliseconds.
pub fn dos_datetime_to_unix_ms(dos: u32) -> Option<i64> {
    let date = (dos >> 16) & 0xffff;
    let time = dos & 0xffff;
    let year = 1980 + ((date >> 9) & 0x7f) as i32;
    let month = ((date >> 5) & 0x0f) as i32;
    let day = (date & 0x1f) as i32;
    let hour = ((time >> 11) & 0x1f) as i32;
    let min = ((time >> 5) & 0x3f) as i32;
    let sec = ((time & 0x1f) * 2) as i32;
    if month == 0 || day == 0 {
        return None;
    }
    tm_to_unix_secs(year, month, day, hour, min, sec).map(|s| s * 1000)
}

/// Normalize an archive entry path into a safe relative path using `/`.
/// Returns `(normalized, suspicious)` where suspicious means the raw name
/// contained absolute roots, drive prefixes or parent-directory references.
pub fn normalize_entry_path(raw: &str) -> (String, bool) {
    let replaced = raw.replace('\\', "/");
    let mut suspicious = replaced.starts_with('/');
    let mut parts: Vec<String> = Vec::new();
    for part in replaced.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            suspicious = true;
            parts.pop();
            continue;
        }
        let bytes = part.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            suspicious = true;
            let rest = &part[2..];
            if rest.is_empty() {
                continue;
            }
            let clean: String = rest.chars().filter(|c| *c != '\0').collect();
            if !clean.is_empty() {
                parts.push(clean);
            }
            continue;
        }
        let clean: String = part.chars().filter(|c| *c != '\0').collect();
        if !clean.is_empty() {
            parts.push(clean);
        }
    }
    (parts.join("/"), suspicious)
}

pub fn parent_of(path: &str) -> String {
    match path.rfind('/') {
        Some(idx) => path[..idx].to_string(),
        None => String::new(),
    }
}

pub fn name_of(path: &str) -> String {
    match path.rfind('/') {
        Some(idx) => path[idx + 1..].to_string(),
        None => path.to_string(),
    }
}

/// Join a normalized relative path onto `dest`. The normalized path is already
/// free of traversal components, but this function re-validates every component.
pub fn safe_join(dest: &Path, rel: &str) -> Result<PathBuf, AppError> {
    let mut out = dest.to_path_buf();
    for part in rel.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains('\0') {
            return Err(AppError::invalid("压缩包内包含不安全的路径"));
        }
        out.push(part);
    }
    Ok(out)
}

/// True when `path` equals `sel` or is inside directory `sel`.
pub fn selection_matches(selected: &[String], path: &str) -> bool {
    if selected.is_empty() {
        return true;
    }
    selected.iter().any(|sel| {
        if sel.is_empty() {
            return true;
        }
        path == sel
            || (path.len() > sel.len()
                && path.starts_with(sel.as_str())
                && path.as_bytes()[sel.len()] == b'/')
    })
}

/// Resolve a name conflict in `dir`.
/// Returns None when policy is "skip" and target exists; otherwise the final path.
pub fn resolve_conflict(
    dest: &Path,
    rel: &str,
    policy: &str,
    is_dir: bool,
) -> Result<Option<PathBuf>, AppError> {
    let target = safe_join(dest, rel)?;
    if !target.exists() {
        return Ok(Some(target));
    }
    match policy {
        "overwrite" => Ok(Some(target)),
        "skip" => Ok(None),
        _ => {
            let parent = target
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| dest.to_path_buf());
            let name = target
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "file".to_string());
            for n in 2..=9999u32 {
                let candidate_name = if is_dir {
                    format!("{} ({})", name, n)
                } else if let Some(dot) = name.rfind('.') {
                    if dot == 0 {
                        format!("{} ({})", name, n)
                    } else {
                        format!("{} ({}){}", &name[..dot], n, &name[dot..])
                    }
                } else {
                    format!("{} ({})", name, n)
                };
                let candidate = parent.join(candidate_name);
                if !candidate.exists() {
                    return Ok(Some(candidate));
                }
            }
            Err(AppError::io("无法生成不重复的文件名", name))
        }
    }
}

pub fn normalize_policy(policy: Option<&str>) -> String {
    match policy.unwrap_or("rename") {
        "overwrite" => "overwrite".to_string(),
        "skip" => "skip".to_string(),
        _ => "rename".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_traversal() {
        assert_eq!(normalize_entry_path("../../etc/passwd").0, "etc/passwd");
        assert!(normalize_entry_path("../../etc/passwd").1);
        assert_eq!(normalize_entry_path("a/./b//c.txt").0, "a/b/c.txt");
        assert_eq!(normalize_entry_path("a\\b\\c.txt").0, "a/b/c.txt");
        assert_eq!(
            normalize_entry_path("C:\\Windows\\win.ini").0,
            "Windows/win.ini"
        );
    }

    #[test]
    fn selection() {
        let sel = vec!["docs".to_string()];
        assert!(selection_matches(&sel, "docs"));
        assert!(selection_matches(&sel, "docs/a.txt"));
        assert!(!selection_matches(&sel, "docs2/a.txt"));
        assert!(selection_matches(&[], "anything"));
    }
}
