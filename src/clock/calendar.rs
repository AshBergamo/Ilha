use super::{Date, MONTHS, SYSTEMTIME, WEEK};
use crate::i18n::tr;
use std::{fs::File, io::Read, path::Path};
use windows::Win32::System::Time::SystemTimeToTzSpecificLocalTimeEx;

const LIMIT: u64 = 1024 * 1024;
const PER_PAGE: usize = 3;
const FIRST_X: f32 = 18.;
pub const CELL: f32 = 34.;

#[derive(Clone)]
pub struct Control {
    pub id: usize,
    pub label: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub struct Calendar {
    pub today: Date,
    pub selected: Date,
    pub marked: [bool; 32],
    pub status: &'static str,
    pub month: String,
    pub weekday: &'static str,
    pub page: usize,
    pub controls: Vec<Control>,
    events: Vec<Event>,
    visible: Vec<usize>,
}

impl Calendar {
    pub fn new(today: Date) -> Self {
        let mut calendar = Self {
            today,
            selected: today,
            marked: [false; 32],
            status: "Sem agenda vinculada",
            month: String::new(),
            weekday: "",
            page: 0,
            controls: vec![],
            events: vec![],
            visible: vec![],
        };
        calendar.refresh();
        calendar
    }

    pub fn load(&mut self, path: &Path) {
        let mut input = String::new();
        let result = path.symlink_metadata().and_then(|metadata| {
            if !metadata.is_file() || metadata.len() > LIMIT {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
            File::open(path)?.take(LIMIT + 1).read_to_string(&mut input)
        });
        match result {
            Ok(n) if n as u64 <= LIMIT => self.import(&input),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => self.status = "Agenda indisponível",
        }
    }

    pub fn import(&mut self, input: &str) {
        self.events.clear();
        self.page = 0;
        self.status = "Agenda inválida";
        if input.len() as u64 <= LIMIT
            && input
                .trim_start_matches('\u{feff}')
                .starts_with("BEGIN:VCALENDAR")
            && input.trim_end().ends_with("END:VCALENDAR")
        {
            let text = input
                .replace("\r\n", "\n")
                .replace("\n ", "")
                .replace("\n\t", "");
            self.status = "Agenda local";
            for chunk in text.split("\nBEGIN:VEVENT\n").skip(1) {
                if self.events.len() == 2048 {
                    self.status = "Agenda parcial";
                    break;
                }
                if let Some((body, _)) = chunk.split_once("\nEND:VEVENT") {
                    if body.lines().any(|line| line == "STATUS:CANCELLED") {
                        continue;
                    }
                    if let Some(event) = Event::parse(body) {
                        self.events.push(event);
                        continue;
                    }
                }
                self.status = "Agenda parcial";
            }
            self.events.sort_by_key(|e| e.start);
        }
        self.refresh();
    }

    pub fn select(&mut self, id: usize) {
        match id {
            0 => self.selected = self.today,
            1..=31 if id <= self.length() => {
                let d = &mut self.selected;
                d.weekday = (d.weekday + 35 + id as u16 - d.day) % 7;
                d.day = id as u16;
            }
            32 | 33 => {
                let d = &mut self.selected;
                if (id == 32 && (d.year, d.month) == (1601, 1))
                    || (id == 33 && (d.year, d.month) == (9999, 12))
                {
                    return;
                }
                let month = d.month;
                let day = d.day;
                while d.month == month {
                    *d = d.adjacent(id == 33);
                }
                let next = day.min(Date::month_length(d.year, d.month));
                d.weekday = (d.weekday + 35 + next - d.day) % 7;
                d.day = next;
            }
            34 if self.page > 0 => self.page -= 1,
            35 if self.page + 1 < self.pages() => self.page += 1,
            _ => return,
        }
        if id < 34 {
            self.page = 0;
        }
        self.refresh();
    }

    fn length(&self) -> usize {
        Date::month_length(self.selected.year, self.selected.month) as usize
    }

    fn refresh(&mut self) {
        let date = self.selected;
        self.weekday = tr(WEEK[date.weekday as usize]);
        let month = tr(MONTHS[date.month as usize - 1]);
        self.month = format!("{month} {}", date.year);
        self.month[..1].make_ascii_uppercase();
        self.marked.fill(false);
        self.visible.clear();
        let first_date = key(Date { day: 1, ..date });
        let last_date = first_date + self.length() as u32 - 1;
        for (i, event) in self.events.iter().enumerate() {
            if event.start.0 > last_date {
                break;
            }
            let end = event.end.map_or(event.start.0, |(d, t)| {
                (d - u32::from(t.unwrap_or(0) == 0)).max(event.start.0)
            });
            if end < first_date {
                continue;
            }
            if key(date) >= event.start.0 && key(date) <= end {
                self.visible.push(i);
            }
            let left = event.start.0.max(first_date) - first_date + 1;
            let right = end.min(last_date) - first_date + 1;
            self.marked[left as usize..=right as usize].fill(true);
        }
        self.controls.clear();
        for (id, label, x) in [
            (32, tr("Mês anterior"), FIRST_X),
            (33, tr("Próximo mês"), 226.),
            (34, tr("Compromissos anteriores"), 420.),
            (35, tr("Próximos compromissos"), 452.),
        ] {
            if (id == 34 && self.page == 0) || (id == 35 && self.page + 1 >= self.pages()) {
                continue;
            }
            self.controls.push(Control {
                id,
                label: label.into(),
                x,
                y: 56.,
                w: 30.,
                h: 28.,
            });
        }
        let first = (date.weekday + 36 - date.day) % 7;
        for id in 1..=self.length() {
            let slot = first as usize + id - 1;
            let state = if date.day as usize == id {
                tr(", selecionado")
            } else {
                ""
            };
            let has_events = if self.marked[id] {
                tr(", com compromissos")
            } else {
                ""
            };
            self.controls.push(Control {
                id,
                label: tr_format!(
                    "{id} de {month} de {}{state}{has_events}",
                    date.year,
                    id = id,
                    month = month,
                    state = state,
                    has_events = has_events
                ),
                x: FIRST_X + CELL * (slot % 7) as f32,
                y: 104. + 24. * (slot / 7) as f32,
                w: CELL,
                h: 24.,
            });
        }
    }
    pub fn controls(&self) -> impl Iterator<Item = Control> + '_ {
        self.controls.iter().cloned()
    }
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        self.controls
            .iter()
            .find(|b| (b.x..b.x + b.w).contains(&x) && (b.y..b.y + b.h).contains(&y))
            .map(|b| b.id)
    }
    pub fn pages(&self) -> usize {
        self.visible.len().div_ceil(PER_PAGE)
    }
    pub fn appointments(&self) -> impl Iterator<Item = (String, &str)> {
        self.visible
            .iter()
            .skip(self.page * PER_PAGE)
            .take(PER_PAGE)
            .map(|&index| {
                let event = &self.events[index];
                let time = match event.start.1 {
                    None => tr("Dia todo").into(),
                    Some(_) if event.start.0 < key(self.selected) => tr("Continuação").into(),
                    Some(m) => format!("{:02}:{:02}", m / 60, m % 60),
                };
                (time, event.title.as_str())
            })
    }
}

