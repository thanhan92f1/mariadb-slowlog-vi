//! Small civil-time helpers.
//!
//! Slow logs carry either Unix timestamps (`SET timestamp=...`) or wall-clock
//! times without a zone (`# Time: 261228 10:15:30`). Everything is converted to
//! Unix seconds; wall-clock values are interpreted with a fixed UTC offset so no
//! time-zone database is needed.

const SECS_PER_DAY: i64 = 86_400;

/// Days since 1970-01-01 for a proleptic Gregorian date.
pub fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Inverse of [`days_from_civil`]: `(year, month, day)`.
pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// Parses a UTC offset such as `+07:00`, `-05:30`, `+07` or `Z` into seconds.
pub fn parse_offset(input: &str) -> Option<i64> {
    let s = input.trim();
    if s.eq_ignore_ascii_case("z") {
        return Some(0);
    }
    let (sign, rest) = match s.as_bytes().first()? {
        b'+' => (1, &s[1..]),
        b'-' => (-1, &s[1..]),
        _ => return None,
    };
    let (hours, minutes) = rest.split_once(':').unwrap_or((rest, "00"));
    let hours = two_digits(hours)?;
    let minutes = two_digits(minutes)?;
    if hours > 14 || minutes > 59 {
        return None;
    }
    Some(sign * (hours * 3_600 + minutes * 60))
}

fn two_digits(s: &str) -> Option<i64> {
    if s.len() == 2 && s.bytes().all(|b| b.is_ascii_digit()) {
        s.parse().ok()
    } else {
        None
    }
}

/// Parses `H:MM`, `HH:MM:SS` or `HH:MM:SS.ffffff` into seconds after midnight.
fn parse_clock(s: &str) -> Option<i64> {
    let whole = s.trim().split('.').next()?;
    let mut parts = whole.split(':');
    let hours: u32 = parts.next()?.parse().ok()?;
    let minutes: u32 = parts.next()?.parse().ok()?;
    let seconds: u32 = match parts.next() {
        Some(p) => p.parse().ok()?,
        None => 0,
    };
    if parts.next().is_some() || hours > 23 || minutes > 59 || seconds > 60 {
        return None;
    }
    Some(i64::from(hours * 3_600 + minutes * 60 + seconds))
}

/// Splits a trailing `Z` or `±HH:MM` zone designator off a date-time string.
fn split_zone(s: &str) -> (&str, Option<i64>) {
    if let Some(body) = s.strip_suffix(['Z', 'z']) {
        return (body, Some(0));
    }
    if s.len() > 6 && s.is_char_boundary(s.len() - 6) {
        let (body, tail) = s.split_at(s.len() - 6);
        if body.contains(['T', ' ']) {
            if let Some(offset) = parse_offset(tail) {
                return (body, Some(offset));
            }
        }
    }
    (s, None)
}

fn date_to_days(date: &str) -> Option<i64> {
    let mut parts = date.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    let valid = parts.next().is_none() && (1..=12).contains(&month) && (1..=31).contains(&day);
    valid.then(|| days_from_civil(year, month, day))
}

/// Parses `YYYY-MM-DD[( |T)HH:MM[:SS[.f]]][Z|±HH:MM]` or `@<unix seconds>`.
///
/// Values without an explicit zone are interpreted with `default_offset`.
pub fn parse_datetime(input: &str, default_offset: i64) -> Option<i64> {
    let s = input.trim();
    if let Some(epoch) = s.strip_prefix('@') {
        return epoch.parse().ok();
    }
    let (body, zone) = split_zone(s);
    let (date, clock) = match body.find(['T', ' ']) {
        Some(i) => (&body[..i], &body[i + 1..]),
        None => (body, ""),
    };
    let seconds = if clock.trim().is_empty() {
        0
    } else {
        parse_clock(clock)?
    };
    Some(date_to_days(date)? * SECS_PER_DAY + seconds - zone.unwrap_or(default_offset))
}

