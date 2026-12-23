//! The two dates of a PDF (spec 0001 §6.2): the page's own, tag 306, which has no zone
//! ([`LocalTime`]), and the moment of the conversion ([`Moment`]), which is written in UTC.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::container::Tag;

/// A day of the Gregorian calendar, years 1 to 9999, and a time of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Fields {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl Fields {
    /// Reads `YYYYMMDDHHMMSS`: digits alone, a day that the Gregorian calendar has (from year 1 on)
    /// and a time from 00:00:00 to 23:59:59.
    fn from_digits(digits: &[u8; 14]) -> Option<Fields> {
        if !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let &[y0, y1, y2, y3, mo0, mo1, d0, d1, h0, h1, mi0, mi1, s0, s1] = digits;
        let two = |tens: u8, ones: u8| (tens - b'0') * 10 + (ones - b'0');
        let fields = Fields {
            year: u16::from(two(y0, y1)) * 100 + u16::from(two(y2, y3)),
            month: two(mo0, mo1),
            day: two(d0, d1),
            hour: two(h0, h1),
            minute: two(mi0, mi1),
            second: two(s0, s1),
        };
        let day = fields.year >= 1
            && fields.day >= 1
            && fields.day <= days_of_month(fields.year, fields.month);
        (day && fields.hour < 24 && fields.minute < 60 && fields.second < 60).then_some(fields)
    }
}

impl fmt::Display for Fields {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

/// The date of a page, tag 306: a local time of an unknown zone. `Display` is the report's
/// `2005-03-01T10:22:31`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalTime(Fields);

impl LocalTime {
    /// Reads tag 306: `YYYY:MM:DD HH:MM:SS` and a NUL, 20 bytes, digits where the letters are, a day
    /// that the Gregorian calendar has (from year 1 on) and a time from 00:00:00 to 23:59:59. `None`
    /// for anything else and for a tag that is absent or unreadable.
    ///
    /// ```
    /// use mdi_convert::container::Tag;
    /// use mdi_convert::date::LocalTime;
    ///
    /// let date = LocalTime::from_tag(&Tag::Present(b"2005:03:01 10:22:31\0")).unwrap();
    /// assert_eq!(date.to_string(), "2005-03-01T10:22:31");
    /// assert_eq!(LocalTime::from_tag(&Tag::Present(b"2005:02:29 10:22:31\0")), None);
    /// ```
    #[must_use]
    pub fn from_tag(tag: &Tag<'_>) -> Option<LocalTime> {
        let value: &[u8; 20] = tag.bytes()?.try_into().ok()?;
        #[rustfmt::skip]
        let &[
            y0, y1, y2, y3, b':', mo0, mo1, b':', d0, d1, b' ',
            h0, h1, b':', mi0, mi1, b':', s0, s1, 0,
        ] = value else {
            return None;
        };
        Fields::from_digits(&[y0, y1, y2, y3, mo0, mo1, d0, d1, h0, h1, mi0, mi1, s0, s1])
            .map(LocalTime)
    }

    pub(crate) fn fields(self) -> Fields {
        self.0
    }
}

impl fmt::Display for LocalTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// The year the system's clock counts from: no moment is before it.
const FIRST_YEAR: u16 = 1970;

/// The moment of a conversion, to the second, in UTC. `Display` is the report's
/// `2026-11-22T14:40:02+00:00`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Moment(Fields);

impl Moment {
    /// Now, by the system's clock.
    #[must_use]
    pub fn now() -> Moment {
        SystemTime::now().into()
    }

    /// Reads `YYYYMMDDHHMMSS`, a time in UTC: digits alone, a day that the Gregorian calendar has, a
    /// time from 00:00:00 to 23:59:59 and a year a moment can have, 1970 to 9999. `None` for anything
    /// else: nothing is brought to the nearer end, as a clock is.
    ///
    /// ```
    /// use mdi_convert::date::Moment;
    ///
    /// let moment = Moment::from_digits(b"20261122144002").unwrap();
    /// assert_eq!(moment.to_string(), "2026-11-22T14:40:02+00:00");
    /// assert_eq!(Moment::from_digits(b"20260230144002"), None);
    /// ```
    #[must_use]
    pub fn from_digits(digits: &[u8; 14]) -> Option<Moment> {
        Fields::from_digits(digits)
            .filter(|fields| fields.year >= FIRST_YEAR)
            .map(Moment)
    }

