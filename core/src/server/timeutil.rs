// OpenSvn original code. Time helpers for server management (no date crate).

use std::time::{SystemTime, UNIX_EPOCH};

/// Seconds since the Unix epoch.
pub fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// A calendar time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Civil {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The calendar time of `secs` (seconds since the epoch, already shifted to the wanted zone).
pub fn civil_from_unix(secs: i64) -> Civil {
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    Civil {
        year,
        month,
        day,
        hour: (rem / 3600) as u32,
        minute: (rem % 3600 / 60) as u32,
        second: (rem % 60) as u32,
    }
}

/// `2026-12-19T15:02:01Z`.
pub fn format_utc(secs: i64) -> String {
    let c = civil_from_unix(secs);
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", c.year, c.month, c.day, c.hour, c.minute, c.second)
}

/// Parse `2026-12-19 13:25:28 -0800 (Sat, 19 Dec 2026)` (what `svnlook date` prints) to UTC seconds.
pub fn parse_svnlook_date(text: &str) -> Option<i64> {
    let mut parts = text.split_whitespace();
    let date = parts.next()?;
    let time = parts.next()?;
    let zone = parts.next().unwrap_or("+0000");
    let mut d = date.split('-');
    let (y, mo, da): (i64, u32, u32) = (d.next()?.parse().ok()?, d.next()?.parse().ok()?, d.next()?.parse().ok()?);
    let mut t = time.split(':');
    let (h, mi, s): (i64, i64, i64) = (t.next()?.parse().ok()?, t.next()?.parse().ok()?, t.next()?.parse().ok()?);
    let sign = if zone.starts_with('-') { -1 } else { 1 };
    let digits = zone.trim_start_matches(['+', '-']);
    let offset = if digits.len() == 4 {
        let zh: i64 = digits[..2].parse().ok()?;
        let zm: i64 = digits[2..].parse().ok()?;
        sign * (zh * 3600 + zm * 60)
    } else {
        0
    };
    Some(days_from_civil(y, mo, da) * 86400 + h * 3600 + mi * 60 + s - offset)
}

/// The local calendar time now.
pub fn local_now() -> Civil {
    local_civil(unix_now())
}

#[cfg(unix)]
pub fn local_civil(secs: i64) -> Civil {
    // SAFETY: localtime_r only writes into the tm we pass.
    unsafe {
        let t: libc::time_t = secs as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return civil_from_unix(secs);
        }
        Civil {
            year: tm.tm_year as i64 + 1900,
            month: (tm.tm_mon + 1) as u32,
            day: tm.tm_mday as u32,
            hour: tm.tm_hour as u32,
            minute: tm.tm_min as u32,
            second: tm.tm_sec as u32,
        }
    }
}

#[cfg(windows)]
pub fn local_civil(secs: i64) -> Civil {
    #[repr(C)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        millis: u16,
    }
    extern "system" {
        fn GetLocalTime(out: *mut SystemTime);
    }
    // Windows has no cheap thread-safe conversion of an arbitrary time without extra
    // bindings; the offset of "now" is good enough for time stamps and the schedule.
    let mut st = SystemTime { year: 0, month: 0, day_of_week: 0, day: 0, hour: 0, minute: 0, second: 0, millis: 0 };
    // SAFETY: GetLocalTime fills the struct we pass.
    unsafe { GetLocalTime(&mut st) };
    let local_now = days_from_civil(st.year as i64, st.month as u32, st.day as u32) * 86400
        + st.hour as i64 * 3600
        + st.minute as i64 * 60
        + st.second as i64;
    let offset = local_now - unix_now();
    civil_from_unix(secs + offset)
}

/// `20261219-153204` (local time), used in file and directory names.
pub fn stamp_local(secs: i64) -> String {
    let c = local_civil(secs);
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", c.year, c.month, c.day, c.hour, c.minute, c.second)
}

/// Day of the week of a calendar time: 0 = Sunday .. 6 = Saturday.
pub fn weekday_of(c: &Civil) -> u8 {
    // 1970-01-01 was a Thursday (4).
    (days_from_civil(c.year, c.month, c.day) + 4).rem_euclid(7) as u8
}

/// `2026-12-19` (local).
pub fn date_local(secs: i64) -> String {
    let c = local_civil(secs);
    format!("{:04}-{:02}-{:02}", c.year, c.month, c.day)
}

/// Seconds since the epoch of a `YYYYMMDD-HHMMSS` stamp read as local time (best effort).
pub fn parse_stamp_local(stamp: &str) -> Option<i64> {
    let stamp = stamp.get(..15)?;
    let (d, t) = stamp.split_once('-')?;
    if d.len() != 8 || t.len() != 6 || !d.bytes().chain(t.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (y, mo, da): (i64, u32, u32) = (d[..4].parse().ok()?, d[4..6].parse().ok()?, d[6..].parse().ok()?);
    let (h, mi, s): (i64, i64, i64) = (t[..2].parse().ok()?, t[2..4].parse().ok()?, t[4..].parse().ok()?);
    let naive = days_from_civil(y, mo, da) * 86400 + h * 3600 + mi * 60 + s;
    // Shift by the zone offset in effect at that moment.
    let guess = local_civil(naive);
    let shown = days_from_civil(guess.year, guess.month, guess.day) * 86400
        + guess.hour as i64 * 3600
        + guess.minute as i64 * 60
        + guess.second as i64;
    Some(naive - (shown - naive))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_round_trip() {
        let secs = days_from_civil(2026, 12, 19) * 86400 + 15 * 3600 + 2 * 60 + 1;
        assert_eq!(format_utc(secs), "2026-12-19T15:02:01Z");
    }

    #[test]
    fn svnlook_date_is_converted_to_utc() {
        let secs = parse_svnlook_date("2026-12-19 13:25:28 -0800 (Sat, 19 Dec 2026)").unwrap();
        assert_eq!(format_utc(secs), "2026-12-19T21:25:28Z");
        let secs = parse_svnlook_date("2026-12-19 08:00:00 +0800 (Sat, 19 Dec 2026)").unwrap();
        assert_eq!(format_utc(secs), "2026-12-19T00:00:00Z");
    }

    #[test]
    fn stamps_parse_back() {
        let now = unix_now();
        let stamp = stamp_local(now);
        assert_eq!(parse_stamp_local(&stamp), Some(now));
    }
}
