use super::*;
use crate::i18n::tr;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

#[derive(Clone, Copy, Default)]
pub struct TimerPanel {
    pub timer: crate::app::timer::Timer,
    pub focus: bool,
    pub minutes: u32,
    pub focus_minutes: u32,
    pub finished: bool,
    pub emphasis: [f32; 3],
}

const TOOLS: [(Action, D2D_RECT_F); 3] = [
    (Action::Stopwatch, rect(18., 53., 148., 110.)),
    (Action::DurationPicker, rect(176., 53., 148., 110.)),
    (Action::FocusPicker, rect(334., 53., 148., 110.)),
];
const ACTIVE: [(Action, D2D_RECT_F); 2] = [
    (Action::ToggleTimer, rect(302., 69., 86., 82.)),
    (Action::ResetTimer, rect(392., 69., 86., 82.)),
];

impl TimerPanel {
    pub fn blend(from: [f32; 3], target: [f32; 3], progress: f32) -> [f32; 3] {
        let k = phase(progress, 0., 1.);
        std::array::from_fn(|i| from[i] + (target[i] - from[i]) * k)
    }

    pub fn emphasis(hit: Option<Action>) -> [f32; 3] {
        TOOLS.map(|(action, _)| if Some(action) == hit { 1. } else { 0. })
    }

    pub fn controls(&self) -> &'static [(Action, D2D_RECT_F)] {
        if self.timer.active() {
            &ACTIVE
        } else {
            &TOOLS
        }
    }

    fn mode(&self) -> &'static str {
        if self.focus {
            tr("Concentração")
        } else if self.timer.limit().is_some() {
            tr("Temporizador")
        } else {
            tr("Cronômetro")
        }
    }

    fn toggle(&self) -> &'static str {
        if self.timer.running() {
            tr("Pausar")
        } else {
            tr("Continuar")
        }
    }

    pub fn label(&self, action: Action, now: Instant) -> String {
        match action {
            Action::Stopwatch => tr("Iniciar cronômetro").into(),
            Action::DurationPicker => {
                tr_format!("Temporizador, ajustar duração, {} min", self.minutes)
            }
            Action::FocusPicker => {
                tr_format!("Concentração, silenciar avisos, {} min", self.focus_minutes)
            }
            Action::ToggleTimer => format!(
                "{} {}, {}",
                self.toggle(),
                self.mode(),
                self.timer.label(now)
            ),
            Action::ResetTimer => tr("Encerrar e zerar").into(),
            _ => unreachable!(),
        }
    }
}

impl Renderer {
    pub(super) fn timer_icon(&self, x: f32, y: f32, ink: u32) {
        self.ring((x, y + 1.4), 6.25, 1.6, ink, 1.);
        self.round_line((x - 2., y - 7.6), (x + 2., y - 7.6), ink, 1.6);
        self.round_line((x, y + 1.4), (x + 2.4, y - 1.35), ink, 1.64);
    }

    fn mode_icon(&self, action: Action, x: f32, y: f32) {
        match action {
            Action::Stopwatch => self.timer_icon(x, y, BLUE),
            Action::DurationPicker => {
                self.arc((x, y), 8., -FRAC_PI_2, FRAC_PI_2, BLUE, 1.);
                self.arc((x, y), 8., FRAC_PI_2, PI * 1.32, BLUE, 1.);
                self.line((x, y), (x, y - 8.), BLUE, 1., 1.8);
                self.line((x, y), (x + 4., y + 2.), BLUE, 1., 1.8);
            }
            _ => self.rosette(x, y, 0.64, 0.),
        }
    }

    fn rosette(&self, x: f32, y: f32, scale: f32, hover: f32) {
        let spread = (9.4 + 1.8 * hover) * scale;
        for i in 0..6 {
            let a = i as f32 * TAU / 6. - FRAC_PI_2 + 0.25 * hover;
            self.dot(
                x + a.cos() * spread,
                y + a.sin() * spread,
                8.7 * scale,
                BLUE,
                0.58 + 0.13 * hover,
            );
        }
        self.dot(
            x,
            y,
            7. * scale,
            tint_between(SURFACE, self.accent, 0.15 + 0.10 * hover),
            1.,
        );
        self.dot(x, y, (3.5 + hover * 0.6) * scale, TEXT, 1.);
    }