fn key(d: Date) -> u32 {
    u32::from(d.year) * 10000 + u32::from(d.month) * 100 + u32::from(d.day)
}

// Local calendar date (YYYYMMDD) and optional local minute of day.
type Stamp = (u32, Option<u16>);
fn stamp(text: &str) -> Option<Stamp> {
    let utc = text.ends_with('Z');
    let value = text.strip_suffix('Z').unwrap_or(text);
    if !value.is_ascii() || !matches!(value.len(), 8 | 15) {
        return None;
    }
    let mut t = SYSTEMTIME {
        wYear: value[..4].parse().ok()?,
        wMonth: value[4..6].parse().ok()?,
        wDay: value[6..8].parse().ok()?,
        ..Default::default()
    };
    if !(1601..=9999).contains(&t.wYear)
        || !(1..=12).contains(&t.wMonth)
        || !(1..=Date::month_length(t.wYear, t.wMonth)).contains(&t.wDay)
    {
        return None;
    }
    if value.len() == 8 {
        return (!utc).then(|| (key(super::Reading::from(t).date), None));
    }
    if &value[8..9] != "T" {
        return None;
    }
    t.wHour = value[9..11].parse().ok()?;
    t.wMinute = value[11..13].parse().ok()?;
    t.wSecond = value[13..].parse().ok()?;
    if t.wHour >= 24 || t.wMinute >= 60 || t.wSecond >= 60 {
        return None;
    }
    if utc {
        let mut local = SYSTEMTIME::default();
        unsafe {
            SystemTimeToTzSpecificLocalTimeEx(None, &t, &mut local).ok()?;
        }
        t = local;
    }
    Some((
        key(super::Reading::from(t).date),
        Some(t.wHour * 60 + t.wMinute),
    ))
}

