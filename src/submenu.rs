use crate::i18n::tr;
use crate::model::{Action, Liquid, RadioStatus, Volume};
use std::time::{Duration, Instant};
use windows::Win32::UI::WindowsAndMessaging::HICON;

pub const DURATION: Duration = Duration::from_millis(195);
pub const SCROLL_DURATION: Duration = Duration::from_millis(170);
pub const MAX_HEIGHT: f32 = 306.0;
pub const LIST_TOP: f32 = 56.0;
pub const FOOT: f32 = 55.0;
pub const ROW: f32 = 46.0;
pub const LEFT: f32 = 18.0;
pub const RIGHT: f32 = 482.0;
pub const BAR_LEFT: f32 = 302.0;
pub const BAR_RIGHT: f32 = 432.0;
pub const SCROLL_LEFT: f32 = RIGHT - 13.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Battery(u64, crate::system::peripherals::Kind),
    ResetBattery,
    Device(String),
    Session((String, String)),
    Radio,
    Refresh,
    AlertOption(u32),
    AlertApps,
    Recent(String, crate::notifications::Kind),
    Page(Action),
    Choice(u32),
    Activity(u32),
    AlertSource(String),
    Info,
}

#[derive(Clone, Copy, Default)]
pub enum DeviceIcon {
    #[default]
    Speaker,
    Mic,
    Headphones,
    Display,
}

pub struct Row {
    pub target: Target,
    pub label: String,
    pub detail: String,
    pub compact_detail: Option<Box<str>>,
    pub highlighted: bool,
    pub volume: Volume,
    pub icon: HICON,
    pub device_icon: DeviceIcon,
    pub battery: Option<u8>,
}

impl Row {
    pub fn new(target: Target, label: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            target,
            label: label.into(),
            detail: detail.into(),
            compact_detail: None,
            highlighted: false,
            volume: Volume::default(),
            icon: HICON::default(),
            device_icon: DeviceIcon::default(),
            battery: None,
        }
    }

    pub fn alert_source(id: &str, name: &str, state: &str, duplicate: bool) -> Self {
        let target = Target::AlertSource(id.into());
        if !duplicate || id.contains(['/', '\\']) {
            return Self::new(target, name, state);
        }
        // Keep the full public identifier for hover and UIA. Prepare the shorter
        // list text once, retaining both the publisher and the profile suffix.
        let mut row = Self::new(target, name, format!("{state} · {id}"));
        let mut edges = id.char_indices();
        if let (Some((first, _)), Some((last, _))) = (edges.nth(7), edges.nth_back(15)) {
            let head = id[..first].trim_end_matches('.');
            let tail = id[last..].trim_start_matches('.');
            row.compact_detail = Some(format!("{state} · {head}…{tail}").into_boxed_str());
        }
        row
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Calendar(usize),
    Back,
    Close,
    Detail(usize),
    Panel(Action),
    Settings,
    Scrollbar,
    Row(usize),
    Level(usize),
    Mute(usize),
}

pub struct TimerButton {
    pub row: usize,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy)]
pub struct RowBounds {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RowBounds {
    fn contains(self, x: f32, y: f32) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

impl TimerButton {
    const fn step(row: usize, cx: f32) -> Self {
        Self {
            row,
            x: cx - 24.,
            y: 84.,
            w: 48.,
            h: 48.,
        }
    }

