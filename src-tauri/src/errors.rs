//! Stable error surface.
//!
//! Spec §8.1/§15: every command returns a stable error code plus a readable
//! message. The frontend must be able to branch on `code`, never on the text.

use serde::ser::{Serialize, SerializeStruct, Serializer};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{code}: {message}")]
    Coded {
        code: &'static str,
        message: String,
        detail: Option<String>,
    },
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("network error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("decimal error: {0}")]
    Decimal(#[from] rust_decimal::Error),
    #[error("export error: {0}")]
    Xlsx(String),
    #[error("csv error: {0}")]
    Csv(#[from] csv::Error),
}

impl AppError {
    pub fn code(&self) -> &'static str {
        match self {
            AppError::Coded { code, .. } => code,
            AppError::Db(_) => "DB_ERROR",
            AppError::Io(_) => "IO_ERROR",
            AppError::Json(_) => "SERIALIZE_FAILED",
            AppError::Http(_) => "NETWORK_ERROR",
            AppError::Decimal(_) => "DECIMAL_PARSE_FAILED",
            AppError::Xlsx(_) => "EXPORT_FAILED",
            AppError::Csv(_) => "EXPORT_FAILED",
        }
    }

    pub fn detail(&self) -> Option<String> {
        match self {
            AppError::Coded { detail, .. } => detail.clone(),
            AppError::Db(e) => Some(e.to_string()),
            AppError::Io(e) => Some(e.to_string()),
            AppError::Json(e) => Some(e.to_string()),
            AppError::Http(e) => Some(e.to_string()),
            AppError::Decimal(e) => Some(e.to_string()),
            AppError::Xlsx(e) => Some(e.clone()),
            AppError::Csv(e) => Some(e.to_string()),
        }
    }

    pub fn message(&self) -> String {
        match self {
            AppError::Coded { message, .. } => message.clone(),
            other => other.to_string(),
        }
    }
}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("AppError", 3)?;
        state.serialize_field("code", self.code())?;
        state.serialize_field("message", &self.message())?;
        state.serialize_field("detail", &self.detail())?;
        state.end()
    }
}

pub type AppResult<T> = Result<T, AppError>;

pub fn coded(code: &'static str, message: impl Into<String>) -> AppError {
    AppError::Coded {
        code,
        message: message.into(),
        detail: None,
    }
}

pub fn coded_detail(
    code: &'static str,
    message: impl Into<String>,
    detail: impl Into<String>,
) -> AppError {
    AppError::Coded {
        code,
        message: message.into(),
        detail: Some(detail.into()),
    }
}

// Convenience conversions so `?` works with the error type in commands.
impl From<String> for AppError {
    fn from(value: String) -> Self {
        coded("INTERNAL_ERROR", value)
    }
}

impl From<&str> for AppError {
    fn from(value: &str) -> Self {
        coded("INTERNAL_ERROR", value)
    }
}

impl From<rust_xlsxwriter::XlsxError> for AppError {
    fn from(error: rust_xlsxwriter::XlsxError) -> Self {
        AppError::Xlsx(error.to_string())
    }
}
