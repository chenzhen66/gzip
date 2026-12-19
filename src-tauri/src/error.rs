use serde::Serialize;
use std::fmt;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppError {
    pub code: String,
    pub message: String,
}

impl AppError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    pub fn need_password() -> Self {
        Self::new("NEED_PASSWORD", "此压缩包已加密，请输入密码")
    }

    pub fn bad_password() -> Self {
        Self::new("BAD_PASSWORD", "密码不正确，请重试")
    }

    pub fn cancelled() -> Self {
        Self::new("CANCELLED", "操作已取消")
    }

    pub fn unsupported(message: impl Into<String>) -> Self {
        Self::new("UNSUPPORTED", message)
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("INVALID", message)
    }

    pub fn archive(message: impl Into<String>) -> Self {
        Self::new("ARCHIVE", message)
    }

    pub fn io(context: impl AsRef<str>, err: impl fmt::Display) -> Self {
        Self::new("IO", format!("{}：{}", context.as_ref(), err))
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for AppError {}

impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        Self::io("文件读写失败", err)
    }
}