    fn instrument(&self, action: Action, x: f32, hover: f32, pressed: bool) {
        let y = 75. - 1.5 * hover + if pressed { 1.5 } else { 0. };
        let dark = tint_between(SURFACE, self.accent, 0.15 + 0.10 * hover);
        let polar = |angle: f32, r: f32| (x + r * angle.cos(), y + r * angle.sin());
        match action {
            Action::Stopwatch => {
                let cap = y - 21. + 1.4 * hover;
                self.fill(rect(x - 4., cap, 8., 3.), 1.5, BLUE, 1.);
                self.line((x, cap + 2.), (x, y - 14.), BLUE, 1., 2.);
                self.line((x + 10., y - 11.), (x + 13., y - 14.), BLUE, 1., 3.);
                self.dot(x, y, 16.4, BLUE, 1.);
                self.dot(x, y, 14.3, dark, 1.);
                for i in 0..12 {
                    let a = i as f32 * TAU / 12.;
                    self.line(
                        polar(a, if i % 3 == 0 { 9.8 } else { 11.5 }),
                        polar(a, 13.2),
                        BLUE,
                        0.84,
                        1.3,
                    );
                }
                let angle = -0.95 + 1.04 * hover;
                self.line(polar(angle, -3.5), polar(angle, 10.5), TEXT, 1., 1.8);
                self.dot(x, y, 2.25, TEXT, 1.);
            }
            Action::DurationPicker => {
                let sweep = TAU * (0.68 + 0.15 * hover);
                self.dot(x, y, 18., dark, 1.);
                for i in 0..24 {
                    let a = i as f32 * TAU / 24.;
                    let major = i % 6 == 0;
                    let light = 1. - phase((a - sweep).abs(), 0., 0.7);
                    self.line(
                        polar(a - FRAC_PI_2, if major { 10.6 } else { 12.6 }),
                        polar(a - FRAC_PI_2, 17.3),
                        BLUE,
                        0.52 + 0.48 * light,
                        if major { 2.1 } else { 1.65 },
                    );
                }
                let tip = polar(sweep - FRAC_PI_2, 9.);
                self.line((x, y), tip, TEXT, 1., 2.1);
                self.dot(x, y, 2., TEXT, 1.);
            }
            Action::FocusPicker => self.rosette(x, y, 1., hover),
            _ => unreachable!(),
        }
    }

