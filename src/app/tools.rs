use super::*;
use crate::i18n::tr;

// Only the explicit Paste button reads text. A separate click confirms the query.
unsafe fn pasted_city(hwnd: HWND) -> Option<String> {
    use windows::Win32::System::{DataExchange::*, Memory::*};
    OpenClipboard(Some(hwnd)).ok()?;
    let text = GetClipboardData(13).ok().and_then(|h| {
        let global = HGLOBAL(h.0);
        let len = (GlobalSize(global) / 2).min(130);
        let ptr = GlobalLock(global).cast::<u16>();
        if ptr.is_null() {
            return None;
        }
        let chars = std::slice::from_raw_parts(ptr, len);
        let value = chars
            .iter()
            .position(|&c| c == 0)
            .and_then(|n| String::from_utf16(&chars[..n]).ok());
        let _ = GlobalUnlock(global);
        value
    });
    let _ = CloseClipboard();
    text.and_then(|s| crate::weather::city(&s))
}

impl App {
    pub(super) fn focusing(&self) -> bool {
        self.focus_session && self.countdown.running()
    }
    pub(super) unsafe fn refresh_weather(&mut self) {
        if !self.shell || self.visual_fixture {
            return;
        }
        let visible = self.target == View::Panel
            && matches!(self.tab.current, Tab::Home | Tab::Weather)
            && self
                .submenu
                .as_ref()
                .is_none_or(|m| m.kind == Action::Weather && !m.closing);
        if self.weather.update(self.hwnd, &self.settings.city, visible) {
            self.dirty();
        }
    }

    pub(super) fn weather_rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        match &self.city_preview {
            Some(city) if city.is_empty() => rows.push(Row::new(
                Target::Info,
                tr("Cidade inválida"),
                tr("Copie apenas o nome ou Cidade, UF"),
            )),
            Some(city) => rows.push(Row::new(
                Target::Choice(321),
                tr_format!("Usar {city}", city = city),
                tr("Enviar só esta cidade ao Open-Meteo"),
            )),
            None if self.settings.city.is_empty() => rows.push(Row::new(
                Target::Info,
                tr("Clima desativado"),
                tr("Copie uma cidade, por exemplo Curitiba, PR"),
            )),
            None => rows.push(Row::new(
                Target::Info,
                self.settings.city.clone(),
                tr("Cidade selecionada"),
            )),
        }
        rows.push(Row::new(
            Target::Choice(320),
            tr("Colar cidade brasileira"),
            tr("Confira o nome antes de consultar a previsão"),
        ));
        if !self.settings.city.is_empty() {
            rows.push(Row::new(
                Target::Choice(322),
                tr("Desativar clima e remover cidade"),
                "",
            ));
        }
        rows
    }
    pub(super) unsafe fn weather_command(&mut self, id: u32) -> Result<()> {
        if id == 320 {
            if self.shell {
                self.city_preview = Some(pasted_city(self.hwnd).unwrap_or_default());
            }
        } else {
            let city = if id == 322 {
                String::new()
            } else if let Some(city) = self.city_preview.take().filter(|s| !s.is_empty()) {
                city
            } else {
                return Ok(());
            };
            let mut next = self.settings.clone();
            next.city = city;
            if self.shell {
                next.save()?;
            }
            self.settings = next;
            self.city_preview = None;
            self.refresh_clock();
        }
        if let Some(m) = self.submenu.as_mut() {
            m.scroll = 0.;
            m.scroll_motion = None;
        }
        Ok(())
    }
    pub(super) fn timer_panel(&self) -> render::TimerPanel {
        render::TimerPanel {
            timer: self.countdown,
            focus: self.focus_session,
            minutes: self.minutes,
            focus_minutes: self.focus_minutes,
            finished: self.timer_finished,
            emphasis: self.tool_emphasis(Instant::now()),
        }
    }

    pub(super) fn timer_rows(&self, kind: Action) -> Vec<Row> {
        let command = |id, label: &str, detail: &str| Row::new(Target::Choice(id), label, detail);

        let focus = kind == Action::FocusPicker;
        let (minutes, start, step, detail) = if focus {
            (
                self.focus_minutes,
                308,
                314,
                tr("Só alertas térmicos na Ilha"),
            )
        } else {
            (self.minutes, 301, 304, tr("Contagem regressiva"))
        };
        vec![
            command(start, &minutes.to_string(), detail),
            command(step, "+1", tr("Adicionar 1 minuto")),
            command(step + 1, "−1", tr("Subtrair 1 minuto")),
            command(step + 2, "+5", tr("Adicionar 5 minutos")),
            command(step + 3, "−5", tr("Subtrair 5 minutos")),
        ]
    }

    pub(super) unsafe fn timer_command(&mut self, id: u32, now: Instant) -> Result<()> {
        self.tick_countdown(now)?;
        let previous = self.focusing();
        match id {
            300 | 301 | 308 if !self.countdown.active() => {
                self.timer_finished = false;
                self.timer_notice = None;
                self.focus_session = id == 308;
                let minutes = if self.focus_session {
                    self.focus_minutes
                } else {
                    self.minutes
                };
                self.countdown.start(
                    now,
                    (id != 300).then(|| Duration::from_secs(u64::from(minutes) * 60)),
                );
            }
            302 if self.countdown.running() => self.countdown.pause(now),
            302 => self.countdown.resume(now),
            303 => {
                self.countdown.reset();
                self.focus_session = false;
            }
            304..=307 | 314..=317 => {
                let minutes = if id >= 314 {
                    &mut self.focus_minutes
                } else {
                    &mut self.minutes
                };
                *minutes = minutes
                    .saturating_add_signed([1, -1, 5, -5][(id % 10 - 4) as usize])
                    .clamp(1, 1440);
            }
            _ => {}
        }
        if previous != self.focusing() {
            if self.focusing() {
                self.pending.clear();
                self.reaction = None;
            }
            self.update_filters();
        }
        self.refresh_badge();
        Ok(())
    }

    pub(super) unsafe fn tick_countdown(&mut self, now: Instant) -> Result<()> {
        let ended = self.countdown.tick(now);
        if ended {
            self.timer_finished = true;
            let title = if self.focus_session {
                tr("Concentração encerrada")
            } else {
                tr("Tempo esgotado")
            };
            self.focus_session = false;
            self.update_filters();
            self.refresh_badge();
            if !self.listener_paused() {
                self.timer_notice = Some(title);
                self.reconcile(false)?;
            }
        }
        if self.target == View::Panel
            && self.tab.current == Tab::Timers
            && self.submenu.is_none()
            && (self.countdown.running() || ended)
        {
            self.dirty();
        }
        Ok(())
    }
}
