//! Integral simulated seconds and configurable civil calendar; no wall-clock time.
pub const SECONDS_PER_DAY: u64 = 86400;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct Instant(u64);
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct Span(u64);
impl Instant {
    pub const fn new(seconds: u64) -> Self {
        Self(seconds)
    }
    pub const fn seconds(self) -> u64 {
        self.0
    }
    pub fn checked_add(self, span: Span) -> Option<Self> {
        self.0.checked_add(span.0).map(Self)
    }
    pub fn elapsed_since(self, earlier: Self) -> Option<Span> {
        self.0.checked_sub(earlier.0).map(Span)
    }
}
impl Span {
    pub const fn new(seconds: u64) -> Self {
        Self(seconds)
    }
    pub const fn seconds(self) -> u64 {
        self.0
    }
    pub fn days(days: u64) -> Option<Self> {
        days.checked_mul(SECONDS_PER_DAY).map(Self)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimeError {
    InvalidCalendar,
    InvalidDate,
    Overflow,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Month {
    pub name: String,
    pub days: u16,
}
/// Every Nth year inserts extra days in one month. No Gregorian century exception.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Leap {
    pub every: u32,
    pub month: u16,
    pub extra: u16,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Date {
    pub year: u64,
    pub month: u16,
    pub day: u16,
    pub second_of_day: u32,
}
#[derive(Clone, Debug)]
pub struct Calendar {
    months: Vec<Month>,
    leap: Option<Leap>,
    base_days: u64,
}
impl Calendar {
    pub fn new(months: Vec<Month>, leap: Option<Leap>) -> Result<Self, TimeError> {
        if months.is_empty() || months.len() > u16::MAX as usize {
            return Err(TimeError::InvalidCalendar);
        }
        let mut names = std::collections::BTreeSet::new();
        if months
            .iter()
            .any(|m| m.days == 0 || m.name.trim().is_empty() || !names.insert(m.name.as_str()))
        {
            return Err(TimeError::InvalidCalendar);
        }
        if let Some(l) = leap {
            if l.every == 0
                || l.month == 0
                || l.month as usize > months.len()
                || l.extra == 0
                || months[l.month as usize - 1]
                    .days
                    .checked_add(l.extra)
                    .is_none()
            {
                return Err(TimeError::InvalidCalendar);
            }
        }
        drop(names);
        let base_days = months.iter().map(|m| m.days as u64).sum();
        Ok(Self {
            months,
            leap,
            base_days,
        })
    }
    pub fn months(&self) -> &[Month] {
        &self.months
    }
    pub fn days_in_month(&self, year: u64, month: u16) -> Result<u16, TimeError> {
        if year == 0 || month == 0 || month as usize > self.months.len() {
            return Err(TimeError::InvalidDate);
        }
        let mut days = self.months[month as usize - 1].days;
        if let Some(l) = self.leap {
            if month == l.month && year % l.every as u64 == 0 {
                days += l.extra
            }
        }
        Ok(days)
    }
    fn days_before_year(&self, year: u64) -> u128 {
        let complete = (year - 1) as u128;
        complete * self.base_days as u128
            + self
                .leap
                .map_or(0, |l| complete / l.every as u128 * l.extra as u128)
    }
    pub fn to_instant(&self, date: Date) -> Result<Instant, TimeError> {
        if date.day == 0
            || date.day > self.days_in_month(date.year, date.month)?
            || date.second_of_day as u64 >= SECONDS_PER_DAY
        {
            return Err(TimeError::InvalidDate);
        }
        let mut days = self.days_before_year(date.year);
        for m in 1..date.month {
            days += self.days_in_month(date.year, m)? as u128;
        }
        days += (date.day - 1) as u128;
        let seconds = days * SECONDS_PER_DAY as u128 + date.second_of_day as u128;
        Ok(Instant::new(
            u64::try_from(seconds).map_err(|_| TimeError::Overflow)?,
        ))
    }
    pub fn from_instant(&self, instant: Instant) -> Date {
        let days = instant.seconds() / SECONDS_PER_DAY;
        // Each year contains >=1 day; binary search number of complete years.
        let (mut lo, mut hi) = (1, days + 2);
        while lo + 1 < hi {
            let mid = lo + (hi - lo) / 2;
            if self.days_before_year(mid) <= days as u128 {
                lo = mid
            } else {
                hi = mid
            }
        }
        let mut remaining = days - self.days_before_year(lo) as u64;
        for m in 1..=self.months.len() as u16 {
            let length = self.days_in_month(lo, m).expect("valid calendar") as u64;
            if remaining < length {
                return Date {
                    year: lo,
                    month: m,
                    day: (remaining + 1) as u16,
                    second_of_day: (instant.seconds() % SECONDS_PER_DAY) as u32,
                };
            }
            remaining -= length;
        }
        unreachable!("year search")
    }
    /// Explicit anchor day prevents drift (e.g. 31 -> 28 -> 31). Clamp short months.
    pub fn add_months(&self, date: Date, months: u64, anchor_day: u16) -> Result<Date, TimeError> {
        self.to_instant(date)?;
        if anchor_day == 0 {
            return Err(TimeError::InvalidDate);
        }
        let count = self.months.len() as u128;
        let absolute = (date.year - 1) as u128 * count + (date.month - 1) as u128 + months as u128;
        let year = u64::try_from(absolute / count + 1).map_err(|_| TimeError::Overflow)?;
        let month = (absolute % count + 1) as u16;
        let result = Date {
            year,
            month,
            day: anchor_day.min(self.days_in_month(year, month)?),
            second_of_day: date.second_of_day,
        };
        if self.to_instant(result)? < self.to_instant(date)? {
            return Err(TimeError::InvalidDate);
        }
        Ok(result)
    }
}
