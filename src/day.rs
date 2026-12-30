//! Days and times: how one is written down, how one is read, which comes first. The one file
//! that knows the crate for it.

use std::time::{Duration, SystemTime};

use jiff::civil::DateTime;
use jiff::fmt::temporal::Pieces;
use jiff::tz::{Offset, TimeZone};
use jiff::{Timestamp, ZonedDateTime};

/// A moment, and the zone in which whoever wrote it down was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Moment {
    at: Timestamp,
    offset: Offset,
}

impl Moment {
    /// Earlier and later than any other.
    pub const FIRST: Moment = Moment { at: Timestamp::MIN, offset: Offset::UTC };
    pub const LAST: Moment = Moment { at: Timestamp::MAX, offset: Offset::UTC };

    pub fn now() -> Moment {
        let now = ZonedDateTime::now();
        Moment { at: now.timestamp(), offset: now.offset() }
    }

    /// Reads a time that names its zone.
    pub fn read(text: &str) -> Option<Moment> {
        let written = Written::read(text)?;
        written.offset.and_then(|offset| of_clock(written.first, offset))
    }

    pub fn of(time: SystemTime) -> Option<Moment> {
        let at = Timestamp::try_from(time).ok()?;
        Some(Moment { at, offset: TimeZone::system().to_offset(at) })
    }

    /// As it stands in a note: `2031-05-03T18:20:05.113+02:00`.
    pub fn text(&self) -> String {
        self.shown("%Y-%m-%dT%H:%M:%S%.3f%:z")
    }

    /// The day and the minute, for whoever reads along.
    pub fn short(&self) -> String {
        if *self == Moment::FIRST { "never".to_owned() } else { self.shown("%Y-%m-%d %H:%M%:z") }
    }

    fn shown(&self, form: &str) -> String {
        self.at.to_zoned_datetime(self.offset.to_time_zone()).strftime(form).to_string()
    }

    /// As the system tells it.
    pub fn system(&self) -> Option<SystemTime> {
        self.at.try_into().ok()
    }

    /// What the clock showed there.
    fn clock(&self) -> DateTime {
        self.offset.to_datetime(self.at)
    }

    /// How long ago it was. Nothing, if it is yet to come.
    pub fn age(&self, now: &Moment) -> Duration {
        now.at.duration_since(self.at).try_into().unwrap_or_default()
    }

    /// Whole days, hours or minutes since then, in words.
    pub fn ago(&self, now: &Moment) -> String {
        let minutes = self.age(now).as_secs() / 60;
        match minutes {
            0..120 => format!("{minutes} minutes ago"),
            120..2880 => format!("{} hours ago", minutes / 60),
            _ => format!("{} days ago", minutes / 1440),
        }
    }

    /// The first and the last moment of a time that somebody wrote, in the zone of this one if
    /// it names none.
    pub fn told(&self, text: &str) -> Option<(Moment, Moment)> {
        let written = Written::read(text)?;
        let offset = written.offset.unwrap_or(self.offset);
        Some((of_clock(written.first, offset)?, of_clock(written.last, offset)?))
    }

    /// A time counted from 1970 in seconds, or in thousandths of one.
    pub fn counted(number: i64) -> Option<Moment> {
        let second = if number > 100_000_000_000 { number / 1000 } else { number };
        Some(Moment { at: Timestamp::from_second(second).ok()?, offset: Offset::UTC })
    }

    /// The time at the head of a letter: `Sat, 3 May 2031 18:20:05 +0200`.
    pub fn of_letter(text: &str) -> Option<Moment> {
        let zoned = jiff::fmt::rfc2822::parse(text).ok()?;
        Some(Moment { at: zoned.timestamp(), offset: zoned.offset() })
    }

    /// The same moment, whatever the zone is in which it was written down.
    pub fn is_same(&self, other: &Moment) -> bool {
        self.at == other.at
    }

    /// One millisecond earlier.
    pub fn just_before(&self) -> Moment {
        Moment { at: self.at - Duration::from_millis(1), ..*self }
    }

