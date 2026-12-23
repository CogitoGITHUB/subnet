//! One job: the bar clock's text -- the time, the date, the day's name, and
//! the stamp that fits a rule line -- from one reading of the clock.
//!
//! The clock is read with `std::time::SystemTime`, which is the wall clock in
//! UTC: std has no local time zone, so a caller that wants another one shifts
//! the seconds it passes to [`DateParts::from_unix_seconds`]. The fields are
//! also accepted as one text, "hour minute second year month day week-day",
//! so a test can name any moment.

use std::time::{SystemTime, UNIX_EPOCH};

/// The week day names, Sunday first: the week day is 0 for Sunday.
pub const DAY_NAMES: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/// The month names, January first: the month is 1 for January.
pub const MONTH_NAMES: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// The seconds in a day.
const DAY_SECONDS: i64 = 86_400;

/// One reading of the clock: the hour, minute, second, year, month, day and
/// week day, in that order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DateParts {
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub week_day: u32,
}

/// The year, month and day of a count of days since 1970-01-01, by Howard
/// Hinnant's civil-from-days: exact for negative counts too.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32; // [1, 12]
    let year = year + i64::from(month <= 2);
    (year, month, day)
}

impl DateParts {
    /// Read "hour minute second year month day week-day"; a field that is
    /// missing or not a number is 0, and a negative count is 0.
    pub fn from_text(text: &str) -> DateParts {
        let number = |at: usize| -> i64 {
            text.split_whitespace()
                .nth(at)
                .and_then(|field| field.parse().ok())
                .unwrap_or(0)
        };
        DateParts {
            hour: number(0).max(0) as u32,
            minute: number(1).max(0) as u32,
            second: number(2).max(0) as u32,
            year: number(3),
            month: number(4).max(0) as u32,
            day: number(5).max(0) as u32,
            week_day: number(6).max(0) as u32,
        }
    }

    /// Read a count of seconds since 1970-01-01 00:00:00 UTC, as
    /// `SystemTime` counts them: the fields a `localtime` would give, but in
    /// UTC, and the week day with Sunday as 0. A count before the epoch is
    /// read the same way as one after it.
    pub fn from_unix_seconds(seconds: i64) -> DateParts {
        let days = seconds.div_euclid(DAY_SECONDS);
        let of_day = seconds.rem_euclid(DAY_SECONDS);
        let (year, month, day) = civil_from_days(days);
        DateParts {
            hour: (of_day / 3_600) as u32,
            minute: (of_day % 3_600 / 60) as u32,
            second: (of_day % 60) as u32,
            year,
            month,
            day,
            // 1970-01-01 was a Thursday, and Sunday is 0.
            week_day: (days + 4).rem_euclid(7) as u32,
        }
    }
}

/// One reading of the clock now, in UTC.
pub fn now_parts() -> DateParts {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(after) => DateParts::from_unix_seconds(after.as_secs() as i64),
        Err(before) => DateParts::from_unix_seconds(-(before.duration().as_secs() as i64)),
    }
}

/// The fields as one text, in the order [`DateParts::from_text`] reads them.
pub fn parts_text(d: &DateParts) -> String {
    format!(
        "{} {} {} {} {} {} {}",
        d.hour, d.minute, d.second, d.year, d.month, d.day, d.week_day
    )
}

/// The name of a week day, "" when there is no such day.
fn day_name(week_day: u32) -> &'static str {
    DAY_NAMES.get(week_day as usize).copied().unwrap_or("")
}

/// The name of a month, "" when there is no such month.
fn month_name(month: u32) -> &'static str {
    month
        .checked_sub(1)
        .and_then(|at| MONTH_NAMES.get(at as usize))
        .copied()
        .unwrap_or("")
}

/// A count as at least two digits: which pads anything below ten with a
/// zero -- even a negative count, as "0-1".
pub fn two(n: i64) -> String {
    if n < 10 {
        format!("0{}", n)
    } else {
        n.to_string()
    }
}

/// The hour's name: the part of the day it falls in.
pub fn clock_day_part(hour: u32) -> &'static str {
    match hour {
        0..=5 => "Night",
        6..=11 => "Morning",
        12..=13 => "Midday",
        14..=17 => "Afternoon",
        _ => "Evening",
    }
}

/// The parts that are there, joined by two spaces.
pub fn clock_join(parts: &[Option<&str>]) -> String {
    let mut out = String::new();
    for part in parts.iter().flatten() {
        if out.is_empty() {
            out.push_str(part);
        } else {
            out.push_str("  ");
            out.push_str(part);
        }
    }
    out
}

/// The time of day as "HH:MM".
pub fn clock_time(d: &DateParts) -> String {
    format!("{}:{}", two(d.hour as i64), two(d.minute as i64))
}