    pub(super) fn timer_panel(&mut self, frame: &Frame<'_>, show: f32) -> Result<()> {
        self.flow = show;
        let panel = frame.timers;
        let timer = panel.timer;
        if !timer.active() {
            self.begin_group(show);
            for (i, (action, area)) in TOOLS.into_iter().enumerate() {
                self.instrument(
                    action,
                    center(area).0,
                    panel.emphasis[i],
                    frame.pressed == Some(action),
                );
            }
            self.end_group(show);
            self.flow = show;
            for (i, (action, area)) in TOOLS.into_iter().enumerate() {
                let (x, _) = center(area);
                let state = frame.control_state(action, false);
                let hover = panel.emphasis[i];
                let (name, detail) = match action {
                    Action::Stopwatch => (tr("Cronômetro"), tr("Iniciar").into()),
                    Action::DurationPicker => {
                        (tr("Temporizador"), format!("{} min", panel.minutes))
                    }
                    _ => (tr("Concentração"), format!("{} min", panel.focus_minutes)),
                };
                self.text(
                    name,
                    rect(area.left, 96., 148., 24.),
                    &self.card_label_center,
                    TEXT,
                );
                if action == Action::Stopwatch {
                    let accent = if state == ControlState::Pressed {
                        MUTED
                    } else {
                        tint_between(self.accent, TEXT, hover * 0.6)
                    };
                    self.fill(rect(x - 43., 121., 86., 27.), 13.5, accent, 1.);
                    self.transport(Action::Toggle, (x - 24., 134.5), false, true)?;
                    self.text(
                        &detail,
                        rect(x - 14., 121., 50., 27.),
                        &self.card_label_center,
                        DARK_INK,
                    );
                } else {
                    let tip = x
                        + self.text_width(&detail, &self.card_label_center) * 0.5
                        + 6.
                        + 2. * hover;
                    let tone = tint_between(self.accent, TEXT, hover * 0.8);
                    self.text(
                        &detail,
                        rect(area.left - 6., 121., 148., 27.),
                        &self.card_label_center,
                        tone,
                    );
                    for dy in [-4., 4.] {
                        self.line((tip - 2., 134.5 + dy), (tip + 2., 134.5), tone, 1., 1.5);
                    }
                }
            }
            return Ok(());
        }
        let running = timer.running();
        let message = match (panel.focus, running) {
            (true, true) => tr("Só alertas térmicos"),
            (true, false) => tr("Em pausa · Avisos liberados"),
            (_, true) => tr("Em andamento"),
            (_, false) => tr("Em pausa"),
        };
        let progress = timer
            .progress(frame.now)
            .map_or((timer.seconds(frame.now) % 60) as f32 / 60., |p| 1. - p);
        for i in 0..4 {
            let a = (i as f32 - 1.) * FRAC_PI_2;
            self.arc((61., 106.), 31., a, a + FRAC_PI_2, RAIL, 1.);
            let part = (progress * 4. - i as f32).clamp(0., 1.);
            if part > 0. {
                self.arc((61., 106.), 31., a, a + part * FRAC_PI_2, BLUE, 1.);
            }
        }
        let angle = progress * TAU - FRAC_PI_2;
        self.dot(
            61. + 31. * angle.cos(),
            106. + 31. * angle.sin(),
            3.4,
            BLUE,
            1.,
        );
        let mode = if panel.focus {
            Action::FocusPicker
        } else if timer.limit().is_some() {
            Action::DurationPicker
        } else {
            Action::Stopwatch
        };
        if mode == Action::Stopwatch {
            for i in 0..12 {
                let (dx, dy) = (TAU * i as f32 / 12.).sin_cos();
                let at = |radius: f32| (61. + radius * dx, 106. + radius * dy);
                self.line(at(36.), at(39.), MUTED, 0.70, 1.45);
            }
        }
        self.mode_icon(mode, 61., 106.);
        self.text(
            panel.mode(),
            rect(100., 57., 192., 22.),
            &self.card_label_center,
            BLUE,
        );
        self.cached_text(
            &timer.label(frame.now),
            rect(100., 79., 192., 51.),
            &self.metric_fps,
            TEXT,
            1.,
            true,
        );
        self.text(message, rect(100., 131., 192., 22.), &self.caption, MUTED);
        for (action, area) in ACTIVE {
            let x = center(area).0;
            let primary = action == Action::ToggleTimer;
            let state = frame.control_state(action, false);
            let color = match (primary, state) {
                (true, ControlState::Highlighted) => TEXT,
                (true, _) => BLUE,
                (false, ControlState::Idle) => TRACK,
                (false, _) => RAIL,
            };
            self.dot(
                x,
                96.,
                if state == ControlState::Pressed {
                    20.
                } else {
                    22.
                },
                color,
                1.,
            );
            if primary {
                self.transport(Action::Toggle, (x, 96.), running, true)?;
            } else {
                self.fill(rect(x - 6., 90., 12., 12.), 2., TEXT, 1.);
            }
            self.text(
                if primary {
                    panel.toggle()
                } else {
                    tr("Encerrar")
                },
                rect(area.left, 124., 86., 21.),
                &self.caption,
                TEXT,
            );
        }
        Ok(())
    }
}
