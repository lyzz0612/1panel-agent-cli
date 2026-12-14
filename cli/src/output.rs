//! 观测类命令共用的输出约定(openspec cli-output)。
//!
//! - `--json`:stdout 只写一份 JSON 文档,一次写完;提示一律走 stderr
//! - 列表类统一为 `{"items": [...], "total": N}`
//! - 默认先脱敏再输出

use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// 把结果文档写到 stdout(先脱敏)。
pub fn emit_json(value: &Value) -> Result<()> {
    let text = serde_json::to_string_pretty(&crate::commands::redact(value))?;
    println!("{text}");
    Ok(())
}

/// 列表类结果的统一形态。
pub fn list_doc(items: Vec<Value>, total: i64) -> Value {
    json!({ "items": items, "total": total })
}

/// 人读表格:按列宽左对齐,宽度按显示宽度(CJK 记 2)计算。
pub fn table(headers: &[&str], rows: &[Vec<String>]) {
    let mut widths: Vec<usize> = headers.iter().map(|h| display_width(h)).collect();
    for row in rows {
        for (i, cell) in row.iter().enumerate() {
            if i < widths.len() {
                widths[i] = widths[i].max(display_width(cell));
            }
        }
    }
    let line = |cells: Vec<&str>| {
        let last = cells.len().saturating_sub(1);
        let mut out = String::new();
        for (i, cell) in cells.iter().enumerate() {
            out.push_str(cell);
            // 最后一列不补空格,避免行尾拖空白
            if i < last {
                let pad = widths[i].saturating_sub(display_width(cell)) + 2;
                out.push_str(&" ".repeat(pad));
            }
        }
        println!("{out}");
    };
    line(headers.to_vec());
    for row in rows {
        line(row.iter().map(String::as_str).collect());
    }
}

pub fn display_width(s: &str) -> usize {
    s.chars().map(|c| if is_wide(c) { 2 } else { 1 }).sum()
}

fn is_wide(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF |
        0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6)
}

/// 超过宽度截断并加省略号(按显示宽度)。
pub fn truncate(s: &str, max: usize) -> String {
    if display_width(s) <= max {
        return s.to_string();
    }

    let mut out = String::new();
    let mut w = 0;
    for c in s.chars() {
        let cw = if is_wide(c) { 2 } else { 1 };
        if w + cw > max.saturating_sub(1) {
            break;
        }
        out.push(c);
        w += cw;
    }
    out.push('…');
    out
}

/// 字节数转可读单位。
pub fn human_bytes(bytes: f64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut v = bytes;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{v:.0} {}", UNITS[i])
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

/// 面板时间(RFC3339,可能带纳秒与时区)压成 `YYYY-MM-DD HH:MM:SS`。
pub fn short_time(s: &str) -> String {
    let s = s.trim();
    if s.len() >= 19 && s.as_bytes().get(10) == Some(&b'T') {
        return format!("{} {}", &s[..10], &s[11..19]);
    }
    s.to_string()
}

pub fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}

// ===================== 时间入参 =====================

/// 解析相对时长 `30s` / `10m` / `1h` / `2d`。
pub fn parse_duration(raw: &str) -> Option<Duration> {
    let raw = raw.trim();
    let (num, unit) = raw.split_at(raw.find(|c: char| !c.is_ascii_digit())?);
    let n: u64 = num.parse().ok()?;
    let secs = match unit {
        "s" => n,
        "m" => n * 60,
        "h" => n * 3600,
        "d" => n * 86400,
        _ => return None,
    };
    Some(Duration::from_secs(secs))
}