/// The date as "Day D Mon".
pub fn clock_date(d: &DateParts) -> String {
    format!(
        "{} {} {}",
        day_name(d.week_day),
        d.day,
        month_name(d.month)
    )
}

/// The longest stamp that fits `room` characters: the part of the day, the
/// time and the date, each left out when it is not asked for, and the date's
/// week day dropped before its year. "" when nothing fits, as when `room` is
/// negative.
pub fn clock_stamp(room: isize, time: bool, date: bool, d: &DateParts) -> String {
    let hour = d.hour;
    let hm = clock_time(d);
    let hms = format!("{}:{}", hm, two(d.second as i64));
    let ymd = format!(
        "{}-{}-{}",
        d.year,
        two(d.month as i64),
        two(d.day as i64)
    );
    let part = clock_day_part(hour);
    let dated_weekday = format!("{} {}", ymd, day_name(d.week_day));

    let variants = [
        clock_join(&[
            if time { Some(part) } else { None },
            if time { Some(hms.as_str()) } else { None },
            if date {
                Some(dated_weekday.as_str())
            } else {
                None
            },
        ]),
        clock_join(&[
            if time { Some(part) } else { None },
            if time { Some(hms.as_str()) } else { None },
            if date { Some(ymd.as_str()) } else { None },
        ]),
        clock_join(&[
            if time { Some(hms.as_str()) } else { None },
            if date { Some(ymd.as_str()) } else { None },
        ]),
        clock_join(&[
            if time { Some(hm.as_str()) } else { None },
            if date { Some(ymd.as_str()) } else { None },
        ]),
        clock_join(&[if time { Some(hm.as_str()) } else { None }]),
        String::new(),
    ];
    for variant in &variants {
        if variant.chars().count() as isize <= room {
            return variant.clone();
        }
    }
    String::new()
}