    fn contains(&self, x: f32, y: f32) -> bool {
        let radius = self.h * 0.5;
        let dx = x - x.clamp(self.x + radius, self.x + self.w - radius);
        let dy = y - (self.y + radius);
        dx * dx + dy * dy <= radius * radius
    }
}

// Visual and accessibility order. Keep the original command rows for activation.
pub const TIMER_BUTTONS: [TimerButton; 5] = [
    TimerButton::step(4, 60.),
    TimerButton::step(2, 122.),
    TimerButton::step(1, 378.),
    TimerButton::step(3, 440.),
    TimerButton {
        row: 0,
        x: 186.,
        y: 185.,
        w: 128.,
        h: 40.,
    },
];

pub struct Menu {
    pub calendar: Option<crate::clock::calendar::Calendar>,
    pub traffic: crate::system::traffic::Traffic,
    pub kind: Action,
    pub rows: Vec<Row>,
    pub levels: Vec<Liquid>,
    pub closing: bool,
    pub first_app: Option<String>,
    pub from_history: bool,
    pub filter_apps: bool,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    pub drag: Option<(String, String)>,
    pub scroll: f32,
    pub scroll_motion: Option<(f32, f32, Instant)>,
}

pub fn ease(progress: f32) -> f32 {
    1.0 - (1.0 - progress.clamp(0.0, 1.0)).powi(3)
}

impl Menu {
    pub fn new(kind: Action) -> Self {
        Self {
            calendar: (kind == Action::Calendar).then(|| {
                crate::clock::calendar::Calendar::new(crate::clock::Reading::now().0.date)
            }),
            traffic: Default::default(),
            kind,
            rows: Vec::new(),
            levels: Vec::new(),
            closing: false,
            first_app: None,
            from_history: false,
            filter_apps: false,
            hover: None,
            pressed: None,
            drag: None,
            scroll: 0.0,
            scroll_motion: None,
        }
    }

    pub fn title(&self) -> &'static str {
        match self.kind {
            Action::Input => tr("Entrada de áudio"),
            Action::Output => tr("Saída de áudio"),
            Action::Mixer => tr("Mixer de áudio"),
            Action::Alerts => tr("Notificações"),
            Action::AlertHistory => tr("Avisos recentes"),
            Action::AlertApps => tr("Aplicativos"),
            Action::Settings => tr("Ajustes"),
            Action::Activities => tr("Atividades"),
            Action::AudioStyle => tr("Visualizador de áudio"),
            Action::Palette => tr("Cor de destaque"),
            Action::ClockStyle => tr("Relógio"),
            Action::TabOrder => tr("Ordem das abas"),
            Action::TabVisibility => tr("Abas visíveis"),
            Action::Integrations => tr("Integrações"),
            Action::Options => tr("Preferências"),
            Action::Updates => tr("Atualizações"),
            Action::Support => tr("Diagnóstico"),
            Action::TabSlot(_) => tr("Escolha a aba"),
            Action::Capsule => tr("Cápsula"),
            Action::MetricOrder => tr("Ordem das métricas"),
            Action::MetricSlot(_) => tr("Escolha a métrica"),
            Action::Wifi => "Wi-Fi",
            Action::Traffic => tr("Tráfego de rede"),
            Action::Calendar => tr("Calendário"),
            Action::Batteries => tr("Baterias"),
            Action::RenameBattery => tr("Renomear periférico"),
            Action::Weather => tr("Cidade"),
            Action::DurationPicker => tr("Duração"),
            Action::FocusPicker => tr("Concentração"),
            Action::Bluetooth => "Bluetooth",
            _ => unreachable!(),
        }
    }

    pub fn settings(&self) -> &'static str {
        match self.kind {
            Action::Input | Action::Output => tr("Configurações de som"),
            Action::Mixer => tr("Mixer do Windows"),
            Action::Alerts => tr("Testar aviso na Ilha"),
            Action::AlertHistory if self.rows.len() > 1 => tr("Limpar histórico da Ilha"),
            Action::AlertHistory => tr("Voltar ao sistema"),
            Action::Settings => tr("Preferências e atividades"),
            Action::Updates | Action::Support => tr("Voltar às preferências"),
            Action::Activities => tr("Limpar indicador do Codex"),
            Action::TabOrder | Action::MetricOrder => tr("Restaurar ordem original"),
            Action::MetricSlot(_) => tr("Voltar à ordem das métricas"),
            Action::Options | Action::Capsule | Action::Integrations => tr("Voltar aos ajustes"),
            Action::TabSlot(_) => tr("Voltar à ordem das abas"),
            Action::AudioStyle | Action::Palette | Action::ClockStyle | Action::TabVisibility => {
                tr("Voltar aos ajustes")
            }
            Action::AlertApps if self.filter_apps => tr("Mostrar todos os aplicativos"),
            Action::AlertApps => tr("Mostrar só recentes e configurados"),
            Action::Wifi => tr("Configurações de Wi-Fi"),
            Action::Traffic => tr("Voltar ao Wi-Fi"),
            Action::Calendar => tr("Hoje"),
            Action::Batteries => tr("Voltar à Principal"),
            Action::RenameBattery => tr("Salvar nome"),
            Action::Weather => tr("Voltar ao clima"),
            Action::DurationPicker | Action::FocusPicker => tr("Voltar ao tempo"),
            Action::Bluetooth => tr("Configurações de Bluetooth"),
            _ => unreachable!(),
        }
    }

