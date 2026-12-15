//! Event records shared by the narration code.

use std::time::{SystemTime, UNIX_EPOCH};

/// A narration event (`#:transparent` becomes `Debug`).
///
/// Racket's accessors (`event-kind`, `event-who`, ...) are the public fields here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub kind: String,
    pub who: String,
    pub why: String,
    pub started: String,
    pub ended: String,
    pub duration_ms: u64,
    pub data: String,
    pub redacted: bool,
}

pub fn make_event(
    kind: &str,
    who: &str,
    why: &str,
    started: &str,
    ended: &str,
    duration_ms: u64,
    data: &str,
    redacted: bool,
) -> Result<Event, String> {
    if why.trim().is_empty() {
        // stays in Racket: error-of raises a Racket exception (raise-shared.rkt); the nearest Rust
        // equivalent is returning the message as Err instead of building an Event.
        return Err(format!(
            "{who}: the event record: an event was made with no reason; \
             say why the event happened, at intent level"
        ));
    }
    Ok(Event {
        kind: kind.to_string(),
        who: who.to_string(),
        why: why.to_string(),
        started: started.to_string(),
        ended: ended.to_string(),
        duration_ms,
        data: data.to_string(),
        redacted,
    })
}

pub fn utc_now() -> String {
    // stays in Racket: current-seconds is a runtime clock; nearest Rust is SystemTime.
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (year, month, day, hour, minute, second) = utc_parts(secs);
    format!(
        "{}-{}-{}T{}:{}:{}Z",
        year,
        two_digits(month),
        two_digits(day),
        two_digits(hour),
        two_digits(minute),
        two_digits(second)
    )
}

pub fn two_digits(n: u32) -> String {
    if n < 10 {
        format!("0{n}")
    } else {
        n.to_string()
    }
}

pub fn monotonic_ms() -> u64 {
    // stays in Racket: current-inexact-milliseconds is a runtime clock; nearest Rust is
    // SystemTime since the epoch, rounded to whole milliseconds.
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    ((elapsed.as_micros() + 500) / 1000) as u64
}

/// Splits seconds since the epoch into UTC date and time fields.
fn utc_parts(secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = (rem / 3_600) as u32;
    let minute = ((rem % 3_600) / 60) as u32;
    let second = (rem % 60) as u32;
    (year, month, day, hour, minute, second)
}

/// Days since 1970-01-01 to a civil (year, month, day) date.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}
