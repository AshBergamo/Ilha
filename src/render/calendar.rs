use super::*;
use crate::i18n::tr;
use crate::{
    clock::calendar::CELL,
    submenu::{Hit, Menu},
};

impl Renderer {
    pub(super) fn calendar(&self, menu: &Menu) {
        let Some(cal) = &menu.calendar else { return };
        self.text(
            &cal.month,
            rect(48., 56., 178., 28.),
            &self.card_label_center,
            TEXT,
        );
        let labels = if crate::i18n::english() {
            ["S", "M", "T", "W", "T", "F", "S"]
        } else {
            ["D", "S", "T", "Q", "Q", "S", "S"]
        };
        for (index, label) in labels.iter().enumerate() {
            self.text(
                label,
                rect(18. + index as f32 * CELL, 84., CELL, 20.),
                &self.caption,
                MUTED,
            );
        }
        for b in &cal.controls {
            let (x, y) = (b.x + b.w * 0.5, b.y + b.h * 0.5);
            let hit = Hit::Calendar(b.id);
            let pressed = menu.pressed == Some(hit);
            let selected = b.id == cal.selected.day as usize;
            if selected {
                self.dot(x, y, 11.7, BLUE, if pressed { 0.75 } else { 1. });
            } else if pressed || menu.hover == Some(hit) {
                self.dot(x, y, 11.7, TEXT, if pressed { 0.24 } else { 0.12 });
            }
            if b.id > 31 {
                let side = if b.id % 2 == 0 { -1. } else { 1. };
                for delta in [-4.5, 4.5] {
                    self.line(
                        (x - 2. * side, y + delta),
                        (x + 2. * side, y),
                        TEXT,
                        0.96,
                        1.65,
                    );
                }
                continue;
            }
            let today = b.id == cal.today.day as usize
                && cal.selected.year == cal.today.year
                && cal.selected.month == cal.today.month;
            let ink = if selected {
                DARK_INK
            } else if today {
                BLUE
            } else {
                TEXT
            };
            self.text(
                &b.id.to_string(),
                rect(b.x, b.y, b.w, b.h),
                &self.card_label_center,
                ink,
            );
            if cal.marked[b.id] {
                self.fill(
                    rect(x - 3., y + 7.5, 6., 2.),
                    1.,
                    if selected { DARK_INK } else { BLUE },
                    1.,
                );
            }
        }
        self.line((267., 60.), (267., 245.), EDGE, 0.9, 1.);
        let heading = format!("{:02}  ·  {}", cal.selected.day, cal.weekday);
        self.text(&heading, rect(282., 56., 136., 28.), &self.card_label, BLUE);
        if cal.pages() == 0 {
            let (message, note) = match cal.status {
                "Sem agenda vinculada" => {
                    (tr("Sem agenda vinculada"), tr("Arquivo local opcional"))
                }
                "Agenda local" => (tr("Sem compromissos"), tr("Para este dia")),
                "Agenda parcial" => (tr("Agenda parcial"), tr("Alguns itens incompatíveis")),
                status => (tr(status), tr("Confira o arquivo agenda.ics")),
            };
            self.text(message, rect(282., 102., 198., 22.), &self.title, TEXT);
            self.text(note, rect(282., 125., 198., 20.), &self.small, MUTED);
        } else {
            for (i, (time, title)) in cal.appointments().enumerate() {
                let y = 86. + i as f32 * 46.;
                if i > 0 {
                    self.line((284., y - 31.), (284., y + 3.), BLUE, 0.34, 1.);
                }
                self.dot(284., y + 9., 3., BLUE, 1.);
                self.text(&time, rect(293., y, 189., 18.), &self.detail, MUTED);
                self.text(
                    title,
                    rect(293., y + 16., 189., 23.),
                    &self.card_label,
                    TEXT,
                );
            }
            self.text(
                tr(cal.status),
                rect(282., 225., 132., 22.),
                &self.detail,
                MUTED,
            );
            if cal.pages() > 1 {
                self.text(
                    &format!("{} / {}", cal.page + 1, cal.pages()),
                    rect(413., 225., 69., 22.),
                    &self.time_right,
                    MUTED,
                );
            }
        }
    }
}
