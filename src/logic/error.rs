use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub key: String,
    pub detail: String,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn config(key: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            detail: detail.into(),
        }
    }

    pub fn key(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            detail: String::new(),
        }
    }

    pub fn other(detail: impl Into<String>) -> Self {
        Self {
            key: "error".to_string(),
            detail: detail.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.key == "error" || self.detail.is_empty() {
            let text = if self.detail.is_empty() {
                &self.key
            } else {
                &self.detail
            };
            formatter.write_str(text)
        } else {
            write!(formatter, "{}: {}", self.key, self.detail)
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::other(error.to_string())
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self::other(error.to_string())
    }
}
