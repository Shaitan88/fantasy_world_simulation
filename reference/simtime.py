"""Checked simulated seconds and civil calendar. No host datetime dependencies."""
from dataclasses import dataclass
MAX = (1 << 64) - 1

DAY = 86400
U16 = (1 << 16) - 1
U32 = (1 << 32) - 1


def integer(value, low=0, high=MAX):
    return type(value) is int and low <= value <= high


class TimeError(ValueError):
    pass


@dataclass(frozen=True, order=True)
class Instant:
    seconds: int

    def __post_init__(self):
        if not integer(self.seconds):
            raise TimeError('overflow')

    def add(self, span):
        if type(span) is not Span:
            raise TimeError('invalid span')
        return Instant(self.seconds + span.seconds)

    def elapsed_since(self, earlier):
        if type(earlier) is not Instant:
            raise TimeError('invalid instant')
        return Span(self.seconds - earlier.seconds)


@dataclass(frozen=True, order=True)
class Span:
    seconds: int

    def __post_init__(self):
        if not integer(self.seconds):
            raise TimeError('overflow')

    @classmethod
    def days(cls, days):
        if not integer(days):
            raise TimeError('overflow')
        return cls(days * DAY)


@dataclass(frozen=True)
class Month:
    name: str
    days: int


@dataclass(frozen=True)
class Leap:
    every: int
    month: int
    extra: int


@dataclass(frozen=True)
class Date:
    year: int
    month: int
    day: int
    second_of_day: int = 0


@dataclass(frozen=True)
class Calendar:
    months: tuple
    leap: Leap | None
    base_days: int

    def __init__(self, months, leap=None):
        months = tuple(months)
        if not 1 <= len(months) <= U16 or any(type(m) is not Month or type(m.name) is not str or not m.name.strip()
                                               or not integer(m.days, 1, U16) for m in months):
            raise TimeError('invalid calendar')
        if len({m.name for m in months}) != len(months):
            raise TimeError('invalid calendar')
        if leap is not None and (type(leap) is not Leap or not integer(leap.every, 1, U32)
                                or not integer(leap.month, 1, len(months)) or not integer(leap.extra, 1, U16)
                                or months[leap.month-1].days + leap.extra > U16):
            raise TimeError('invalid calendar')
        object.__setattr__(self, 'months', months)
        object.__setattr__(self, 'leap', leap)
        object.__setattr__(self, 'base_days', sum(m.days for m in months))

    def days_in_month(self, year, month):
        if not integer(year, 1) or not integer(month, 1, len(self.months)):
            raise TimeError('invalid date')
        return self.months[month-1].days + (self.leap.extra if self.leap and year % self.leap.every == 0
                                             and month == self.leap.month else 0)

    def _days_before_year(self, year):
        complete = year - 1
        return complete*self.base_days + (complete//self.leap.every*self.leap.extra if self.leap else 0)

    def to_instant(self, date):
        if type(date) is not Date or not integer(date.day, 1, self.days_in_month(date.year, date.month)) or not integer(date.second_of_day, 0, DAY-1):
            raise TimeError('invalid date')
        days = self._days_before_year(date.year) + sum(self.days_in_month(date.year,m) for m in range(1,date.month)) + date.day-1
        return Instant(days*DAY + date.second_of_day)

    def from_instant(self, instant):
        if type(instant) is not Instant:
            raise TimeError('invalid instant')
        days, second = divmod(instant.seconds, DAY)
        lo, hi = 1, days+2
        while lo+1 < hi:
            mid = (lo+hi)//2
            if self._days_before_year(mid) <= days:
                lo = mid
            else:
                hi = mid
        remaining = days-self._days_before_year(lo)
        for month in range(1,len(self.months)+1):
            length = self.days_in_month(lo,month)
            if remaining < length:
                return Date(lo,month,remaining+1,second)
            remaining -= length
        raise AssertionError('year search')

    def add_months(self, date, months, anchor_day):
        start = self.to_instant(date)
        if not integer(months) or not integer(anchor_day,1,U16):
            raise TimeError('invalid date')
        absolute = (date.year-1)*len(self.months)+date.month-1+months
        y,m = divmod(absolute,len(self.months))
        if y >= MAX:
            raise TimeError('overflow')
        result = Date(y+1,m+1,min(anchor_day,self.days_in_month(y+1,m+1)),date.second_of_day)
        if self.to_instant(result) < start:
            raise TimeError('invalid date')
        return result
