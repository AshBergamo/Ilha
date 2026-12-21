use crate::i18n::tr;
pub mod calendar;
use windows::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};

const SHORT: [&str; 7] = ["dom", "seg", "ter", "qua", "qui", "sex", "sáb"];
const WEEK: [&str; 7] = [
    "domingo",
    "segunda-feira",
    "terça-feira",
    "quarta-feira",
    "quinta-feira",
    "sexta-feira",
    "sábado",
];
const MONTHS: [&str; 12] = [
    "janeiro",
    "fevereiro",
    "março",
    "abril",
    "maio",
    "junho",
    "julho",
    "agosto",
    "setembro",
    "outubro",
    "novembro",
    "dezembro",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub weekday: u16,
}

impl Date {
    fn month_length(year: u16, month: u16) -> u16 {
        match month {
            2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }

    pub fn adjacent(self, forward: bool) -> Self {
        let mut date = self;
        if forward {
            date.weekday = (date.weekday + 1) % 7;
            if date.day == Self::month_length(date.year, date.month) {
                date.day = 1;
                if date.month == 12 {
                    date.month = 1;
                    date.year += 1;
                } else {
                    date.month += 1;
                }
            } else {
                date.day += 1;
            }
        } else {
            date.weekday = (date.weekday + 6) % 7;
            if date.day == 1 {
                if date.month == 1 {
                    date.month = 12;
                    date.year -= 1;
                } else {
                    date.month -= 1;
                }
                date.day = Self::month_length(date.year, date.month);
            } else {
                date.day -= 1;
            }
        }
        date
    }

    pub fn day_label(self) -> String {
        let day = tr(WEEK[self.weekday as usize]);
        format!("{}, {}", day.trim_end_matches("-feira"), self.day)
    }

    pub fn month_label(self) -> String {
        tr_format!("{} de {}", tr(MONTHS[self.month as usize - 1]), self.year)
    }

    pub fn neighbor(self, forward: bool) -> (&'static str, String, Option<u16>) {
        let d = self.adjacent(forward);
        let day = tr(SHORT[d.weekday as usize]);
        let label = if d.month == self.month {
            d.day.to_string()
        } else {
            format!("{} {}", d.day, &tr(MONTHS[d.month as usize - 1])[..3])
        };
        (day, label, (d.year != self.year).then_some(d.year))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    pub date: Date,
    pub hour: u16,
    pub minute: u16,
}

impl Reading {
    pub fn now() -> (Self, u32) {
        let time = unsafe { GetLocalTime() };
        (Self::from(time), Self::next_minute_ms(time))
    }

    fn next_minute_ms(time: SYSTEMTIME) -> u32 {
        60_000 - u32::from(time.wSecond) * 1_000 - u32::from(time.wMilliseconds) + 15
    }
}

impl From<SYSTEMTIME> for Reading {
    fn from(time: SYSTEMTIME) -> Self {
        Self {
            date: Date {
                year: time.wYear,
                month: time.wMonth,
                day: time.wDay,
                weekday: time.wDayOfWeek,
            },
            hour: time.wHour,
            minute: time.wMinute,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_neighbors_cover_month_year_and_leap_boundaries() {
        for (year, month, day, next_year, next_month, next_day) in [
            (2026, 9, 30, 2026, 10, 1),
            (2026, 12, 31, 2027, 1, 1),
            (2024, 2, 28, 2024, 2, 29),
            (2024, 2, 29, 2024, 3, 1),
            (2100, 2, 28, 2100, 3, 1),
            (2000, 2, 28, 2000, 2, 29),
        ] {
            let date = Date {
                year,
                month,
                day,
                weekday: 3,
            };
            let next = date.adjacent(true);
            assert_eq!(
                (next.year, next.month, next.day, next.weekday),
                (next_year, next_month, next_day, 4)
            );
            assert_eq!(next.adjacent(false), date);
        }
        let date = Date {
            year: 2026,
            month: 9,
            day: 30,
            weekday: 3,
        };
        assert_eq!(date.day_label(), "quarta, 30");
        assert_eq!(date.month_label(), "setembro de 2026");
        assert_eq!(date.neighbor(false), ("ter", "29".into(), None));
        assert_eq!(date.neighbor(true), ("qui", "1 out".into(), None));
        let jan = Date {
            year: 2027,
            month: 1,
            day: 1,
            weekday: 5,
        };
        assert_eq!(jan.neighbor(false), ("qui", "31 dez".into(), Some(2026)));
        assert_eq!(
            jan.adjacent(false).neighbor(true),
            ("sex", "1 jan".into(), Some(2027))
        );
        let mar = Date {
            year: 2028,
            month: 3,
            day: 1,
            weekday: 3,
        };
        assert_eq!(mar.neighbor(false), ("ter", "29 fev".into(), None));
        assert_eq!(
            mar.adjacent(false).neighbor(true),
            ("qua", "1 mar".into(), None)
        );
    }

    #[test]
    fn schedules_the_next_minute_from_the_actual_clock() {
        assert_eq!(Reading::next_minute_ms(SYSTEMTIME::default()), 60_015);
        let time = SYSTEMTIME {
            wHour: 23,
            wMinute: 59,
            wSecond: 59,
            wMilliseconds: 999,
            ..Default::default()
        };
        assert_eq!(Reading::next_minute_ms(time), 16);
        assert_eq!(
            (Reading::from(time).hour, Reading::from(time).minute),
            (23, 59)
        );
    }
}