    pub fn height(&self) -> f32 {
        if matches!(
            self.kind,
            Action::Calendar
                | Action::Settings
                | Action::Options
                | Action::TabOrder
                | Action::TabSlot(_)
                | Action::TabVisibility
        ) {
            return MAX_HEIGHT;
        }
        if matches!(self.kind, Action::Updates | Action::Support) {
            return (LIST_TOP + FOOT + ROW * 5.).min(MAX_HEIGHT);
        }
        if self.kind == Action::Traffic {
            return 265.;
        }
        (LIST_TOP + FOOT + ROW * self.rows.len().clamp(2, 4) as f32).min(MAX_HEIGHT)
    }

    pub fn timer_picker(&self) -> bool {
        matches!(self.kind, Action::DurationPicker | Action::FocusPicker)
    }

    // Keep every tab position visible, including when choosing its replacement.
    pub fn row_step(&self) -> f32 {
        match self.kind {
            Action::Settings
            | Action::Options
            | Action::TabOrder
            | Action::TabSlot(_)
            | Action::TabVisibility => {
                (MAX_HEIGHT - FOOT - LIST_TOP) / crate::model::Tab::ALL.len() as f32
            }
            Action::Updates | Action::Support => (MAX_HEIGHT - FOOT - LIST_TOP) / 5.,
            Action::MetricOrder | Action::MetricSlot(_) | Action::Integrations => ROW * 4.0 / 5.0,
            _ => ROW,
        }
    }

    pub fn row_height(&self) -> f32 {
        let gap = match self.kind {
            Action::Settings
            | Action::Options
            | Action::TabOrder
            | Action::TabSlot(_)
            | Action::TabVisibility => 3.0,
            _ => 6.0,
        };
        self.row_step() - gap
    }

    pub fn max_scroll(&self) -> f32 {
        if self.timer_picker() || self.kind == Action::Palette {
            return 0.;
        }
        (self.rows.len() as f32 * self.row_step() - (self.height() - FOOT - LIST_TOP)).max(0.0)
    }

    // Drawing, pointer input and UI Automation share the entire choice, including its label.
    pub fn row_bounds(&self, index: usize) -> RowBounds {
        if self.kind == Action::Palette {
            const PITCH: f32 = 146.;
            return RowBounds {
                x: (LEFT + RIGHT - 3. * PITCH) * 0.5 + (index % 3) as f32 * PITCH + 5.,
                y: LIST_TOP + (index / 3) as f32 * ROW * 2. + 4.,
                w: PITCH - 10.,
                h: ROW * 2. - 8.,
            };
        }
        let right = if self.max_scroll() > 0. {
            SCROLL_LEFT
        } else {
            RIGHT
        };
        RowBounds {
            x: LEFT,
            y: LIST_TOP + index as f32 * self.row_step() - self.scroll,
            w: right - LEFT,
            h: self.row_height(),
        }
    }

    pub fn advance_audio(&mut self, dt: f32, animate: bool) -> bool {
        let mut moving = false;
        for (i, (row, bar)) in self.rows.iter().zip(&mut self.levels).enumerate() {
            let held = matches!(&row.target,Target::Session(id) if self.drag.as_ref()==Some(id));
            if !row.volume.available || !animate || held {
                bar.set_level(row.volume.level);
            } else {
                moving |= bar.advance(row.volume.level, dt);
            }
            let active = row.volume.available && (held || self.hover == Some(Hit::Level(i)));
            moving |= bar.interact(
                active,
                self.pressed == Some(Hit::Mute(i)),
                if animate { dt } else { 1. },
            );
        }
        moving
    }

