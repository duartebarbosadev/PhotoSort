//! Shared calendar-date extraction. File information comes from the catalog;
//! grouping never reopens files or initializes another metadata pipeline.
use super::model::{Media, Metadata};
use jiff::{
    Timestamp, ToSpan, ZonedDateTime,
    civil::{Date, DateTime, Time},
    fmt::strtime,
    tz::{AmbiguousOffset, TimeZone},
};

pub fn parse(value: &str) -> Option<String> {
    let part = value.trim().split(['T', ' ']).next()?;
    ["%Y:%m:%d", "%Y-%m-%d", "%Y/%m/%d", "%Y.%m.%d"]
        .iter()
        .find_map(|format| Date::strptime(format, part).ok())
        .map(day)
}

pub fn filename(name: &str, current_year: i32) -> Option<String> {
    let bytes = name.as_bytes();
    let compact = bytes.windows(8).enumerate().find_map(|(i, part)| {
        (part.iter().all(u8::is_ascii_digit)
            && bytes.get(i + 8).is_none_or(|c| b"_ -T".contains(c)))
        .then_some(part)
    });
    let separated = bytes.windows(10).find(|part| {
        part[..4].iter().all(u8::is_ascii_digit)
            && b"-_.".contains(&part[4])
            && part[5..7].iter().all(u8::is_ascii_digit)
            && b"-_.".contains(&part[7])
            && part[8..].iter().all(u8::is_ascii_digit)
    });
    [compact, separated].into_iter().flatten().find_map(|part| {
        let digits: String = part
            .iter()
            .filter(|c| c.is_ascii_digit())
            .map(|c| *c as char)
            .collect();
        let date = Date::strptime("%Y%m%d", &digits).ok()?;
        (1900..=current_year + 10)
            .contains(&i32::from(date.year()))
            .then(|| day(date))
    })
}

/// The year a date in a file name is checked against.
pub fn current_year() -> i32 {
    ZonedDateTime::now().year().into()
}

/// A day as every list and label writes it: "2024-02-03".
pub fn day(date: Date) -> String {
    date.strftime("%Y-%m-%d").to_string()
}

/// The day a place on the capture time line falls on here.
fn local_day(millis: i64) -> Option<String> {
    Some(day(clock(millis)?.date()))
}

pub fn label(media: &Media, metadata: &Metadata) -> Option<String> {
    metadata
        .grouping_date
        .as_deref()
        .and_then(parse)
        .or_else(|| parse(&metadata.captured))
        .or_else(|| filename(&media.name(), current_year()))
        .or_else(|| local_day(file_millis(media, Some(metadata))?))
}

/// The time of a file that carries no date of its own: the earlier of its
/// creation and modified times. A copy keeps the modified time and gets a new
/// creation time; an edit keeps the creation time and gets a new modified time.
pub fn file_millis(media: &Media, metadata: Option<&Metadata>) -> Option<i64> {
    let modified = i64::try_from(media.fingerprint.modified_ns / 1_000_000).ok();
    [metadata.and_then(|m| m.created_ms), modified]
        .into_iter()
        .flatten()
        .filter(|ms| *ms > 0)
        .min()
}

/// What the clock at the place of capture showed. A written offset says where
/// that clock was, so the written time is kept as it is; a naive camera time is
/// that clock already. A time given in UTC ("Z") names no place and is read on
/// this computer's clock.
pub fn wall_clock(value: &str) -> Option<DateTime> {
    let value = value.trim();
    // Most files without a capture time have no text for one either.
    if value.is_empty() {
        return None;
    }
    if let Some(time) = written(value) {
        return Some(if value.ends_with(['Z', 'z']) {
            time.with_time_zone(TimeZone::system()).datetime()
        } else {
            time.datetime()
        });
    }
    for format in [
        "%Y:%m:%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S%.f",
    ] {
        if let Ok(time) = DateTime::strptime(format, value) {
            return Some(time);
        }
    }
    Some(
        Date::strptime("%Y-%m-%d", parse(value)?)
            .ok()?
            .to_datetime(Time::midnight()),
    )
}

/// A date and time written with its offset from UTC: RFC 3339
/// ("2024-02-03T04:10:06+09:00", or "Z" for UTC), or an offset without its
/// colon ("2024-02-03T04:10:06+0900"). The time keeps the written offset.
pub fn written(value: &str) -> Option<ZonedDateTime> {
    // RFC 3339 starts "YYYY-MM-DDTHH:MM:SS"; a "t" or a space may stand for the "T".
    let rfc3339 = value.len() >= 19
        && value
            .bytes()
            .zip(b"0000-00-00T00:00:00")
            .all(|(c, shape)| match shape {
                b'0' => c.is_ascii_digit(),
                b'T' => matches!(c, b'T' | b't' | b' '),
                _ => c == *shape,
            });
    if rfc3339 {
        let clock = format!("%Y-%m-%d{}%H:%M:%S%.f", &value[10..11]);
        let time = match value.strip_suffix(['Z', 'z']) {
            Some(utc) => DateTime::strptime(&clock, utc)
                .ok()
                .and_then(|time| time.to_zoned_datetime(TimeZone::UTC).ok()),
            None => strtime::parse(format!("{clock}%:z"), value)
                .ok()
                .and_then(|time| time.to_zoned_datetime().ok()),
        };
        if time.is_some() {
            return time;
        }
    }
    ["%Y-%m-%dT%H:%M:%S%.f%z", "%Y-%m-%dT%H:%M:%S%.f%:z"]
        .iter()
        .find_map(|format| strtime::parse(format, value).ok()?.to_zoned_datetime().ok())
}