/// Parses the value of a `# Time:` header.
///
/// MariaDB writes `YYMMDD H:MM:SS` in server local time; MySQL 5.7+ writes an
/// ISO 8601 timestamp, usually in UTC with a `Z` suffix.
pub fn parse_log_time(input: &str, default_offset: i64) -> Option<i64> {
    let s = input.trim();
    if s.contains('-') {
        return parse_datetime(s, default_offset);
    }
    let (date, clock) = s.split_once(char::is_whitespace)?;
    if date.len() != 6 || !date.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let iso = format!("20{}-{}-{}", &date[0..2], &date[2..4], &date[4..6]);
    Some(date_to_days(&iso)? * SECS_PER_DAY + parse_clock(clock)? - default_offset)
}

/// Formats Unix seconds as `YYYY-MM-DD HH:MM:SS` shifted by `offset` seconds.
pub fn format_timestamp(ts: i64, offset: i64) -> String {
    let local = ts + offset;
    let (year, month, day) = civil_from_days(local.div_euclid(SECS_PER_DAY));
    let secs = local.rem_euclid(SECS_PER_DAY);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        secs / 3_600,
        secs % 3_600 / 60,
        secs % 60
    )
}

/// Formats an offset in seconds as `UTC+07:00`.
pub fn format_offset(offset: i64) -> String {
    let sign = if offset < 0 { '-' } else { '+' };
    let abs = offset.abs();
    format!("UTC{sign}{:02}:{:02}", abs / 3_600, abs % 3_600 / 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VN: i64 = 7 * 3_600;

    #[test]
    fn civil_round_trip() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        for days in [-1_000, 0, 11_017, 20_815, 60_000] {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
    }

    #[test]
    fn offsets() {
        assert_eq!(parse_offset("+07:00"), Some(VN));
        assert_eq!(parse_offset("+07"), Some(VN));
        assert_eq!(parse_offset("-05:30"), Some(-(5 * 3_600 + 30 * 60)));
        assert_eq!(parse_offset("Z"), Some(0));
        assert_eq!(parse_offset("7"), None);
        assert_eq!(parse_offset("+25:00"), None);
        assert_eq!(format_offset(VN), "UTC+07:00");
        assert_eq!(format_offset(-90 * 60), "UTC-01:30");
    }

    #[test]
    fn mariadb_time_header_uses_offset() {
        assert_eq!(parse_log_time("261228 10:15:30", VN), Some(1_798_427_730));
        assert_eq!(parse_log_time("261228  3:15:30", 0), Some(1_798_427_730));
        assert_eq!(parse_log_time("2612 10:15:30", 0), None);
    }

    #[test]
    fn mysql_time_header_is_utc() {
        assert_eq!(
            parse_log_time("2026-12-28T03:20:01.123456Z", VN),
            Some(1_798_428_001)
        );
        assert_eq!(
            parse_log_time("2026-12-28T10:20:01.123456+07:00", 0),
            Some(1_798_428_001)
        );
    }

    #[test]
    fn datetime_arguments() {
        assert_eq!(
            parse_datetime("2026-12-28 10:15:30", VN),
            Some(1_798_427_730)
        );
        assert_eq!(
            parse_datetime("2026-12-28T03:15:30Z", VN),
            Some(1_798_427_730)
        );
        assert_eq!(parse_datetime("2026-12-28", 0), Some(1_798_416_000));
        assert_eq!(parse_datetime("@1798427730", VN), Some(1_798_427_730));
        assert_eq!(parse_datetime("28/12/2026", 0), None);
        assert_eq!(parse_datetime("2026-13-01", 0), None);
    }

    #[test]
    fn formats_local_time() {
        assert_eq!(format_timestamp(1_798_427_730, VN), "2026-12-28 10:15:30");
        assert_eq!(format_timestamp(1_798_427_730, 0), "2026-12-28 03:15:30");
    }
}