    pub fn set_rows(&mut self, rows: Vec<Row>) {
        if self
            .rows
            .iter()
            .map(|r| &r.target)
            .ne(rows.iter().map(|r| &r.target))
        {
            self.hover = None;
            self.pressed = None;
            // Do not carry a moving level across a change of session or order.
            if self.kind == Action::Mixer {
                self.levels = rows
                    .iter()
                    .map(|row| Liquid::at(row.volume.level))
                    .collect();
            }
        }
        self.rows = rows;
        let max = self.max_scroll();
        self.scroll = self.scroll.min(max);
        if let Some((from, to, start)) = self.scroll_motion {
            self.scroll_motion = Some((from.min(max), to.min(max), start));
        }
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        if self.closing || !(LEFT..RIGHT).contains(&x) {
            return None;
        }
        if (8.0..44.0).contains(&y) && x < 62.0 {
            return Some(Hit::Back);
        }
        if (8.0..44.0).contains(&y) && x >= 440.0 {
            return Some(Hit::Close);
        }
        if (self.height() - 43.0..self.height() - 10.0).contains(&y) {
            return Some(Hit::Settings);
        }
        if !(LIST_TOP..self.height() - FOOT).contains(&y) {
            return None;
        }
        if self.kind == Action::Traffic {
            return None;
        }
        if let Some(cal) = &self.calendar {
            return cal.hit(x, y).map(Hit::Calendar);
        }
        if self.timer_picker() {
            return TIMER_BUTTONS
                .iter()
                .find(|button| button.row < self.rows.len() && button.contains(x, y))
                .map(|button| Hit::Row(button.row));
        }
        if self.max_scroll() > 0.0 && x >= SCROLL_LEFT {
            return Some(Hit::Scrollbar);
        }
        let i = if self.kind == Action::Palette {
            (0..self.rows.len()).find(|&i| self.row_bounds(i).contains(x, y))?
        } else {
            let i = ((y - LIST_TOP + self.scroll) / self.row_step()) as usize;
            if !self.row_bounds(i).contains(x, y) {
                return None;
            }
            i
        };
        let row = self.rows.get(i)?;
        match row.target {
            Target::Battery(..)
            | Target::ResetBattery
            | Target::Device(_)
            | Target::Radio
            | Target::Refresh
            | Target::AlertOption(_)
            | Target::Page(_)
            | Target::Choice(_)
            | Target::Activity(_)
            | Target::AlertApps
            | Target::Recent(..)
            | Target::AlertSource(_) => Some(Hit::Row(i)),
            Target::Session(_) if row.volume.available => {
                if (BAR_LEFT..=BAR_RIGHT).contains(&x) {
                    Some(Hit::Level(i))
                } else if (444.0..468.0).contains(&x) {
                    Some(Hit::Mute(i))
                } else if x < 265.0 {
                    Some(Hit::Detail(i))
                } else {
                    None
                }
            }
            Target::Session(_) | Target::Info => Some(Hit::Detail(i)),
        }
    }

    pub fn level(x: f32) -> f32 {
        ((x - BAR_LEFT) / (BAR_RIGHT - BAR_LEFT)).clamp(0.0, 1.0)
    }
}

