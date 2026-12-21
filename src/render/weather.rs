use super::*;
use crate::i18n::tr;
use crate::weather::{Condition, Forecast};

fn sky_entry(prior: Option<Tab>, motion: bool, page: f32) -> f32 {
    if motion && prior.is_some_and(|tab| tab != Tab::Weather) {
        phase(page, 0.25, 1.)
    } else {
        1.
    }
}

impl Renderer {
    pub(super) fn sky(&self, x: f32, y: f32, s: f32, sky: Condition, ink: u32, tint: u32) {
        self.draw_sky((x, y), s, sky, ink, tint, None);
    }

    fn draw_sky(
        &self,
        (x, y): (f32, f32),
        s: f32,
        sky: Condition,
        ink: u32,
        tint: u32,
        entry: Option<f32>,
    ) {
        use Condition::*;
        // Only the large current condition receives the tab's entrance progress.
        let remaining = 1. - entry.unwrap_or(1.);
        let point = |u: f32, v: f32| (x + u * s, y + v * s);
        let stroke = |a, b| self.line(a, b, tint, 1., (1.35 * s).clamp(1.2, 3.));
        let sunny = matches!(sky, MostlyClear | PartlyCloudy);
        if sky == Unknown {
            stroke(point(-4., 0.), point(4., 0.));
            return;
        }
        if sky == Clear || sunny {
            let (cx, cy, r) = if sunny { (-3., -3., 3.) } else { (0., 0., 4.2) };
            let (sx, sy) = point(cx, cy);
            self.dot(sx, sy, r * s, tint, 1.);
            let turn = (remaining > 0.).then(|| (-10_f32.to_radians() * remaining).sin_cos());
            let d = std::f32::consts::FRAC_1_SQRT_2;
            for (dx, dy) in [
                (-1., 0.),
                (-d, -d),
                (0., -1.),
                (d, -d),
                (1., 0.),
                (d, d),
                (0., 1.),
                (-d, d),
            ] {
                if !sunny || (dx + dy <= 0. && dy <= 0.) {
                    let (dx, dy) = if let Some((sin, cos)) = turn {
                        (dx * cos - dy * sin, dx * sin + dy * cos)
                    } else {
                        (dx, dy)
                    };
                    let ray = |len| point(cx + dx * len, cy + dy * len);
                    stroke(ray(r + 1.4), ray(r * 2.));
                }
            }
            if !sunny {
                return;
            }
        }
        let (cx, cy, k) = if sunny {
            (1.7, 3.5, 0.85)
        } else if sky == Overcast {
            (0., 1., 1.)
        } else {
            (0., -2., 1.)
        };
        let cloud = |cx: f32, cy: f32, k: f32, color| {
            let at = |u, v| point(cx + u * k, cy + v * k);
            for (u, v, radius) in [(-4.5, 0.5, 3.5), (-0.6, -1., 5.), (5., 1., 3.)] {
                let (a, b) = at(u, v);
                self.dot(a, b, radius * k * s, color, 1.);
            }
            let (a, b) = at(-4.5, 0.);
            self.fill(rect(a, b, 9.5 * k * s, 4. * k * s), 0., color, 1.);
        };
        if sky == Overcast && entry.is_some() {
            let dx = (11.5 - 3. * remaining) / s;
            let dy = (10.5 - 3. * remaining) / s;
            cloud(cx - dx, cy - dy, 0.78, tint);
        }
        cloud(cx, cy, k, ink);
        match sky {
            Fog => {
                let offset = 1.5 * remaining / s;
                stroke(point(-6. - offset, 4.5), point(5. - offset, 4.5));
                stroke(point(-4. + offset, 7.5), point(7. + offset, 7.5));
            }
            Thunderstorm => {
                for (a, b) in [
                    ((1., 2.), (-2., 5.)),
                    ((-2., 5.), (1., 5.)),
                    ((1., 5.), (-2., 9.)),
                ] {
                    stroke(point(a.0, a.1), point(b.0, b.1));
                }
            }
            Rain | Drizzle | Showers | Snow => {
                for u in [-4., 0., 4.] {
                    let v = if u == 0. { 5. } else { 4. };
                    if matches!(sky, Snow | Drizzle) {
                        let (a, b) = point(u, v + 1. - 2.4 * remaining / s);
                        if sky == Snow && entry.is_some() {
                            for (dx, dy) in [(0., 3.3), (2.86, 1.65), (2.86, -1.65)] {
                                self.line((a - dx, b - dy), (a + dx, b + dy), tint, 1., 1.25);
                            }
                        } else {
                            self.dot(a, b, s, tint, 1.);
                        }
                    } else {
                        let v = v - 3.5 * remaining / s;
                        stroke(point(u, v), point(u - 1.4, v + 3.5));
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn city_choice(&self, frame: &Frame<'_>) {
        let empty = frame.weather.is_none();
        let state = frame.control_state(Action::Weather, false);
        let inset = f32::from(state == ControlState::Pressed);
        let (cx, y) = center(city_button(empty));
        let (x, ink) = if empty {
            let tone = match state {
                ControlState::Idle => BLUE,
                ControlState::Highlighted => TEXT,
                ControlState::Pressed => MUTED,
            };
            self.fill(
                rect(cx - 83. + inset, y - 18., 166. - inset * 2., 36.),
                18.,
                tone,
                1.,
            );
            self.text(
                tr("Escolher cidade"),
                rect(cx - 46., y - 15., 112., 30.),
                &self.card_label_center,
                DARK_INK,
            );
            (cx - 51., DARK_INK)
        } else {
            self.button(
                rect(cx - 43. + inset, y - 13., 86. - inset * 2., 26.),
                state,
            );
            self.text(
                tr("Cidade"),
                rect(cx - 14., y - 13., 50., 26.),
                &self.card_label_center,
                TEXT,
            );
            (cx - 24., TEXT)
        };
        self.arc((x, y - 2.), 4.5, 2.65, 6.78, ink, 1.);
        for sign in [-1., 1.] {
            self.line((x + sign * 4., y), (x, y + 6.8), ink, 1., 1.65);
        }
        self.dot(x, y - 2., 1.45, ink, 1.);
    }

    pub(super) fn weather_panel(&mut self, frame: &Frame<'_>, show: f32) {
        self.begin_group(show);
        self.weather_content(frame);
        self.end_group(show);
    }

    fn weather_content(&self, frame: &Frame<'_>) {
        let Some(watch) = frame.weather else {
            self.city_choice(frame);
            self.sky(143., 69., 1.55, Condition::PartlyCloudy, TEXT, BLUE);
            self.text(
                tr("Previsão de 3 dias"),
                rect(166., 51., 224., 36.),
                &self.media_title,
                TEXT,
            );
            self.text(
                tr("Copie o nome de uma cidade brasileira e cole na próxima tela."),
                rect(18., 87., 464., 21.),
                &self.caption,
                MUTED,
            );
            return;
        };
        if let Some(forecast) = watch.forecast() {
            let entry = sky_entry(frame.prior_tab, frame.badge_motion, frame.page_reveal);
            self.forecast(watch.city_name(), forecast, entry);
        } else {
            self.text(
                watch.city_name(),
                rect(20., 57., 460., 25.),
                &self.card_label_center,
                BLUE,
            );
            let (label, detail) = if watch.loading() {
                (tr("Consultando…"), tr("Buscando a previsão no Open-Meteo"))
            } else {
                (
                    tr("Previsão indisponível"),
                    tr("Confira a cidade e a conexão. A Ilha tentará novamente."),
                )
            };
            self.text(label, rect(20., 82., 460., 37.), &self.metric_value, TEXT);
            self.text(detail, rect(20., 122., 460., 24.), &self.caption, MUTED);
        }
    }

    fn forecast(&self, city: &str, forecast: &Forecast, entry: f32) {
        self.text(
            city,
            rect(16., 49., 176., 22.),
            &self.card_label_center,
            TEXT,
        );
        self.draw_sky(
            (59., 101.),
            2.6,
            forecast.condition,
            TEXT,
            BLUE,
            Some(entry),
        );
        let face = if forecast.temperature.len() > 5 {
            &self.metric_value
        } else {
            &self.metric_fps
        };
        self.text(&forecast.temperature, rect(84., 74., 107., 54.), face, TEXT);
        self.text(
            forecast.condition.label(),
            rect(16., 130., 176., 22.),
            &self.card_label_center,
            BLUE,
        );
        self.line((205., 57.), (205., 150.), EDGE, 0.6, 1.);
        self.text(
            tr("Previsão"),
            rect(223., 46., 125., 20.),
            &self.detail,
            MUTED,
        );
        for (x, label) in [(380., tr("Mín.")), (433., tr("Máx."))] {
            self.text(label, rect(x, 46., 47., 20.), &self.caption, MUTED);
        }
        let scale = forecast.scale();
        for (i, day) in forecast.days.iter().enumerate() {
            let y = 68. + i as f32 * 28.;
            self.cached_text(
                &day.date,
                rect(223., y, 47., 24.),
                &self.card_label,
                TEXT,
                1.,
                true,
            );
            self.sky(277., y + 12., 0.92, day.condition, TEXT, BLUE);
            self.text(
                day.condition.label(),
                rect(291., y, 90., 24.),
                &self.small,
                MUTED,
            );
            let [start, end] = day.range.map(|v| 390.25 + 79.5 * scale(v));
            self.fill(rect(389., y + 21., 82., 2.5), 1.25, TRACK, 1.);
            self.fill(
                rect(start - 1.25, y + 21., end - start + 2.5, 2.5),
                1.25,
                BLUE,
                1.,
            );
            if let (0, Some(value)) = (i, forecast.today_marker) {
                let x = 390.25 + 79.5 * scale(value);
                self.dot(x, y + 22.25, 3.35, SURFACE, 1.);
                self.dot(x, y + 22.25, 2.1, TEXT, 1.);
            }
            for (x, temp, ink) in [(380., &day.low, BLUE), (433., &day.high, TEXT)] {
                self.cached_text(
                    temp,
                    rect(x, y, 47., 24.),
                    &self.card_label_center,
                    ink,
                    1.,
                    true,
                );
            }
        }
        self.text(
            "Open-Meteo  ·  GeoNames",
            rect(270., 151., 201., 18.),
            &self.time_right,
            MUTED,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_sky_moves_only_on_entry_from_another_tab() {
        let from = Some(Tab::Timers);
        assert_eq!(sky_entry(from, true, 0.25), 0.);
        assert_eq!(sky_entry(from, true, 0.625), 0.5);
        assert_eq!(sky_entry(from, true, 1.), 1.);
        for page in [0., 0.3, 0.7, 1.] {
            assert_eq!(sky_entry(Some(Tab::Weather), true, page), 1.);
            assert_eq!(sky_entry(None, true, page), 1.);
            assert_eq!(sky_entry(from, false, page), 1.);
        }
    }

    #[test]
    fn weather_columns_fit_long_conditions_and_temperature_extremes() -> Result<()> {
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        let result = (|| {
            let renderer = Renderer::new(96)?;
            for (label, face, width) in [
                ("Previsão de 3 dias", &renderer.media_title, 224.),
                ("Escolher cidade", &renderer.card_label_center, 112.),
                ("Cidade", &renderer.card_label_center, 50.),
                ("Poucas nuvens", &renderer.small, 90.),
                ("-99°", &renderer.metric_fps, 107.),
                ("-100°", &renderer.metric_value, 107.),
                ("-100°", &renderer.card_label_center, 40.),
            ] {
                assert!(renderer.text_width(label, face) <= width, "{label}");
            }
            Ok(())
        })();
        unsafe { CoUninitialize() };
        result
    }
}