/// A rule between two ends, with the stamp set into it when one fits: the
/// ends and ─ across the width, or ─, "┤ stamp ├", ─ and the right end.
pub fn clock_rule_line(
    l: &str,
    r: &str,
    width: usize,
    time: bool,
    date: bool,
    d: &DateParts,
) -> String {
    let gap = 4;
    let text = clock_stamp(width as isize - 10, time, date, d);
    if text.is_empty() {
        return format!("{}{}{}", l, "─".repeat(width.saturating_sub(2)), r);
    }
    let used = 4 + text.chars().count() + gap;
    format!(
        "{}{}┤ {} ├{}{}",
        l,
        "─".repeat(width.saturating_sub(2 + used)),
        text,
        "─".repeat(gap),
        r
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Friday, 2 January 2026, 09:05:03.
    fn friday() -> DateParts {
        DateParts {
            hour: 9,
            minute: 5,
            second: 3,
            year: 2026,
            month: 1,
            day: 2,
            week_day: 5,
        }
    }

    #[test]
    fn the_names_are_a_week_and_a_year() {
        assert_eq!(DAY_NAMES.len(), 7);
        assert_eq!(DAY_NAMES[0], "Sun");
        assert_eq!(DAY_NAMES[6], "Sat");
        assert_eq!(MONTH_NAMES.len(), 12);
        assert_eq!(MONTH_NAMES[0], "Jan");
        assert_eq!(MONTH_NAMES[11], "Dec");
        assert_eq!(day_name(0), "Sun");
        assert_eq!(day_name(5), "Fri");
        assert_eq!(day_name(7), "");
        assert_eq!(month_name(1), "Jan");
        assert_eq!(month_name(12), "Dec");
        assert_eq!(month_name(0), "");
        assert_eq!(month_name(13), "");
    }

    #[test]
    fn a_number_below_ten_gets_a_leading_zero() {
        assert_eq!(two(0), "00");
        assert_eq!(two(5), "05");
        assert_eq!(two(9), "09");
        assert_eq!(two(10), "10");
        assert_eq!(two(100), "100");
        // Anything below ten is padded, a negative count too.
        assert_eq!(two(-1), "0-1");
    }

    #[test]
    fn the_hour_names_its_part_of_the_day() {
        assert_eq!(clock_day_part(0), "Night");
        assert_eq!(clock_day_part(5), "Night");
        assert_eq!(clock_day_part(6), "Morning");
        assert_eq!(clock_day_part(11), "Morning");
        assert_eq!(clock_day_part(12), "Midday");
        assert_eq!(clock_day_part(13), "Midday");
        assert_eq!(clock_day_part(14), "Afternoon");
        assert_eq!(clock_day_part(17), "Afternoon");
        assert_eq!(clock_day_part(18), "Evening");
        assert_eq!(clock_day_part(23), "Evening");
    }

    #[test]
    fn the_join_skips_what_is_absent() {
        assert_eq!(clock_join(&[]), "");
        assert_eq!(clock_join(&[None, None]), "");
        assert_eq!(clock_join(&[Some("a")]), "a");
        assert_eq!(clock_join(&[Some("a"), None, Some("b")]), "a  b");
        // An empty part leaves the join empty, so the next part starts it.
        assert_eq!(clock_join(&[Some(""), Some("x")]), "x");
    }

    #[test]
    fn the_time_and_the_date_are_two_fields_each() {
        assert_eq!(clock_time(&friday()), "09:05");
        assert_eq!(clock_date(&friday()), "Fri 2 Jan");
        let midnight = DateParts {
            hour: 0,
            minute: 0,
            day: 31,
            month: 12,
            week_day: 3,
            ..DateParts::default()
        };
        assert_eq!(clock_time(&midnight), "00:00");
        assert_eq!(clock_date(&midnight), "Wed 31 Dec");
    }

    #[test]
    fn the_stamp_picks_the_longest_that_fits() {
        let d = friday();
        assert_eq!(
            clock_stamp(33, true, true, &d),
            "Morning  09:05:03  2026-01-02 Fri"
        );
        assert_eq!(clock_stamp(32, true, true, &d), "Morning  09:05:03  2026-01-02");
        assert_eq!(clock_stamp(29, true, true, &d), "Morning  09:05:03  2026-01-02");
        assert_eq!(clock_stamp(28, true, true, &d), "09:05:03  2026-01-02");
        assert_eq!(clock_stamp(19, true, true, &d), "09:05  2026-01-02");
        assert_eq!(clock_stamp(17, true, true, &d), "09:05  2026-01-02");
        assert_eq!(clock_stamp(16, true, true, &d), "09:05");
        assert_eq!(clock_stamp(5, true, true, &d), "09:05");
        assert_eq!(clock_stamp(4, true, true, &d), "");
        assert_eq!(clock_stamp(0, true, true, &d), "");
        assert_eq!(clock_stamp(-1, true, true, &d), "");
    }

    #[test]
    fn the_stamp_leaves_out_what_is_not_asked_for() {
        let d = friday();
        assert_eq!(clock_stamp(100, false, false, &d), "");
        assert_eq!(clock_stamp(100, true, false, &d), "Morning  09:05:03");
        assert_eq!(clock_stamp(100, false, true, &d), "2026-01-02 Fri");
        assert_eq!(clock_stamp(100, false, true, &DateParts { month: 2, day: 9, year: 2026, week_day: 1, ..DateParts::default() }), "2026-02-09 Mon");
    }

    #[test]
    fn a_rule_without_a_stamp_is_all_fill() {
        let d = friday();
        assert_eq!(clock_rule_line("├", "┤", 12, true, true, &d), "├──────────┤");
        assert_eq!(clock_rule_line("+", "+", 2, true, true, &d), "++");
        assert_eq!(clock_rule_line("+", "+", 0, true, true, &d), "++");
    }

    #[test]
    fn a_rule_holds_the_stamp() {
        let d = friday();
        assert_eq!(
            clock_rule_line("├", "┤", 50, true, true, &d),
            "├───────┤ Morning  09:05:03  2026-01-02 Fri ├────┤"
        );
        assert_eq!(
            clock_rule_line("├", "┤", 42, true, true, &d),
            "├───┤ Morning  09:05:03  2026-01-02 ├────┤"
        );
    }

    #[test]
    fn the_date_text_is_read_in_order() {
        assert_eq!(DateParts::from_text("9 5 3 2026 1 2 5"), friday());
        assert_eq!(DateParts::from_text(""), DateParts::default());
        assert_eq!(
            DateParts::from_text("1 2 x 4"),
            DateParts {
                hour: 1,
                minute: 2,
                year: 4,
                ..DateParts::default()
            }
        );
        assert_eq!(
            DateParts::from_text("-1 2"),
            DateParts {
                minute: 2,
                ..DateParts::default()
            }
        );
        assert_eq!(parts_text(&friday()), "9 5 3 2026 1 2 5");
    }

    #[test]
    fn seconds_are_read_as_the_fields_they_hold() {
        assert_eq!(
            DateParts::from_unix_seconds(0),
            DateParts {
                year: 1970,
                month: 1,
                day: 1,
                week_day: 4,
                ..DateParts::default()
            }
        );
        // Friday, 2 January 2026, 09:05:03 UTC.
        assert_eq!(DateParts::from_unix_seconds(1_767_344_703), friday());
        // A count before the epoch reads backwards from 1970.
        assert_eq!(
            DateParts::from_unix_seconds(-1),
            DateParts {
                hour: 23,
                minute: 59,
                second: 59,
                year: 1969,
                month: 12,
                day: 31,
                week_day: 3,
            }
        );
    }
}