struct Event {
    title: String,
    start: Stamp,
    end: Option<Stamp>,
}
impl Event {
    fn parse(body: &str) -> Option<Self> {
        let (mut title, mut start, mut end) = (None, None, None);
        for line in body.lines() {
            let (name, value) = line.split_once(':')?;
            match name {
                "BEGIN" => break,
                "DTSTART" | "DTSTART;VALUE=DATE" | "DTSTART;VALUE=DATE-TIME" => {
                    start = Some(stamp(value)?)
                }
                "DTEND" | "DTEND;VALUE=DATE" | "DTEND;VALUE=DATE-TIME" => end = Some(stamp(value)?),
                // shortcut: skip recurring events and unknown time zones until a full iCalendar provider is configured.
                "RRULE" | "RDATE" | "RECURRENCE-ID" => return None,
                _ if name.starts_with("DTSTART;") || name.starts_with("DTEND;") => return None,
                _ if name == "SUMMARY" || name.starts_with("SUMMARY;") => title = Some(value),
                _ => {}
            }
        }
        let start = start?;
        if end.is_some_and(|v| v < start) {
            return None;
        }
        let title = title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(tr("Compromisso"))
            .chars()
            .take(128)
            .filter(|c| !c.is_control())
            .collect::<String>()
            .replace("\\,", ",")
            .replace("\\;", ";")
            .replace("\\n", " ")
            .replace("\\N", " ")
            .replace("\\\\", "\\");
        Some(Self { title, start, end })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const LAST: Date = Date {
        year: 2024,
        month: 1,
        day: 31,
        weekday: 3,
    };

    #[test]
    fn dates_cover_leap_months_year_boundaries_and_the_sixth_row() {
        let mut c = Calendar::new(LAST);
        c.select(33);
        assert_eq!(
            (c.selected.month, c.selected.day, c.selected.weekday),
            (2, 29, 4)
        );
        c.select(1);
        assert_eq!(c.selected.weekday, 4);
        c.select(32);
        c.select(32);
        assert_eq!(
            (c.selected.year, c.selected.month, c.selected.weekday),
            (2023, 12, 5)
        );
        c.select(31);
        assert_eq!(c.selected.weekday, 0);
        assert_eq!(c.hit(35., 236.), Some(31));
        for b in c.controls() {
            assert_eq!(c.hit(b.x + b.w / 2., b.y + b.h / 2.), Some(b.id));
        }
        c.select(0);
        assert_eq!(c.selected, LAST);
    }

    #[test]
    fn local_ics_unfolds_sorts_pages_and_excludes_midnight_end() {
        let mut c = Calendar::new(LAST);
        let event = |body: &str| format!("BEGIN:VEVENT\n{body}\nEND:VEVENT\n");
        let mut data = String::from("BEGIN:VCALENDAR\n");
        data += &event(
            "DTSTART;VALUE=DATE:20240130\nDTEND;VALUE=DATE:20240201\nSUMMARY:Reu\n nião\\, teste",
        );
        for hour in [15, 12, 9] {
            data += &event(&format!("DTSTART:20240131T{hour:02}0000\nSUMMARY:Evento"));
        }
        data += &event("DTSTART:20240131T074500\nSTATUS:CANCELLED");
        data += "END:VCALENDAR";
        c.import(&data);
        assert_eq!(c.pages(), 2);
        assert_eq!(
            c.appointments().next(),
            Some(("Dia todo".to_string(), "Reunião, teste"))
        );
        assert_eq!(c.appointments().nth(1).unwrap().0, "09:00");
        c.select(35);
        assert_eq!(c.appointments().next().unwrap().0, "15:00");
        c.select(33);
        assert_eq!(c.pages(), 0);
        assert!(!c.marked[1]);
    }

    #[test]
    fn unsupported_or_invalid_data_is_never_presented_as_known() {
        let mut c = Calendar::new(LAST);
        for input in [
            "20241301",
            "20230229",
            "20240101T240000",
            "20240101T003061",
            "não data",
        ] {
            assert_eq!(stamp(input), None);
        }
        assert!(stamp("20241205T213000Z").is_some());
        c.import("BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:20240131T074500\nRRULE:FREQ=DAILY\nEND:VEVENT\nEND:VCALENDAR");
        assert_eq!(c.status, "Agenda parcial");
        assert_eq!(c.pages(), 0);
        c.import("BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART;TZID=Europe/Paris:20240131T074500\nEND:VEVENT\nEND:VCALENDAR");
        assert_eq!(c.pages(), 0);
        c.import(&"x".repeat(LIMIT as usize + 1));
        assert_eq!(c.status, "Agenda inválida");
    }
}