/// A written time as RFC 3339 with its own offset ("2024-02-03T04:10:06+09:00"),
/// which [`wall_clock`] reads back as the same clock time.
pub fn rfc3339(time: &ZonedDateTime) -> String {
    time.timestamp()
        .display_with_offset(time.offset())
        .to_string()
}

/// Where a capture clock time sits on the one time line every list sorts by:
/// this computer's. Photos and videos taken at one place keep the order they
/// were taken in, whatever zone they are reviewed in.
pub fn local_millis(time: DateTime) -> Option<i64> {
    resolve(&TimeZone::system(), time)
}

/// The clock time a place on the capture time line stands for: what the
/// capture clock showed. Every view that prints a capture time reads it
/// here, so a card and the Details panel show the same time for one photo.
pub fn clock(millis: i64) -> Option<DateTime> {
    Some(
        Timestamp::from_millisecond(millis)
            .ok()?
            .to_zoned_datetime(TimeZone::system())
            .datetime(),
    )
}

/// A clock time repeated when clocks go back is its first occurrence. One
/// skipped when clocks go forward is the instant the skipped stretch ends, so
/// it still sorts between the times around it.
fn resolve(zone: &TimeZone, time: DateTime) -> Option<i64> {
    let first = |time: DateTime| {
        let found = zone.to_ambiguous_timestamp(time);
        if let AmbiguousOffset::Gap { .. } = found.offset() {
            return None;
        }
        // Whole milliseconds, rounded down also before 1970.
        let nanos = found.earlier().ok()?.as_nanosecond();
        i64::try_from(nanos.div_euclid(1_000_000)).ok()
    };
    if let Some(found) = first(time) {
        return Some(found);
    }
    // The longest skip on record is one calendar day.
    let mut next = time.with().second(0).subsec_nanosecond(0).build().ok()?;
    for _ in 0..25 * 60 {
        next = next.checked_add(1.minute()).ok()?;
        if let Some(found) = first(next) {
            return Some(found);
        }
    }
    None
}

/// A written date's place on the capture time line, time of day included.
pub fn timestamp(value: &str) -> Option<i64> {
    local_millis(wall_clock(value)?)
}
pub fn capture_millis(media: &Media, metadata: Option<&Metadata>) -> Option<i64> {
    capture_millis_or(media, metadata, || {
        name_millis(&media.name(), current_year())
    })
}

/// The day a file name carries ("IMG_20240501_101500.jpg"), on the capture
/// time line.
pub fn name_millis(name: &str, current_year: i32) -> Option<i64> {
    filename(name, current_year).as_deref().and_then(timestamp)
}

/// [`capture_millis`] for a caller that keeps each file name's day
/// ([`name_millis`]) at hand: `named` is asked only when the metadata
/// carries no capture time.
pub fn capture_millis_or(
    media: &Media,
    metadata: Option<&Metadata>,
    named: impl FnOnce() -> Option<i64>,
) -> Option<i64> {
    metadata
        .and_then(|m| m.captured_ms.or_else(|| timestamp(&m.captured)))
        .or_else(|| {
            metadata
                .and_then(|m| m.grouping_date.as_deref())
                .and_then(timestamp)
        })
        .or_else(named)
        .or_else(|| file_millis(media, metadata))
}

/// Sort key shared by every list that shows photos in the order they were taken:
/// capture time (with the same fallbacks as `capture_millis`), undated photos
/// last, ties by file name so the order is stable.
pub fn capture_order(media: &Media, metadata: Option<&Metadata>) -> (bool, i64, String) {
    let millis = capture_millis(media, metadata);
    (millis.is_none(), millis.unwrap_or_default(), media.name())
}

/// Calendar browsing shows the day at the place of capture: the written camera
/// date, else the day `captured` (from `capture_millis`) falls on here.
pub fn calendar(captured: Option<i64>, metadata: Option<&Metadata>) -> Option<String> {
    metadata
        .and_then(|m| parse(&m.captured).or_else(|| m.grouping_date.as_deref().and_then(parse)))
        .or_else(|| local_day(captured?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skipped_time_keeps_its_place_and_a_repeated_one_is_its_first_occurrence() {
        // Lisbon: clocks jump from 01:00 to 02:00 on 2024-03-31 and go back
        // from 02:00 to 01:00 on 2024-10-27.
        let lisbon = TimeZone::posix("WET0WEST,M3.5.0/1,M10.5.0").unwrap();
        let at = |text: &str| resolve(&lisbon, wall_clock(text).unwrap()).unwrap();
        let utc = |text: &str| text.parse::<Timestamp>().unwrap().as_millisecond();
        let end = utc("2024-03-31T01:00:00Z");
        assert_eq!(at("2024:03:31 00:59:59"), end - 1000);
        // 01:30 never happened on this clock: it sorts where the skipped hour ends.
        assert_eq!(at("2024:03:31 01:30:00"), end);
        assert_eq!(at("2024:03:31 01:59:59.5"), end);
        assert_eq!(at("2024:03:31 02:00:00"), end);
        assert_eq!(at("2024:03:31 02:00:01"), end + 1000);
        // 01:30 happened twice: first in summer time, an hour before the second.
        assert_eq!(at("2024:10:27 01:30:00"), utc("2024-10-27T00:30:00Z"));
    }
}