    pub(crate) fn fields(self) -> Fields {
        self.0
    }
}

impl From<SystemTime> for Moment {
    /// The part of a second is cut. A clock before 1970 or after 9999 gives the nearer end.
    fn from(time: SystemTime) -> Moment {
        const DAY: u64 = 86_400;
        // Days from the first of 1970 to the last of 9999.
        const LAST_DAY: u64 = 2_932_896;
        let seconds = time
            .duration_since(UNIX_EPOCH)
            .map_or(0, |t| t.as_secs())
            .min(LAST_DAY * DAY + DAY - 1);

        let (mut days, rest) = (seconds / DAY, seconds % DAY);
        let (mut year, mut month) = (FIRST_YEAR, 1);
        loop {
            let of_year = if is_leap(year) { 366 } else { 365 };
            if days < of_year {
                break;
            }
            days -= of_year;
            year += 1;
        }
        loop {
            let of_month = u64::from(days_of_month(year, month));
            if days < of_month {
                break;
            }
            days -= of_month;
            month += 1;
        }
        // Each is under its unit: days under a month, hours under 24, the rest under 60.
        Moment(Fields {
            year,
            month,
            day: days as u8 + 1,
            hour: (rest / 3600) as u8,
            minute: (rest / 60 % 60) as u8,
            second: (rest % 60) as u8,
        })
    }
}

impl fmt::Display for Moment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}+00:00", self.0)
    }
}

fn is_leap(year: u16) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

/// 0 for a month that is none.
fn days_of_month(year: u16, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)] // a test
mod tests {
    use super::*;
    use std::time::Duration;

    const GOOD: &[u8; 20] = b"2005:03:01 10:22:31\0";

    fn read(value: &[u8]) -> Option<String> {
        LocalTime::from_tag(&Tag::Present(value)).map(|t| t.to_string())
    }

    #[test]
    fn a_good_date_is_read_field_by_field() {
        assert_eq!(read(GOOD).unwrap(), "2005-03-01T10:22:31");
        for (value, want) in [
            (b"0001:01:01 00:00:00\0", "0001-01-01T00:00:00"),
            (b"9999:12:31 23:59:59\0", "9999-12-31T23:59:59"),
            (b"2004:02:29 00:00:00\0", "2004-02-29T00:00:00"),
            (b"2000:02:29 09:08:07\0", "2000-02-29T09:08:07"),
        ] {
            assert_eq!(read(value).unwrap(), want);
        }
    }

    #[test]
    fn every_month_ends_on_its_last_day() {
        let days = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        for (month, last) in (1..).zip(days) {
            let at = |day: u8| format!("2005:{month:02}:{day:02} 10:22:31\0");
            assert!(read(at(last).as_bytes()).is_some(), "{month}");
            assert!(read(at(last + 1).as_bytes()).is_none(), "{month}");
        }
    }

    #[test]
    fn a_field_out_of_its_range_is_no_date() {
        for value in [
            b"0000:03:01 10:22:31\0",
            b"2005:00:01 10:22:31\0",
            b"2005:13:01 10:22:31\0",
            b"2005:99:01 10:22:31\0",
            b"2005:03:00 10:22:31\0",
            b"2005:03:99 10:22:31\0",
            b"2005:02:29 10:22:31\0",
            b"2005:02:30 10:22:31\0",
            b"1900:02:29 10:22:31\0",
            b"2100:02:29 10:22:31\0",
            b"2005:03:01 24:00:00\0",
            b"2005:03:01 10:60:31\0",
            b"2005:03:01 10:22:60\0",
            b"0000:00:00 00:00:00\0",
            b"    :  :     :  :  \0",
        ] {
            assert_eq!(read(value), None, "{}", String::from_utf8_lossy(value));
        }
    }

    #[test]
    fn any_other_length_is_no_date() {
        assert_eq!(read(&[]), None);
        assert_eq!(read(&GOOD[..19]), None, "no NUL");
        assert_eq!(read(&GOOD[..18]), None);
        assert_eq!(read(b"2005:03:01 10:22:31\0\0"), None);
        assert_eq!(read(b"2005:03:01 10:22:31 \0"), None);
        assert_eq!(read(b"2005:03:01 10:22:31Z\0"), None);
        assert_eq!(read(&[b'0'; 100_000]), None);
    }

    #[test]
    fn any_other_byte_in_any_place_is_no_date() {
        for at in 0..20 {
            for byte in 0..=255 {
                let mut value = *GOOD;
                value[at] = byte;
                // A changed digit may be another date.
                let digit = GOOD[at].is_ascii_digit() && byte.is_ascii_digit();
                if byte != GOOD[at] && !digit {
                    assert_eq!(read(&value), None, "byte {byte} at {at}");
                }
            }
        }
    }

    #[test]
    fn a_tag_without_a_value_is_no_date() {
        assert_eq!(LocalTime::from_tag(&Tag::Absent), None);
        assert_eq!(
            LocalTime::from_tag(&Tag::Unreadable(crate::container::Reason::Type)),
            None
        );
    }

    fn moment(seconds: u64) -> String {
        Moment::from(UNIX_EPOCH + Duration::from_secs(seconds)).to_string()
    }

