use serde::Serialize;
use std::io;
use std::path::PathBuf;

pub type Result<T> = std::result::Result<T, ArchiveError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    Io,
    UnknownFormat,
    Unsupported,
    Corrupt,
    PasswordRequired,
    InvalidPassword,
    Cancelled,
    OutputExists,
    UnsafePath,
    LimitExceeded,
    InvalidInput,
    DuplicateEntry,
    MissingVolume,
}

#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    #[error("{context}: {source}")]
    Io {
        context: String,
        #[source]
        source: io::Error,
    },
    #[error("cannot determine the archive format of {0}")]
    UnknownFormat(PathBuf),
    #[error("unsupported: {0}")]
    Unsupported(String),
    #[error("archive is corrupt or truncated: {0}")]
    Corrupt(String),
    #[error("a password is required")]
    PasswordRequired,
    #[error("the password is incorrect")]
    InvalidPassword,
    #[error("operation cancelled")]
    Cancelled,
    #[error("output already exists: {0}")]
    OutputExists(PathBuf),
    #[error("unsafe entry path {entry:?}: {reason}")]
    UnsafePath { entry: String, reason: String },
    #[error("safety limit exceeded: {what} (limit {limit})")]
    LimitExceeded { what: String, limit: String },
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("duplicate entry name in archive sources: {0}")]
    DuplicateEntry(String),
    #[error("a volume of the archive is missing: {0}")]
    MissingVolume(PathBuf),
}

impl ArchiveError {
    pub fn io(context: impl Into<String>, source: io::Error) -> Self {
        if source.kind() == io::ErrorKind::InvalidData || source.kind() == io::ErrorKind::UnexpectedEof {
            return Self::Corrupt(format!("{}: {}", context.into(), source));
        }
        Self::Io { context: context.into(), source }
    }

    pub fn kind(&self) -> ErrorKind {
        match self {
            Self::Io { .. } => ErrorKind::Io,
            Self::UnknownFormat(_) => ErrorKind::UnknownFormat,
            Self::Unsupported(_) => ErrorKind::Unsupported,
            Self::Corrupt(_) => ErrorKind::Corrupt,
            Self::PasswordRequired => ErrorKind::PasswordRequired,
            Self::InvalidPassword => ErrorKind::InvalidPassword,
            Self::Cancelled => ErrorKind::Cancelled,
            Self::OutputExists(_) => ErrorKind::OutputExists,
            Self::UnsafePath { .. } => ErrorKind::UnsafePath,
            Self::LimitExceeded { .. } => ErrorKind::LimitExceeded,
            Self::InvalidInput(_) => ErrorKind::InvalidInput,
            Self::DuplicateEntry(_) => ErrorKind::DuplicateEntry,
            Self::MissingVolume(_) => ErrorKind::MissingVolume,
        }
    }

    pub fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled)
    }

    pub fn to_info(&self) -> ErrorInfo {
        ErrorInfo { kind: self.kind(), message: self.to_string() }
    }

    pub(crate) fn limit(what: impl Into<String>, limit: impl ToString) -> Self {
        Self::LimitExceeded { what: what.into(), limit: limit.to_string() }
    }

    pub(crate) fn from_zip(e: zip::result::ZipError, context: &str) -> Self {
        use zip::result::ZipError as Z;
        match e {
            Z::Io(e) => Self::io(context, e),
            Z::InvalidArchive(m) => Self::Corrupt(m.into_owned()),
            Z::UnsupportedArchive(m) if m == Z::PASSWORD_REQUIRED => Self::PasswordRequired,
            Z::UnsupportedArchive(m) => Self::Unsupported(m.to_string()),
            Z::InvalidPassword => Self::InvalidPassword,
            Z::FileNotFound => Self::Corrupt("entry not found in archive".into()),
            Z::CompressionMethodNotSupported(id) => Self::Unsupported(format!("ZIP compression method {id}")),
            other => Self::Corrupt(other.to_string()),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ErrorInfo {
    pub kind: ErrorKind,
    pub message: String,
}