/// unix 秒转 RFC3339(UTC)。
pub fn rfc3339_utc(unix: i64) -> String {
    let days = unix.div_euclid(86400);
    let rem = unix.rem_euclid(86400);
    let (y, mo, d) = civil_from_days(days);
    format!(
        "{y:04}-{mo:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as i64;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as i64, d)
}

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 粗校验 RFC3339:`YYYY-MM-DDTHH:MM:SS` 开头,后接 `Z` / 时区 / 小数秒。
fn looks_rfc3339(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() < 20 {
        return false;
    }

    let digits = |r: std::ops::Range<usize>| r.into_iter().all(|i| b[i].is_ascii_digit());
    digits(0..4)
        && b[4] == b'-'
        && digits(5..7)
        && b[7] == b'-'
        && digits(8..10)
        && (b[10] == b'T' || b[10] == b't')
        && digits(11..13)
        && b[13] == b':'
        && digits(14..16)
        && b[16] == b':'
        && digits(17..19)
        && matches!(b[19], b'Z' | b'z' | b'+' | b'-' | b'.')
}

/// 时间点:相对时长(相对于 `now`,往前推)或 RFC3339,统一输出 RFC3339。
pub fn parse_instant(raw: &str, now: i64) -> Result<String> {
    let raw = raw.trim();
    if let Some(d) = parse_duration(raw) {
        return Ok(rfc3339_utc(now - d.as_secs() as i64));
    }

    if looks_rfc3339(raw) {
        return Ok(raw.to_string());
    }

    Err(anyhow!(
        "无法解析时间 {raw:?}:请用相对时长(如 30s / 10m / 1h / 2d)或 RFC3339(如 2026-12-14T08:00:00+08:00)"
    ))
}

/// 时间范围:相对时长(到现在为止)或 `开始/结束`(两端各自是时间点)。
pub fn parse_range(raw: &str, now: i64) -> Result<(String, String)> {
    let raw = raw.trim();
    if let Some((a, b)) = raw.split_once('/') {
        return Ok((parse_instant(a, now)?, parse_instant(b, now)?));
    }

    if parse_duration(raw).is_some() {
        return Ok((parse_instant(raw, now)?, rfc3339_utc(now)));
    }

    Err(anyhow!(
        "无法解析时间范围 {raw:?}:请用相对时长(如 1h / 24h)或 `开始/结束`(两端为 RFC3339 或相对时长)"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(parse_duration("10m"), Some(Duration::from_secs(600)));
        assert_eq!(parse_duration("2d"), Some(Duration::from_secs(172800)));
        assert_eq!(parse_duration("1h"), Some(Duration::from_secs(3600)));
        assert_eq!(parse_duration("10"), None);
        assert_eq!(parse_duration("m"), None);
        assert_eq!(parse_duration("10w"), None);
    }

    #[test]
    fn instants_and_ranges() {
        let now = 1_797_213_600; // 2026-12-14T02:00:00Z
        assert_eq!(rfc3339_utc(now), "2026-12-14T02:00:00Z");
        assert_eq!(parse_instant("10m", now).unwrap(), "2026-12-14T01:50:00Z");
        assert_eq!(
            parse_instant("2026-12-14T08:00:00+08:00", now).unwrap(),
            "2026-12-14T08:00:00+08:00"
        );
        assert!(parse_instant("yesterday", now).is_err());
        assert!(parse_instant("2026-12-14", now).is_err());

        let (s, e) = parse_range("1h", now).unwrap();
        assert_eq!((s.as_str(), e.as_str()), ("2026-12-14T01:00:00Z", "2026-12-14T02:00:00Z"));
        let (s, e) = parse_range("2026-12-14T00:00:00Z/30m", now).unwrap();
        assert_eq!((s.as_str(), e.as_str()), ("2026-12-14T00:00:00Z", "2026-12-14T01:30:00Z"));
        assert!(parse_range("2026-12-14T00:00:00Z", now).is_err());
    }

    #[test]
    fn widths_and_truncation() {
        assert_eq!(display_width("容器ab"), 6);
        assert_eq!(truncate("abcdefgh", 5), "abcd…");
        assert_eq!(truncate("容器容器", 5), "容器…");
        assert_eq!(truncate("abc", 5), "abc");
    }

    #[test]
    fn misc_formatting() {
        assert_eq!(human_bytes(512.0), "512 B");
        assert_eq!(human_bytes(3765972992.0), "3.5 GB");
        assert_eq!(short_time("2026-12-14T17:05:13.054468511+08:00"), "2026-12-14 17:05:13");
        assert_eq!(short_time("2026-12-15 03:00:00"), "2026-12-15 03:00:00");
    }

    #[test]
    fn json_output_is_redacted() {
        let doc = list_doc(vec![json!({"name": "a", "password": "p"})], 1);
        let red = crate::commands::redact(&doc);
        assert_eq!(red["items"][0]["password"], "***REDACTED***");
        assert_eq!(red["total"], 1);
    }
}
