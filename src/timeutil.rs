//! 時刻の最小ユーティリティ（外部クレートを増やさない）
//!
//! ロイロの `expiry` などは RFC3339（`2026-11-30T14:59:59.000+09:00`）で返る。

/// RFC3339 / ISO8601 を unix 秒へ。解釈できなければ None。
pub fn parse_rfc3339(s: &str) -> Option<i64> {
    let s = s.trim();
    let (date, rest) = s.split_once('T').or_else(|| s.split_once(' '))?;

    let mut d = date.split('-');
    let year: i64 = d.next()?.parse().ok()?;
    let month: i64 = d.next()?.parse().ok()?;
    let day: i64 = d.next()?.parse().ok()?;

    // 時刻とタイムゾーンを分ける（Z / +09:00 / -0500）
    let tz_at = rest.find(['Z', '+', '-']).unwrap_or(rest.len());
    let (hms, tz) = rest.split_at(tz_at);

    let mut offset = 0i64;
    if !tz.is_empty() && tz != "Z" {
        let sign = if tz.starts_with('-') { -1 } else { 1 };
        let t = &tz[1..];
        let (oh, om) = t.split_once(':').unwrap_or((t, "0"));
        let oh: i64 = oh.parse().ok()?;
        let om: i64 = om.parse().ok()?;
        offset = sign * (oh * 3600 + om * 60);
    }

    let mut it = hms.split(':');
    let hour: i64 = it.next()?.parse().ok()?;
    let minute: i64 = it.next()?.parse().ok()?;
    let sec: i64 = it.next().unwrap_or("0").split('.').next()?.parse().ok()?;

    Some(days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + sec - offset)
}

/// 1970-01-01 からの日数（Howard Hinnant の days_from_civil）
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_jst() {
        // 2026-11-30T14:59:59+09:00 = 2026-11-30T05:59:59Z
        let t = parse_rfc3339("2026-11-30T14:59:59.000+09:00").unwrap();
        assert_eq!(t, 1_796_018_399);
    }

    #[test]
    fn parses_utc() {
        assert_eq!(parse_rfc3339("1970-01-01T00:00:00Z"), Some(0));
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse_rfc3339("nope").is_none());
    }
}
