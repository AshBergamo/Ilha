use super::*;
use crate::i18n::tr;
use crate::{
    activity::CodexState,
    app::codex_panel::{period, renewal, Panel},
    codex::Window,
};
use std::f32::consts::TAU;

// The companion repaints while working. Geometry changes only when a quota changes.
pub(super) struct QuotaArc {
    percent: u8,
    radius: f32,
    path: ID2D1PathGeometry,
}

impl Renderer {
    pub(super) fn mini_codex(&self, x: f32, y: f32, now: Instant, work: bool, motion: bool) {
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        let phase = if work && motion {
            now.saturating_duration_since(*START.get_or_init(|| now))
                .as_secs_f32()
                * TAU
                * 0.72
        } else {
            0.
        };
        let y = y - 1.1 * phase.sin();
        self.cloud(x, y, 0.89, None);
        self.prompt(x, y, 0.89, TEXT, 1., 0.2 + 0.8 * phase.cos().powi(2));
        if !work {
            self.dot(x + 8., y - 6., 3.2, DARK_INK, 1.);
            self.dot(x + 8., y - 6., 2.3, 0xffca86, 1.);
        }
    }

    pub(super) fn codex_icon(&self, x: f32, y: f32, ink: u32) {
        self.cloud(x, y, 0.72, Some(ink));
        for dy in [-2.65, 2.65] {
            self.round_line((x - 4.25, y + dy), (x - 2.15, y), DARK_INK, 1.55);
        }
        self.round_line((x + 0.4, y + 2.65), (x + 4.3, y + 2.65), DARK_INK, 1.55);
    }