pub fn radio_label(kind: Action, status: RadioStatus) -> &'static str {
    match (kind, status) {
        (Action::Wifi, RadioStatus::On) => tr("Ativado · sem conexão"),
        (_, RadioStatus::Connected) => tr("Conectado"),
        (_, RadioStatus::On) => tr("Ativado"),
        (_, RadioStatus::Off) => tr("Desativado"),
        (_, RadioStatus::Disabled) => tr("Bloqueado pelo Windows"),
        _ => tr("Indisponível"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixer_tracks_external_change_but_never_transfers_it_to_a_new_session() {
        let mut menu = Menu::new(Action::Mixer);
        let make = |id: &str, level| {
            let mut row = Row::new(Target::Session(("USB".into(), id.into())), id, "");
            row.volume = Volume {
                level,
                available: true,
                muted: false,
            };
            vec![row]
        };
        menu.set_rows(make("A", 0.));
        menu.set_rows(make("A", 0.52));
        assert!(menu.advance_audio(0.055, true));
        assert!((menu.levels[0].level() - 0.26).abs() < 0.001);
        menu.drag = Some(("USB".into(), "A".into()));
        menu.advance_audio(0.016, true);
        assert_eq!(menu.levels[0].level(), 0.52);
        menu.set_rows(make("B", 0.12));
        assert!(!menu.advance_audio(0.016, true));
        assert_eq!(menu.levels[0].level(), 0.12);
        menu.set_rows(make("B", 0.57));
        assert!(!menu.advance_audio(0., false));
        assert_eq!(menu.levels[0].level(), 0.57);
    }

    #[test]
    fn duplicate_alert_apps_keep_both_ends_and_the_full_public_id() {
        for suffix in ["trabalho", "pessoal"] {
            let id = format!("exemplo.notificacoes.cliente.versao.desktop.{suffix}");
            let row = Row::alert_source(&id, "Mensagens", "Permitido por padrão", true);
            assert_eq!(row.detail, format!("Permitido por padrão · {id}"));
            assert_eq!(row.target, Target::AlertSource(id));
            assert_eq!(
                row.compact_detail.as_deref().unwrap(),
                format!("Permitido por padrão · exemplo…desktop.{suffix}")
            );
        }
        let row = Row::alert_source(
            "edição.área.de.notificações.🟢trabalho",
            "App",
            "Ativo",
            true,
        );
        let compact = row.compact_detail.as_deref().unwrap();
        assert!(compact.starts_with("Ativo · edição…") && compact.ends_with("🟢trabalho"));
        let row = Row::alert_source("app.curto", "App", "Ativo", true);
        assert_eq!(row.detail, "Ativo · app.curto");
        assert!(row.compact_detail.is_none());
    }

    #[test]
    fn unique_alert_apps_and_paths_never_add_ids_to_their_descriptions() {
        for (id, duplicate) in [
            ("empresa.mensagens.desktop.trabalho", false),
            (r"C:\pasta\privada\mensagens.exe", true),
            ("C:/pasta/privada/mensagens.exe", true),
        ] {
            let row = Row::alert_source(id, "Mensagens", "Silenciado na Ilha", duplicate);
            assert_eq!(row.detail, "Silenciado na Ilha");
            assert!(row.compact_detail.is_none());
        }
    }

    #[test]
    fn all_palette_discs_and_captions_are_reachable_without_scrolling() {
        let mut menu = Menu::new(Action::Palette);
        menu.set_rows(crate::app::extras::Preferences::default().rows(Action::Palette));
        assert_eq!(menu.rows.len(), 6);
        assert_eq!(menu.max_scroll(), 0.);
        for (i, row) in menu.rows.iter().enumerate() {
            assert_eq!(row.target, Target::Choice(120 + i as u32));
            let cell = menu.row_bounds(i);
            assert!(cell.x >= LEFT && cell.x + cell.w <= RIGHT);
            assert!(cell.y >= LIST_TOP && cell.y + cell.h <= menu.height() - FOOT);
            let x = cell.x + cell.w / 2.;
            for y in [cell.y + 31., cell.y + 68.] {
                assert_eq!(menu.hit(x, y), Some(Hit::Row(i)));
            }
            assert_eq!(menu.hit(cell.x + cell.w, cell.y + 31.), None);
            assert_eq!(menu.hit(x, cell.y + cell.h), None);
        }
        assert_eq!(menu.hit(110., menu.height() - 24.), Some(Hit::Settings));
    }

    #[test]
    fn scroll_hits_only_visible_rows_and_keeps_navigation_fixed() {
        let mut menu = Menu::new(Action::Output);
        menu.set_rows(
            (0..9)
                .map(|i| Row::new(Target::Device(i.to_string()), "", ""))
                .collect(),
        );
        assert_eq!(menu.hit(35.0, LIST_TOP + 6.0), Some(Hit::Row(0)));
        menu.scroll = menu.max_scroll();
        assert_eq!(menu.hit(35.0, LIST_TOP + 6.0), Some(Hit::Row(5)));
        assert_eq!(
            menu.hit(35.0, menu.height() - FOOT - 12.0),
            Some(Hit::Row(8))
        );
        assert_eq!(menu.hit(35.0, menu.height() - FOOT + 1.0), None);
        assert_eq!(menu.hit(35.0, menu.height() - 22.0), Some(Hit::Settings));
        assert_eq!(menu.hit(35.0, 20.0), Some(Hit::Back));
        assert_eq!(menu.hit(455.0, 20.0), Some(Hit::Close));
    }
}
