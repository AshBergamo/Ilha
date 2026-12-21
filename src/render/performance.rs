use super::*;
use crate::i18n::tr;
use crate::performance::{mb, Memory, Snapshot};
use std::f32::consts::PI;

const RAM_LEFT: f32 = 20.;
const VRAM_LEFT: f32 = 266.;

const COLUMNS: [(&str, u32); 5] = [
    ("CPU", TEXT),
    ("RAM", TEXT),
    ("FPS", BLUE),
    ("GPU", TEXT),
    ("VRAM", TEXT),
];

fn percent(v: Option<f32>) -> String {
    v.map_or_else(|| "—".into(), |n| format!("{n:.0}"))
}

fn memory_text(v: Option<Memory>) -> String {
    v.map_or_else(|| "—".into(), |m| mb(m.used))
}

fn labels(snapshot: &Snapshot, now: Instant) -> [(String, &'static str); 5] {
    let unit = |valid: bool, unit| if valid { unit } else { "" };
    let cpu = snapshot.cpu.value(now);
    let ram = snapshot.ram.value(now);
    let gpu = snapshot.gpu.value(now);
    let vram = snapshot.vram.value(now);
    [
        (percent(cpu), unit(cpu.is_some(), "%")),
        (memory_text(ram), unit(ram.is_some(), " MB")),
        (percent(snapshot.fps.value(now)), ""),
        (percent(gpu), unit(gpu.is_some(), "%")),
        (memory_text(vram), unit(vram.is_some(), " MB")),
    ]
}

impl Renderer {
    fn charts_toggle(&self, frame: &Frame<'_>, active: bool) {
        let hover = frame.hover == Some(Action::Charts);
        let ink = if active { BLUE } else { TEXT };
        self.fill(
            rect(20., 9., 83., 26.),
            13.,
            if hover { CONTROL_HOVER } else { CONTROL },
            1.,
        );
        for (x, y) in [(32., 25.), (36., 20.), (40., 23.), (44., 17.)] {
            self.line((x, y), (x, 27.), ink, 1., 2.);
        }
        self.text(
            if active { tr("Voltar") } else { "60 s" },
            rect(54., 9., 45., 26.),
            &self.card_label,
            ink,
        );
    }

    fn charts(&mut self, metrics: &Display, now: Instant, height: f32) {
        use crate::performance::{HISTORY_SECS, SERIES};
        let values = metrics.snapshot.values(now);
        for (index, label) in SERIES.into_iter().enumerate() {
            let x = if index % 2 == 0 { 22. } else { 262. };
            let y = 43. + (index / 2) as f32 * 45.;
            let ink = if index % 2 == 0 { BAR_FILL } else { BLUE };
            let unit = ["%", "%", "%", "", "°", "°"][index];
            let current = values[index].map_or_else(|| "—".into(), |n| format!("{n:.0}{unit}"));
            self.text(label, rect(x, y, 86., 16.), &self.detail, MUTED);
            self.text(&current, rect(x + 120., y, 96., 16.), &self.time_right, ink);
            let bottom = y + 37.;
            self.line((x, bottom), (x + 216., bottom), EDGE, 0.44, 1.);
            let limit = if index == 3 {
                let max = metrics
                    .history
                    .iter()
                    .filter_map(|(_, v)| v[index])
                    .fold(60f32, f32::max);
                (max / 30.).ceil() * 30.
            } else if index >= 4 {
                120.
            } else {
                100.
            };
            let mut prev = None;
            for (at, v) in &metrics.history {
                let age = now.saturating_duration_since(*at).as_secs_f32();
                if age > HISTORY_SECS as f32 {
                    continue;
                }
                let Some(n) = v[index] else {
                    if let Some((_, (px, py))) = prev.take() {
                        self.dot(px, py, 1.5, ink, 0.7);
                    }
                    continue;
                };
                let p = (
                    x + 216. - age * 3.6,
                    bottom - 19. * (n / limit).clamp(0., 1.),
                );
                if let Some((old, point)) = prev {
                    if *at > old && at.duration_since(old) < Duration::from_secs(2) {
                        self.line(point, p, ink, 0.95, 1.45);
                    } else {
                        self.dot(point.0, point.1, 1.5, ink, 0.7);
                    }
                }
                prev = Some((*at, p));
            }
            if let Some((_, p)) = prev {
                self.dot(p.0, p.1, 1.9, ink, 1.);
            }
        }
        self.flow *= phase(height, 195., 202.);
        self.text(
            metrics
                .game_line
                .as_deref()
                .unwrap_or(tr("Últimos 60 s   ·   Lacunas indicam ausência de leitura")),
            rect(18., 180., 464., 14.),
            &self.caption,
            MUTED,
        );
    }

    fn metric_text(&self, value: &str, box_: D2D_RECT_F, font: &IDWriteTextFormat, ink: u32) {
        self.cached_text(value, box_, font, ink, 1., true);
    }

    pub(super) fn pulse_icon(&self, x: f32, y: f32, ink: u32) {
        let points = [
            (-9.0, 0.0),
            (-5.0, 0.0),
            (-2.0, -5.0),
            (1.0, 6.0),
            (4.0, -2.0),
            (6.0, 0.0),
            (9.0, 0.0),
        ];
        for pair in points.windows(2) {
            self.line(
                (x + pair[0].0, y + pair[0].1),
                (x + pair[1].0, y + pair[1].1),
                ink,
                1.0,
                1.6,
            );
        }
    }

    fn pin(&self, frame: &Frame<'_>, metrics: &Display) {
        let t = metrics.pin_progress(frame.now);
        let state = frame.control_state(Action::PinPerformance, false);
        let inset = if state == ControlState::Pressed {
            1.5
        } else {
            0.0
        };
        let fill = match state {
            ControlState::Idle => CONTROL,
            _ => CONTROL_HOVER,
        };
        let ink = if t > 0.43 { DARK_INK } else { TEXT };
        self.fill(
            rect(
                399.0 + inset,
                9.0 + inset * 0.5,
                78.0 - inset * 2.0,
                26.0 - inset,
            ),
            13.0,
            tint_between(fill, self.accent, t),
            1.0,
        );
        let angle = (1.0 - t) * 35.0_f32.to_radians();
        let (sin, cos) = angle.sin_cos();
        let point = |(x, y): (f32, f32)| (415.0 + x * cos - y * sin, 22.0 + x * sin + y * cos);
        for (a, b, w) in [
            ((-3.6, -6.0), (3.6, -6.0), 1.7),
            ((-2.0, -6.0), (-2.0, -1.5), 1.7),
            ((2.0, -6.0), (2.0, -1.5), 1.7),
            ((-4.5, 0.0), (4.5, 0.0), 1.7),
            ((0.0, 0.0), (0.0, 6.0), 1.5),
        ] {
            self.line(point(a), point(b), ink, 1.0, w);
        }
        self.line(point((0.0, -5.3)), point((0.0, -0.5)), ink, t, 4.8);
        self.text(
            if metrics.pinned {
                tr("Fixado")
            } else {
                tr("Fixar")
            },
            rect(427.0, 9.0, 43.0, 26.0),
            &self.card_label,
            ink,
        );
    }

    fn gauge(&self, x: f32, level: Option<f32>, accent: u32) {
        let y = 108.0;
        let r = 55.0;
        let start = PI * 0.90;
        let length = PI * 1.2;
        for tick in 0..=8 {
            let angle = start + length * tick as f32 / 8.;
            let p = |r: f32| (x + angle.cos() * r, y + angle.sin() * r);
            self.line(
                p(if tick % 2 == 0 { 43. } else { 45. }),
                p(47.),
                accent,
                0.52,
                1.4,
            );
        }
        for (amount, tint) in [(1.0, TRACK), (level.unwrap_or(0.0), accent)] {
            if amount <= 0.0 {
                continue;
            }
            let point = |t: f32| {
                let theta = start + length * t * amount;
                (x + theta.cos() * r, y + theta.sin() * r)
            };
            let a = point(0.0);
            let b = point(1.0);
            let draw = (|| -> Result<()> {
                unsafe {
                    let path = self.factory.CreatePathGeometry()?;
                    let sink = path.Open()?;
                    sink.BeginFigure(Vector2::new(a.0, a.1), D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: Vector2::new(b.0, b.1),
                        size: D2D_SIZE_F {
                            width: r,
                            height: r,
                        },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: if length * amount > PI {
                            D2D1_ARC_SIZE_LARGE
                        } else {
                            D2D1_ARC_SIZE_SMALL
                        },
                    });
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    sink.Close()?;
                    self.target
                        .DrawGeometry(&path, self.paint(tint, 1.0), 8.0, None);
                }
                Ok(())
            })();
            if draw.is_err() {
                continue;
            }
            self.dot(a.0, a.1, 4.0, tint, 1.0);
            self.dot(b.0, b.1, 4.0, tint, 1.0);
        }
    }

    fn memory_track(&self, x: f32, level: Option<f32>, accent: u32) -> Result<()> {
        let area = rect(x, 169.0, 214.0, 9.0);
        self.fill(area, 4.5, TRACK, 1.0);
        if let Some(level) = level.filter(|n| *n > 0.0) {
            let width = 214.0 * level;
            let geometry: ID2D1Geometry = unsafe {
                self.factory
                    .CreateRoundedRectangleGeometry(&rounded(area, 4.5))?
                    .into()
            };
            self.with_mask(area, &geometry, || {
                self.fill(rect(x, 169.0, width, 9.0), 0.0, accent, 1.0);
                self.fill(rect(x, 174.0, width, 4.0), 0.0, SURFACE, 0.08);
            });
        }
        for i in 1..10 {
            let mark = x + 21.4 * i as f32;
            self.line((mark, 169.0), (mark, 178.0), SURFACE, 0.60, 0.7);
        }
        Ok(())
    }

    fn trend(&self, snapshot: &Snapshot, now: Instant) {
        if snapshot.fps.value(now).is_none() || snapshot.trend.len() < 2 {
            return;
        }
        let (min, max) = snapshot
            .trend
            .iter()
            .fold((f32::MAX, 0.0_f32), |(min, max), (_, n)| {
                (min.min(*n), max.max(*n))
            });
        let last = snapshot.trend.back().unwrap().0;
        let points = snapshot.trend.iter().map(|(at, n)| {
            let age = last.saturating_duration_since(*at).as_secs_f32().min(10.0);
            (
                300.0 - age * 10.0,
                142.0 - 16.0 * (n - min) / (max - min).max(4.0),
            )
        });
        let mut prev = None;
        for point in points {
            if let Some(p) = prev {
                self.line(p, point, BLUE, 0.83, 1.3);
            }
            self.line(point, (point.0, 144.0), BLUE, 0.09, 2.5);
            prev = Some(point);
        }
        if let Some((x, y)) = prev {
            self.dot(x, y, 2.0, BLUE, 1.0);
        }
    }

    pub(super) fn performance_header(&self, frame: &Frame<'_>) {
        if let Some(metrics) = frame.metrics {
            self.pin(frame, metrics);
            if !(frame.hint && matches!(frame.hover, Some(Action::Select(_)))) {
                self.charts_toggle(frame, metrics.charts);
            }
        }
    }

    pub(super) fn performance_panel(&mut self, frame: &Frame<'_>, show: f32) -> Result<()> {
        let Some(metrics) = frame.metrics else {
            return Ok(());
        };
        let [cpu, gpu, ram, vram] = metrics.levels(frame.now);
        self.flow = show;
        if metrics.charts {
            self.charts(metrics, frame.now, frame.size.1);
            return Ok(());
        }
        for (x, t) in [100., 400.]
            .into_iter()
            .zip(metrics.snapshot.temperatures_at(frame.now))
        {
            self.text(
                &t.map_or_else(|| "— °C".into(), |t| format!("{t} °C")),
                rect(x - 35., 124., 70., 16.),
                &self.caption,
                MUTED,
            );
        }
        self.gauge(100.0, cpu, BAR_FILL);
        self.gauge(400.0, gpu, BLUE);
        let header_flow = self.flow;
        self.flow *= phase(frame.size.1, 177.0, 194.0);
        self.memory_track(RAM_LEFT, ram, BAR_FILL)?;
        self.memory_track(VRAM_LEFT, vram, BLUE)?;
        self.flow = header_flow;
        self.trend(&metrics.snapshot, frame.now);
        let info = match frame.hover {
            Some(Action::MetricInfo(index)) => Some(metrics.snapshot.tooltip(index, frame.now)),
            Some(Action::PinPerformance) => Some(if metrics.pinned {
                tr("Ocultar as métricas quando a Ilha estiver recolhida").into()
            } else {
                tr("Manter as métricas escolhidas na cápsula").into()
            }),
            _ if metrics.game_line.is_some() => metrics.game_line.clone(),
            _ if metrics.snapshot.fps.value(frame.now).is_none() => {
                Some(metrics.snapshot.fps.detail(frame.now).into())
            }
            _ => None,
        };
        if let Some(info) = info {
            self.flow *= phase(frame.size.1, 195.0, 202.0);
            self.text(&info, rect(18.0, 180.0, 464.0, 14.0), &self.caption, MUTED);
        }
        self.flow = header_flow;
        self.metric_labels(frame, metrics, true, 500.0);
        Ok(())
    }

    pub(super) fn metric_labels(
        &mut self,
        frame: &Frame<'_>,
        metrics: &Display,
        open: bool,
        width: f32,
    ) {
        let values = labels(&metrics.snapshot, frame.now);
        let temps = metrics.snapshot.temperatures_at(frame.now);
        let activity = frame.badge.filter(|_| !open);
        let prefs = frame.capsule;
        let left = (width - prefs.size().0) * 0.5;
        let count = prefs.visible.iter().filter(|v| **v).count().max(1);
        let mut edge = left + if activity.is_some() { 10. } else { 18. };
        // Four equal cells otherwise have less room than the five-cell layout with a narrow FPS slot.
        let shift = if count < 5 { 9. } else { 0. };
        let space = prefs.size().0
            - if activity.is_some() {
                150. - shift
            } else {
                36.
            };
        if let Some(badge) = activity {
            let x = left + prefs.size().0 - 81. + shift;
            self.line((x - 59., 11.), (x - 59., 38.), EDGE, 0.58, 1.);
            let mut previous = Matrix3x2::identity();
            unsafe {
                self.target.GetTransform(&mut previous);
                let mut shift = previous;
                shift.M32 += 8.;
                self.target.SetTransform(&shift);
                self.badge(badge, x, frame);
                self.target.SetTransform(&previous);
            }
        }
        let mut first = true;
        for i in prefs.order {
            if !open && !prefs.visible[i] {
                continue;
            }
            let (label, ink) = COLUMNS[i];
            let (value, unit) = &values[i];
            let slot = if activity.is_some() && count == 5 {
                if i == 2 {
                    38.
                } else {
                    67.
                }
            } else {
                space / count as f32
            };
            let half = slot * 0.5;
            let compact_x = edge + half;
            edge += slot;
            let (label_x, label_y) = if open {
                (
                    [100.0, RAM_LEFT, 250.0, 400.0, VRAM_LEFT][i],
                    [117.0, 155.0, 112.0, 117.0, 155.0][i],
                )
            } else {
                if !first {
                    self.line(
                        (compact_x - half, 14.),
                        (compact_x - half, 35.),
                        EDGE,
                        0.35,
                        1.0,
                    );
                }
                first = false;
                (compact_x, 14.0)
            };
            if open && matches!(i, 1 | 4) {
                self.text(
                    label,
                    rect(label_x, label_y - 8., 50., 16.),
                    &self.detail,
                    MUTED,
                );
            } else if !open && prefs.temps && matches!(i, 0 | 3) {
                let temp = temps[usize::from(i == 3)];
                self.metric_text(
                    &temp.map_or_else(|| format!("{label} —"), |t| format!("{label} {t}°C")),
                    rect(label_x - half + 1., label_y - 8., 2. * half - 2., 16.),
                    &self.caption,
                    MUTED,
                );
            } else {
                self.text(
                    label,
                    rect(label_x - 25., label_y - 8., 50., 16.),
                    &self.caption,
                    if i == 2 { BLUE } else { MUTED },
                );
            }
            // Lay out the number and its unit together, including thousands separators.
            if !open || matches!(i, 1 | 4) {
                let text = if !open && matches!(i, 1 | 4) && value.len() >= 7 {
                    let source = if i == 1 {
                        metrics.snapshot.ram
                    } else {
                        metrics.snapshot.vram
                    };
                    source.value(frame.now).map_or_else(
                        || "—".into(),
                        |m| {
                            let gb = m.used as f64 / 1e9;
                            if gb >= 999.95 {
                                format!("{gb:.0} GB")
                            } else {
                                format!("{gb:.1} GB")
                                    .replace('.', if crate::i18n::english() { "." } else { "," })
                            }
                        },
                    )
                } else {
                    format!("{value}{unit}")
                };
                if open {
                    let right = label_x + 214.0;
                    self.text(
                        &text,
                        rect(right - 120.0, 143.0, 120.0, 24.0),
                        &self.time_right,
                        ink,
                    );
                } else {
                    self.metric_text(
                        &text,
                        rect(compact_x - half + 1., 22.0, 2. * half - 2., 21.0),
                        if activity.is_some() && matches!(i, 1 | 4) {
                            &self.caption
                        } else {
                            &self.card_label_center
                        },
                        ink,
                    );
                }
                continue;
            }
            let (x, y, font) = match i {
                0 => (100.0, 93.0, &self.metric_value),
                2 => (250.0, 84.0, &self.metric_fps),
                _ => (400.0, 93.0, &self.metric_value),
            };
            self.metric_text(value, rect(x - 57.0, y - 27.0, 114.0, 54.0), font, TEXT);
            if !unit.is_empty() {
                self.text(
                    unit,
                    rect(x + 29.0, y - 7.0, 16.0, 16.0),
                    &self.caption,
                    ink,
                );
            }
        }
    }
}