    // Six overlapping lobes share a single gradient. No bitmap or per-frame geometry.
    fn cloud(&self, x: f32, y: f32, s: f32, solid: Option<u32>) {
        unsafe {
            let blue = &self.codex_blue;
            blue.SetOpacity(self.flow);
            blue.SetStartPoint(Vector2::new(x, y - 12. * s));
            blue.SetEndPoint(Vector2::new(x, y + 12. * s));
            for (u, v) in [
                (0., 0.),
                (-1.55, -5.85),
                (4.35, -4.35),
                (5.85, 1.55),
                (1.55, 5.85),
                (-4.35, 4.35),
                (-5.85, -1.55),
            ] {
                if let Some(ink) = solid {
                    self.dot(x + u * s, y + v * s, 6.1 * s, ink, 1.);
                } else {
                    self.target.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: Vector2::new(x + u * s, y + v * s),
                            radiusX: 6.1 * s,
                            radiusY: 6.1 * s,
                        },
                        blue,
                    );
                }
            }
        }
    }

    fn prompt(&self, x: f32, y: f32, s: f32, ink: u32, open: f32, cursor: f32) {
        let pen = (1.7 * s).max(1.55);
        let tip = (x - 3.55 * s, y + 0.1 * s);
        self.dot(tip.0, tip.1, pen * 0.5, ink, 1.);
        for sign in [-1., 1.] {
            let end = (x - 5.5 * s, tip.1 + sign * 3.35 * s * open);
            self.line(end, tip, ink, 1., pen);
            self.dot(end.0, end.1, pen * 0.5, ink, 1.);
        }
        self.fill(
            rect(
                x + 0.65 * s - pen * 0.5,
                y + 3.4 * s - pen * 0.5,
                4.95 * s + pen,
                pen,
            ),
            pen * 0.5,
            ink,
            cursor,
        );
    }

    fn companion(&self, panel: Panel, now: Instant, motion: bool) {
        use CodexState::*;
        let t = if motion && panel.moving(now) {
            panel.since.map_or(0., |start| {
                now.saturating_duration_since(start).as_secs_f32()
            })
        } else {
            0.
        };
        let ask = panel.warning();
        let asleep = panel.state == Disabled;
        let work = matches!(panel.state, Work(_));
        let phase = t * TAU;
        let bounce = |seconds: f32| {
            let p = (t / seconds).min(1.);
            (p * TAU * 0.5).sin().powi(2)
        };
        let lift = match panel.state {
            Work(_) => 2.6 * (phase * 0.72).sin(),
            Waiting => 2. * (phase * 0.52).sin(),
            Finished => 8. * bounce(0.64) + 2.8 * bounce(1.28),
            Idle => 3. * bounce(0.8),
            Disabled => 0.,
        };
        let (x, y) = (91., 91. - lift);
        let s = 3.25;
        self.cloud(x, y, s, asleep.then_some(0x536174));
        let glance = if work {
            3.5 * (phase * 0.61).sin()
        } else if ask {
            3.
        } else {
            0.
        };
        let (open, cursor) = match panel.state {
            Disabled => (0., 0.65),
            Work(_) => (1., 0.25 + 0.75 * (phase * 0.55).cos().powi(2)),
            Waiting => (1. + 0.14 * (phase * 0.52).sin(), 1.),
            Idle => (1. - 0.89 * (1. - ((t - 0.51) / 0.16).abs()).max(0.), 1.),
            Finished => (1., 1.),
        };
        self.prompt(
            x + glance,
            y - if ask { 3. } else { 0. },
            s,
            0xffffff,
            open,
            cursor,
        );
        if ask {
            self.dot(x + 37., y - 28., 10., 0xffcc8f, 1.);
            self.text(
                "?",
                rect(x + 27., y - 39., 20., 21.),
                &self.card_label_center,
                DARK_INK,
            );
        } else if panel.state == Finished {
            for (dx, dy, weight) in [(-45., -14., 1.), (42., -20., 0.8), (47., -5., 0.48)] {
                let r = (3.3 + 2. * phase.sin() * (1. - t / 2.).max(0.)) * weight;
                self.line(
                    (x + dx - r, y + dy),
                    (x + dx + r, y + dy),
                    0xaadaff,
                    1.,
                    1.8,
                );
                self.line(
                    (x + dx, y + dy - r),
                    (x + dx, y + dy + r),
                    0xaadaff,
                    1.,
                    1.8,
                );
            }
        }
    }

    fn remaining(&mut self, window: Window, slot: usize, pair: bool) {
        let (x, y, r, stroke, left) = if pair {
            (214., 76. + slot as f32 * 64., 25., 4., 255.)
        } else {
            (226., 106., 43., 5., 285.)
        };
        let pct = window.remaining;
        let tint = if pct <= 10 { 0xffcc8f } else { BLUE };
        self.ring((x, y), r, stroke, if pct == 100 { tint } else { TRACK }, 1.);
        if (1..100).contains(&pct) {
            let arc = &mut self.quota_arcs[slot];
            if arc
                .as_ref()
                .is_none_or(|a| a.percent != pct || a.radius != r)
            {
                let angle = TAU * pct as f32 / 100.;
                let build = || -> Result<QuotaArc> {
                    unsafe {
                        let path = self.factory.CreatePathGeometry()?;
                        let sink = path.Open()?;
                        sink.BeginFigure(Vector2::new(x, y - r), D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: Vector2::new(x + r * angle.sin(), y - r * angle.cos()),
                            size: D2D_SIZE_F {
                                width: r,
                                height: r,
                            },
                            rotationAngle: 0.,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: if pct > 50 {
                                D2D1_ARC_SIZE_LARGE
                            } else {
                                D2D1_ARC_SIZE_SMALL
                            },
                        });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        sink.Close()?;
                        Ok(QuotaArc {
                            percent: pct,
                            radius: r,
                            path,
                        })
                    }
                };
                *arc = build().ok();
            }
            if let Some(arc) = &self.quota_arcs[slot] {
                unsafe {
                    self.target
                        .DrawGeometry(&arc.path, self.paint(tint, 1.), stroke, None);
                }
            }
        }
        self.cached_text(
            &format!("{pct}%"),
            rect(x - r, y - 20., 2. * r, 40.),
            if pair {
                &self.card_label_center
            } else {
                &self.metric_value
            },
            if pct <= 10 { tint } else { TEXT },
            1.,
            true,
        );
        let label = match window.minutes {
            10080 => tr("Saldo semanal").into(),
            1440 => tr("Saldo diário").into(),
            0 => tr("Saldo de uso").into(),
            n => tr_format!("Saldo · {}", period(n)),
        };
        self.text(
            &label,
            rect(left, y - 24., 484. - left, 25.),
            if pair { &self.title } else { &self.media_title },
            TEXT,
        );
        self.text(
            &renewal(window),
            rect(left, y + 3., 484. - left, 19.),
            &self.small,
            MUTED,
        );
    }

    pub(super) fn codex_header(&self, frame: &Frame<'_>) {
        let panel = frame.codex;
        let button = frame.control_state(Action::RefreshCodex, false);
        let (cx, cy) = center(SETTINGS_BUTTON);
        self.button(rect(cx - 43., cy - 13., 86., 26.), button);
        if panel.loading {
            self.text(
                tr("Buscando…"),
                rect(cx - 41., cy - 12., 82., 24.),
                &self.caption,
                MUTED,
            );
        } else {
            let x = cx - 31.;
            self.arc((x, cy), 5., -0.80, 4.70, TEXT, 1.);
            self.line((x, cy - 8.), (x + 3., cy - 5.), TEXT, 1., 1.5);
            self.line((x + 3., cy - 5.), (x, cy - 2.), TEXT, 1., 1.5);
            self.text(
                tr("Atualizar"),
                rect(cx - 22., cy - 12., 61., 24.),
                &self.card_label_center,
                TEXT,
            );
        }
    }

    pub(super) fn codex_panel(&mut self, frame: &Frame<'_>, show: f32) {
        let panel = frame.codex;
        self.begin_group(show);
        self.companion(panel, frame.now, frame.badge_motion);
        let status = match panel.state {
            CodexState::Work(s) => format!(
                "{}  {}",
                panel.status(),
                elapsed_label(Duration::from_secs(s))
            ),
            _ => panel.status().into(),
        };
        let warning = panel.warning();
        self.text(
            &status,
            rect(9., 137., 164., 23.),
            &self.card_label_center,
            if warning { 0xffcc8f } else { TEXT },
        );
        let data = panel.limits.unwrap_or_default();
        match (data.primary, data.secondary) {
            (Some(a), Some(b)) => {
                self.remaining(a, 0, true);
                self.remaining(b, 1, true);
            }
            (Some(one), None) | (None, Some(one)) => self.remaining(one, 0, false),
            _ => {
                let (heading, hint) = if panel.absent {
                    (
                        tr("Codex não detectado"),
                        tr("Veja Ajustes › Integrações para instalar."),
                    )
                } else if panel.loading {
                    (tr("Limites de uso"), tr("Consultando sua conta do Codex…"))
                } else {
                    (
                        tr("Limites indisponíveis"),
                        tr("Confira o login no Codex e clique em Atualizar."),
                    )
                };
                self.text(heading, rect(184., 75., 293., 32.), &self.media_title, TEXT);
                self.text(hint, rect(184., 109., 293., 24.), &self.small, MUTED);
            }
        }
        self.end_group(show);
    }
}
