use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveEntryInfo {
    pub path: String,
    pub name: String,
    pub parent: String,
    pub is_dir: bool,
    pub size: u64,
    pub size_known: bool,
    pub compressed_size: u64,
    pub modified_ms: Option<i64>,
    pub crc32: Option<u32>,
    pub method: Option<String>,
    pub encrypted: bool,
    pub raw_index: Option<usize>,
    pub implicit: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveListing {
    pub path: String,
    pub name: String,
    pub format: String,
    pub format_label: String,
    pub entries: Vec<ArchiveEntryInfo>,
    pub total_files: u64,
    pub total_dirs: u64,
    pub total_size: u64,
    pub total_compressed: u64,
    pub compressed_known: bool,
    pub archive_size: u64,
    pub ratio: f64,
    pub comment: Option<String>,
    pub encrypted: bool,
    pub is_split: bool,
    pub volumes: Vec<String>,
    pub methods: Vec<String>,
    pub warnings: Vec<String>,
    pub entry_count_raw: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveRequest {
    pub path: String,
    #[serde(default)]
    pub password: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewRequest {
    pub path: String,
    pub entry: String,
    #[serde(default)]
    pub password: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewResult {
    pub kind: String,
    pub name: String,
    pub size: u64,
    pub truncated: bool,
    pub content: Option<String>,
    pub mime: Option<String>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractRequest {
    pub path: String,
    pub dest: String,
    #[serde(default)]
    pub selected: Vec<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub policy: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompressRequest {
    pub sources: Vec<String>,
    pub dest: String,
    pub format: String,
    #[serde(default = "default_level")]
    pub level: i32,
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub encrypt_names: bool,
    #[serde(default)]
    pub split_size: Option<u64>,
    #[serde(default)]
    pub comment: Option<String>,
}

fn default_level() -> i32 {
    5
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddRequest {
    pub archive: String,
    pub sources: Vec<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default = "default_level")]
    pub level: i32,
    #[serde(default)]
    pub method: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteRequest {
    pub path: String,
    pub entries: Vec<String>,
    #[serde(default)]
    #[allow(dead_code)]
    pub password: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobRequest {
    pub job_id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractSummary {
    pub dest: Option<String>,
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub skipped: u64,
    pub links: u64,
    pub elapsed_ms: u64,
    pub threads: u32,
    pub test_only: bool,
    pub test_passed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompressSummary {
    pub output: String,
    pub volumes: Vec<String>,
    pub files: u64,
    pub dirs: u64,
    pub input_bytes: u64,
    pub output_bytes: u64,
    pub elapsed_ms: u64,
    pub threads: u32,
    pub format: String,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddSummary {
    pub output: String,
    pub added_files: u64,
    pub added_dirs: u64,
    pub added_bytes: u64,
    pub elapsed_ms: u64,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobDone {
    pub job_id: String,
    pub kind: String,
    pub result: Value,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobError {
    pub job_id: String,
    pub kind: String,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentItem {
    pub path: String,
    pub name: String,
    pub format: String,
    pub format_label: String,
    pub size: u64,
    pub archive_size: u64,
    pub added_at: i64,
    pub last_opened_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Prefs {
    pub default_format: String,
    pub default_level: i32,
    pub default_policy: String,
    pub open_after_extract: bool,
    pub confirm_delete: bool,
    pub show_hidden_files: bool,
    pub theme: String,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            default_format: "zip".to_string(),
            default_level: 5,
            default_policy: "rename".to_string(),
            open_after_extract: false,
            confirm_delete: true,
            show_hidden_files: true,
            theme: "system".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    #[serde(default)]
    pub recents: Vec<RecentItem>,
    #[serde(default)]
    pub favorites: Vec<RecentItem>,
    #[serde(default)]
    pub prefs: Prefs,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathRequest {
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub is_archive: bool,
    pub format: Option<String>,
    pub format_label: Option<String>,
    pub is_split: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub arch: String,
    pub os: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatRequest {
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatInfo {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub exists: bool,
}