    pub fn is_same_day(&self, other: &Moment) -> bool {
        self.clock().date() == other.clock().date()
    }
}

fn of_clock(clock: DateTime, offset: Offset) -> Option<Moment> {
    Some(Moment { at: offset.to_timestamp(clock).ok()?, offset })
}

/// A time as it was written: from the first to the last moment of that day, minute or second,
/// as the clock there showed them.
#[derive(Debug, Clone, Copy)]
struct Written {
    first: DateTime,
    last: DateTime,
    offset: Option<Offset>,
}

impl Written {
    fn read(text: &str) -> Option<Written> {
        let pieces = Pieces::parse(text.trim()).ok()?;
        let offset = pieces.to_numeric_offset();
        let Some(time) = pieces.time() else {
            let first = pieces.date().to_datetime(jiff::civil::Time::midnight());
            let last = pieces.date().to_datetime(jiff::civil::Time::MAX);
            return Some(Written { first, last, offset });
        };
        let first = pieces.date().to_datetime(time);
        let clock = text.trim().split_once(['T', 't', ' ']).map_or("", |(_, clock)| clock);
        let clock = clock.split(['+', '-', 'Z', 'z', '[']).next().unwrap_or_default();
        let length = match clock.matches(':').count() {
            0 => 3_600_000_000_000,
            1 => 60_000_000_000,
            _ if clock.contains(['.', ',']) => 1,
            _ => 1_000_000_000,
        };
        let last = first.checked_add(Duration::from_nanos(length - 1)).ok()?;
        Some(Written { first, last, offset })
    }

    /// What a clock showed at a moment: one in the zone that is named here, or else the one of
    /// whoever wrote the moment down. So a day is the same day on every computer.
    fn clock(&self, moment: &Moment) -> DateTime {
        self.offset.map_or(moment.clock(), |offset| offset.to_datetime(moment.at))
    }
}

/// Whether a text is a day alone.
pub fn is_day(text: &str) -> bool {
    text.trim().len() == 10
}

/// The stretch of time that somebody asks for: `DAY`, or `DAY..DAY`, each perhaps with a time.
#[derive(Debug, Clone, Copy)]
pub struct Stretch {
    from: Written,
    to: Written,
}

impl Stretch {
    pub fn read(text: &str) -> Option<Stretch> {
        let (from, to) = text.split_once("..").unwrap_or((text, text));
        let (from, to) = (Written::read(from)?, Written::read(to)?);
        let is_one = from.first <= to.last || from.offset != to.offset;
        is_one.then_some(Stretch { from, to })
    }

    pub fn holds(&self, moment: &Moment) -> bool {
        !self.is_after(moment) && self.to.clock(moment) <= self.to.last
    }

    /// How far outside a moment lies.
    pub fn misses_by(&self, moment: &Moment) -> Duration {
        let far = |from: DateTime, to: DateTime| to.duration_since(from).try_into();
        let before = far(self.from.clock(moment), self.from.first);
        before.or(far(self.to.last, self.to.clock(moment))).unwrap_or_default()
    }

    /// Whether all of it lies behind a moment.
    pub fn is_after(&self, moment: &Moment) -> bool {
        self.from.first > self.from.clock(moment)
    }
}

/// What is asked of a place: a look so often, and something new so often.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Due {
    pub look: Duration,
    pub new: Option<Duration>,
}

impl Due {
    /// `31d`, or `1d/7d`.
    pub fn read(text: &str) -> Option<Due> {
        let (look, new) = match text.split_once('/') {
            Some((look, new)) => (look, Some(span(new)?)),
            None => (text, None),
        };
        Some(Due { look: span(look)?, new })
    }
}

/// `90s`, `10m`, `12h`, `31d`.
fn span(text: &str) -> Option<Duration> {
    let (number, unit) = text.split_at_checked(text.len().checked_sub(1)?)?;
    let seconds = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3_600,
        "d" => 86_400,
        _ => return None,
    };
    let number: u64 = number.parse().ok()?;
    number.checked_mul(seconds).filter(|all| *all > 0).map(Duration::from_secs)
}
