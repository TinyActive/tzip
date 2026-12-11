use archive_core::Progress;
use std::io::{IsTerminal, Write};

pub fn human_bytes(n: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

/// Makes text taken from an archive (entry names, error messages) safe to print on a terminal: control
/// characters (ESC sequences, CR/LF, C1) and bidi overrides are shown as `\u{..}` instead of being interpreted.
pub fn sanitize(s: &str) -> std::borrow::Cow<'_, str> {
    let bad = |c: char| c.is_control() || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}');
    if !s.chars().any(bad) {
        return s.into();
    }
    s.chars().map(|c| if bad(c) { format!("\\u{{{:x}}}", c as u32) } else { c.to_string() }).collect::<String>().into()
}

pub fn human_duration(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

pub fn parse_size(s: &str) -> Result<u64, String> {
    let t = s.trim();
    let split = t.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(t.len());
    let (num, unit) = t.split_at(split);
    let n: f64 = num.parse().map_err(|_| format!("invalid size '{s}'"))?;
    let mult: f64 = match unit.trim().to_lowercase().as_str() {
        "" | "b" => 1.0,
        "k" | "kb" | "kib" => 1024.0,
        "m" | "mb" | "mib" => 1024.0 * 1024.0,
        "g" | "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" | "tib" => 1024.0f64.powi(4),
        _ => return Err(format!("invalid size unit in '{s}'")),
    };
    Ok((n * mult) as u64)
}

/// `YYYY-MM-DD HH:MM` in UTC for a Unix timestamp.
pub fn format_time(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", rem / 3600, rem / 60 % 60)
}

pub fn progress_line(p: &Progress, width: usize) -> String {
    let bar_w = 24usize;
    let bar = match p.fraction {
        Some(f) => {
            let filled = (f * bar_w as f64).round() as usize;
            format!("[{}{}] {:>3.0}%", "#".repeat(filled.min(bar_w)), "-".repeat(bar_w - filled.min(bar_w)), f * 100.0)
        }
        None => format!("[{}] ---%", "?".repeat(bar_w)),
    };
    let mut line = format!("{bar} {}", human_bytes(p.bytes_done));
    if let Some(t) = p.bytes_total {
        line.push_str(&format!("/{}", human_bytes(t)));
    }
    if p.speed_bps > 0.0 {
        line.push_str(&format!(" {}/s", human_bytes(p.speed_bps as u64)));
    }
    if let Some(eta) = p.eta_secs {
        line.push_str(&format!(" ETA {}", human_duration(eta)));
    }
    if let Some(c) = &p.current {
        let room = width.saturating_sub(line.chars().count() + 2);
        if room > 8 {
            let chars: Vec<char> = c.chars().collect();
            let shown: String = if chars.len() > room {
                std::iter::once('…').chain(chars[chars.len() - room + 1..].iter().copied()).collect()
            } else {
                c.clone()
            };
            line.push(' ');
            line.push_str(&sanitize(&shown));
        }
    }
    line
}

pub fn stderr_is_tty() -> bool {
    std::io::stderr().is_terminal()
}

pub fn clear_progress_line() {
    if stderr_is_tty() {
        let mut e = std::io::stderr();
        let _ = write!(e, "\r{}\r", " ".repeat(100));
        let _ = e.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(parse_size("10").unwrap(), 10);
        assert_eq!(parse_size("1K").unwrap(), 1024);
        assert_eq!(parse_size("2g").unwrap(), 2 * 1024 * 1024 * 1024);
        assert_eq!(parse_size("1.5MiB").unwrap(), 1_572_864);
        assert!(parse_size("x").is_err());
        assert!(parse_size("5q").is_err());
        assert_eq!(human_bytes(1536), "1.5 KiB");
        assert_eq!(human_bytes(12), "12 B");
    }

    #[test]
    fn terminal_escapes_in_names_are_neutralised() {
        assert_eq!(sanitize("dir/tệp đẹp.txt"), "dir/tệp đẹp.txt");
        assert_eq!(sanitize("a\x1b[2J\x1b]0;pwn\x07b"), "a\\u{1b}[2J\\u{1b}]0;pwn\\u{7}b");
        assert_eq!(sanitize("x\r\ny\u{202e}txt.exe"), "x\\u{d}\\u{a}y\\u{202e}txt.exe");
        assert_eq!(sanitize("a\u{9b}b"), "a\\u{9b}b");
    }

    #[test]
    fn times() {
        assert_eq!(format_time(0), "1970-01-01 00:00");
        assert_eq!(format_time(1_700_000_000), "2023-11-14 22:13");
        assert_eq!(format_time(951_782_400), "2000-02-29 00:00");
    }
}