    #[test]
    fn a_moment_is_in_utc() {
        // Days counted by hand: 30 years, 7 of them leap, and 31 + 29 - 1 days to 2000-02-29.
        assert_eq!(moment(0), "1970-01-01T00:00:00+00:00");
        assert_eq!(moment(86_399), "1970-01-01T23:59:59+00:00");
        assert_eq!(moment(86_400), "1970-01-02T00:00:00+00:00");
        assert_eq!(moment(1_000_000_000), "2001-09-09T01:46:40+00:00");
        let leap_day = (30 * 365 + 7 + 31 + 28) * 86_400;
        assert_eq!(moment(leap_day - 1), "2000-02-28T23:59:59+00:00");
        assert_eq!(moment(leap_day), "2000-02-29T00:00:00+00:00");
        assert_eq!(moment(leap_day + 86_400), "2000-03-01T00:00:00+00:00");
        assert_eq!(moment((10 * 365 + 2) * 86_400), "1980-01-01T00:00:00+00:00");
        assert_eq!(
            moment((10 * 365 + 2) * 86_400 - 1),
            "1979-12-31T23:59:59+00:00"
        );
        let cut = UNIX_EPOCH + Duration::from_millis(1_999);
        assert_eq!(Moment::from(cut).to_string(), "1970-01-01T00:00:01+00:00");
    }

    #[test]
    fn every_day_of_the_calendar_s_whole_period_follows_the_one_before() {
        // 400 years and more, so every kind of leap year is in it.
        let mut want = (1970, 1, 1);
        for day in 0..157_120u64 {
            let Moment(got) = Moment::from(UNIX_EPOCH + Duration::from_secs(day * 86_400));
            assert_eq!((got.year, got.month, got.day), want, "day {day}");
            let (y, m, d) = want;
            let leap = y % 4 == 0 && y % 100 != 0 || y % 400 == 0;
            let last = [
                31,
                28 + u8::from(leap),
                31,
                30,
                31,
                30,
                31,
                31,
                30,
                31,
                30,
                31,
            ];
            want = match (d == last[usize::from(m) - 1], m) {
                (false, _) => (y, m, d + 1),
                (true, 12) => (y + 1, 1, 1),
                (true, _) => (y, m + 1, 1),
            };
        }
        assert_eq!(want.0, 2400);
    }

    #[test]
    fn a_clock_out_of_the_range_gives_its_end() {
        let before = UNIX_EPOCH - Duration::from_secs(1);
        assert_eq!(
            Moment::from(before).to_string(),
            "1970-01-01T00:00:00+00:00"
        );
        let last = 2_932_897 * 86_400 - 1;
        assert_eq!(moment(last), "9999-12-31T23:59:59+00:00");
        assert_eq!(moment(last + 1), "9999-12-31T23:59:59+00:00");
        assert_eq!(moment(1 << 50), "9999-12-31T23:59:59+00:00");
    }

    #[test]
    fn a_moment_is_read_from_its_digits_and_nothing_is_repaired() {
        let read = |digits: &[u8; 14]| Moment::from_digits(digits).map(|m| m.to_string());
        for (digits, want) in [
            (b"19700101000000", "1970-01-01T00:00:00+00:00"),
            (b"20261125090807", "2026-11-25T09:08:07+00:00"),
            (b"20280229235959", "2028-02-29T23:59:59+00:00"),
            (b"99991231235959", "9999-12-31T23:59:59+00:00"),
        ] {
            assert_eq!(read(digits).unwrap(), want);
        }
        for bad in [
            b"19691231235959",
            b"00010101000000",
            b"00000101000000",
            b"20260230000000",
            b"20270229000000",
            b"20260001000000",
            b"20261301000000",
            b"20260100000000",
            b"20260101240000",
            b"20260101006000",
            b"20260101000060",
            b"2026010100000a",
            b" 2026010100000",
            b"-2026010100000",
            b"2026010100000\0",
        ] {
            assert_eq!(read(bad), None, "{}", String::from_utf8_lossy(bad));
        }
        // What the clock gave is read back the same.
        let now = Moment::now();
        let digits: Vec<u8> = now.to_string().bytes().filter(u8::is_ascii_digit).collect();
        assert_eq!(
            Moment::from_digits(digits[..14].try_into().unwrap()),
            Some(now)
        );
    }

    #[test]
    fn dates_are_in_the_order_of_time() {
        let rising: [&[u8; 20]; 7] = [
            b"2004:12:31 23:59:59\0",
            b"2005:01:31 23:59:59\0",
            b"2005:02:01 22:59:59\0",
            b"2005:02:02 00:00:59\0",
            b"2005:02:02 00:01:00\0",
            b"2005:02:02 00:01:01\0",
            b"2005:02:02 01:00:00\0",
        ];
        let read = |v: &[u8; 20]| LocalTime::from_tag(&Tag::Present(v)).unwrap();
        assert!(rising.windows(2).all(|two| read(two[0]) < read(two[1])));
    }

    #[test]
    fn now_is_the_clock_s_moment() {
        let before = Moment::from(SystemTime::now());
        let now = Moment::now();
        assert!(before <= now && now <= Moment::from(SystemTime::now() + Duration::from_secs(1)));
    }

    #[test]
    fn now_is_a_moment_after_this_was_written() {
        assert!(Moment::now() > Moment::from(UNIX_EPOCH + Duration::from_secs(1_790_000_000)));
    }
}
