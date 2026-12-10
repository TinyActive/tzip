use serde::Serialize;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    File,
    Dir,
    Symlink,
    HardLink,
    Other,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArchiveEntry {
    /// Path inside the archive, with `/` separators and no trailing slash.
    pub path: String,
    pub kind: EntryKind,
    pub size: u64,
    pub compressed_size: Option<u64>,
    /// Modification time as seconds since the Unix epoch, when stored in the archive.
    pub modified: Option<i64>,
    pub mode: Option<u32>,
    pub crc32: Option<u32>,
    pub encrypted: bool,
    pub link_target: Option<String>,
    /// Set when the entry path would be rejected during extraction.
    pub unsafe_reason: Option<String>,
}

pub(crate) fn unix_to_system_time(secs: i64) -> SystemTime {
    if secs >= 0 {
        UNIX_EPOCH + Duration::from_secs(secs as u64)
    } else {
        UNIX_EPOCH - Duration::from_secs(secs.unsigned_abs())
    }
}

pub(crate) fn system_time_to_unix(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs() as i64),
    }
}

/// ZIP stores local time without a zone; it is interpreted as UTC here.
pub(crate) fn zip_datetime_to_unix(dt: zip::DateTime) -> Option<i64> {
    let month = time::Month::try_from(dt.month()).ok()?;
    let date = time::Date::from_calendar_date(dt.year() as i32, month, dt.day()).ok()?;
    let t = time::Time::from_hms(dt.hour(), dt.minute(), dt.second().min(59)).ok()?;
    Some(time::PrimitiveDateTime::new(date, t).assume_utc().unix_timestamp())
}

pub(crate) fn unix_to_zip_datetime(secs: i64) -> zip::DateTime {
    time::OffsetDateTime::from_unix_timestamp(secs)
        .ok()
        .and_then(|d| {
            zip::DateTime::from_date_and_time(d.year().clamp(1980, 2107) as u16, d.month() as u8, d.day(), d.hour(), d.minute(), d.second())
                .ok()
        })
        .unwrap_or_default()
}
