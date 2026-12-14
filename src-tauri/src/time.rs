//! Small date helpers on top of jiff. All dates here are calendar dates; timestamps are unix seconds.

use jiff::{civil::Date, tz::TimeZone, Timestamp, ToSpan};

pub fn now() -> i64 {
    Timestamp::now().as_second()
}

pub fn parse_date(s: &str) -> Option<Date> {
    let s = s.trim();
    // Only the strict YYYY-MM-DD form is accepted.
    if s.len() != 10 {
        return None;
    }
    s.parse::<Date>().ok()
}

/// Calendar date (UTC) of a unix timestamp.
pub fn date_of(t: i64) -> Date {
    Timestamp::from_second(t).unwrap_or(Timestamp::UNIX_EPOCH).to_zoned_datetime(TimeZone::UTC).date()
}

pub fn today() -> Date {
    date_of(now())
}

/// Unix time at 00:00 UTC on the date.
pub fn day_start(d: Date) -> i64 {
    d.to_zoned_datetime(TimeZone::UTC).map(|z| z.timestamp().as_second()).unwrap_or(0)
}

pub fn add_days(d: Date, n: i64) -> Date {
    d.checked_add(n.days()).unwrap_or(d)
}

pub fn days_between(a: Date, b: Date) -> i64 {
    (day_start(b) - day_start(a)).div_euclid(86_400)
}

/// Unix time of 1 January 00:00 UTC in the year of t.
pub fn year_start(t: i64) -> i64 {
    day_start(Date::new(date_of(t).year(), 1, 1).unwrap_or(date_of(t)))
}

/// Dates like "Thu, 10 Dec 2026 14:50:00 GMT" from RSS feeds.
pub fn rfc2822(s: &str) -> Option<i64> {
    jiff::fmt::rfc2822::parse(s.trim()).ok().map(|z| z.timestamp().as_second())
}

#[cfg(test)]
pub fn ymd(y: i16, m: i8, d: i8) -> Date {
    Date::new(y, m, d).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(parse_date("2023-05-05"), Some(ymd(2023, 5, 5)));
        assert_eq!(parse_date("2023-5-5"), None);
        assert_eq!(parse_date("05.05.2023"), None);
        assert_eq!(day_start(ymd(1970, 1, 2)), 86_400);
        assert_eq!(date_of(86_400 + 5), ymd(1970, 1, 2));
        assert_eq!(add_days(ymd(2023, 5, 31), 1), ymd(2023, 6, 1));
        assert_eq!(days_between(ymd(2023, 5, 5), ymd(2023, 5, 8)), 3);
        assert_eq!(year_start(day_start(ymd(2023, 7, 1))), day_start(ymd(2023, 1, 1)));
        assert_eq!(rfc2822("Thu, 10 Dec 2026 14:50:00 GMT"), Some(1_796_914_200));
        assert_eq!(ymd(2023, 5, 5).to_string(), "2023-05-05");
    }
}
