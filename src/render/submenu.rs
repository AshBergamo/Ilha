use super::*;
use crate::i18n::tr;
use crate::submenu::{self, DeviceIcon, Hit, Menu, Target};
use std::collections::HashMap;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};

#[derive(Default)]
pub(super) struct Icons {
    sessions: HashMap<(String, String), (HICON, Option<ID2D1Bitmap>)>,
    onyx: OnceCell<Option<ID2D1Bitmap>>,
}

fn icon_bitmap(
    factory: &mut Option<IWICImagingFactory>,
    target: &ID2D1RenderTarget,
    icon: HICON,
) -> Option<ID2D1Bitmap> {
    unsafe {
        if factory.is_none() {
            *factory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok();
        }
        let factory = factory.as_ref()?;
        let source = factory.CreateBitmapFromHICON(icon).ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &source,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        target.CreateBitmapFromWicBitmap(&converter, None).ok()
    }
}

fn row_widths(kind: Action, target: &Target) -> (f32, f32) {
    match (kind, target) {
        (_, Target::Battery(..)) => (264., 264.),
        (Action::Settings | Action::Options | Action::Updates | Action::Support, _) => (170., 200.),
        (Action::Integrations, _) => (159., 207.),
        (_, Target::Session(_)) => (205., 205.),
        (_, Target::AlertApps | Target::Page(_) | Target::Recent(..) | Target::Choice(_)) => {
            (335., 335.)
        }
        _ => (373., 373.),
    }
}

impl Icons {
    pub(super) fn clear(&mut self) {
        self.sessions.clear();
    }

    fn prepare(&mut self, menu: &Menu, target: &ID2D1RenderTarget) {
        let sessions = menu.rows.iter().filter_map(|row| {
            if let Target::Session(id) = &row.target {
                Some((id, row.icon))
            } else {
                None
            }
        });
        self.sessions.retain(|key, (icon, _)| {
            sessions
                .clone()
                .any(|(id, current)| id == key && current == *icon)
        });
        let mut factory = None;
        for (id, icon) in sessions.filter(|(_, icon)| !icon.is_invalid()) {
            self.sessions
                .entry(id.clone())
                .or_insert_with(|| (icon, icon_bitmap(&mut factory, target, icon)));
        }
    }
}

impl Renderer {
    pub(super) fn composite_submenu(
        &mut self,
        frame: &Frame<'_>,
        menu: &Menu,
        progress: f32,
        shell: f32,
        panel_w: f32,
    ) -> Result<()> {
        unsafe {
            let bounds = rect(0.0, 0.0, frame.size.0, frame.size.1);
            let mut shift = Matrix3x2::identity();
            let previous_opacity = 1.0 - phase(progress, 0.0, 0.48);
            if previous_opacity > 0.0 {
                self.target.PushLayer(
                    &D2D1_LAYER_PARAMETERS {
                        contentBounds: bounds,
                        maskTransform: Matrix3x2::identity(),
                        opacity: previous_opacity,
                        ..Default::default()
                    },
                    None,
                );
                // Main-tab contents own their transforms, so this layer owns its fade.
                let result = self.contents(frame, shell, panel_w);
                self.target.PopLayer();
                result?;
            }
            let menu_opacity = phase(progress, 0.24, 1.0);
            if menu_opacity <= 0.0 {
                return Ok(());
            }
            self.flow = 1.0;
            self.target.SetTransform(&Matrix3x2::identity());
            self.target.PushLayer(
                &D2D1_LAYER_PARAMETERS {
                    contentBounds: bounds,
                    maskTransform: Matrix3x2::identity(),
                    opacity: menu_opacity,
                    ..Default::default()
                },
                None,
            );
            shift.M31 = (frame.size.0 - PANEL.0) * 0.5 + 10.0 * (1.0 - progress);
            self.target.SetTransform(&shift);
            let result = self.submenu(menu);
            self.target.SetTransform(&Matrix3x2::identity());
            self.target.PopLayer();
            result
        }
    }

    fn menu_state(menu: &Menu, hit: Hit) -> ControlState {
        if menu.pressed == Some(hit) {
            ControlState::Pressed
        } else if menu.hover == Some(hit) {
            ControlState::Highlighted
        } else {
            ControlState::Idle
        }
    }

    fn menu_background(&self, area: D2D_RECT_F, state: ControlState, selected: bool) {
        let (ink, opacity) = match (selected, state) {
            (false, ControlState::Idle) => return,
            (false, ControlState::Highlighted) => (CONTROL_HOVER, 0.65),
            (false, ControlState::Pressed) => (CONTROL_PRESS, 1.),
            (true, ControlState::Idle) => (BLUE, 0.12),
            (true, ControlState::Highlighted) => (BLUE, 0.19),
            (true, ControlState::Pressed) => (BLUE, 0.27),
        };
        self.fill(
            area,
            ((area.bottom - area.top) * 0.32).min(11.),
            ink,
            opacity,
        );
    }

    fn menu_rule(&self, left: f32, right: f32, y: f32, opacity: f32) {
        let y = ((y * self.scale).floor() + 0.5) / self.scale;
        self.line((left, y), (right, y), EDGE, opacity, 1. / self.scale);
    }

    fn menu_chevron(&self, x: f32, y: f32, direction: f32, ink: u32) {
        for dy in [-5.0, 5.0] {
            self.line(
                (x - 3.0 * direction, y + dy),
                (x + 3.0 * direction, y),
                ink,
                1.0,
                1.6,
            );
        }
    }

    fn swatch(&self, x: f32, y: f32, radius: f32, tint: u32) {
        // The palette must show the original blue even when another accent is selected.
        unsafe {
            self.ink.SetColor(&color(tint, self.flow));
            self.target.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2::new(x, y),
                    radiusX: radius,
                    radiusY: radius,
                },
                &self.ink,
            );
        }
    }

    fn palette_choice(&self, menu: &Menu, i: usize, cell: submenu::RowBounds) {
        let row = &menu.rows[i];
        let Target::Choice(id @ 120..=125) = row.target else {
            return;
        };
        let tint = ACCENTS[(id - 120) as usize];
        let state = Self::menu_state(menu, Hit::Row(i));
        let x = cell.x + cell.w * 0.5;
        let y = cell.y + 31.;
        let radius = match state {
            ControlState::Idle => 20.,
            ControlState::Highlighted => 22.,
            ControlState::Pressed => 18.,
        };
        if row.highlighted {
            self.swatch(x, y, radius + 5., tint);
            self.dot(x, y, radius + 3., SURFACE, 1.);
        } else if state != ControlState::Idle {
            self.dot(x, y, radius + 4., CONTROL_HOVER, 1.);
        }
        self.swatch(x, y, radius, tint);
        if row.highlighted {
            self.check_mark(x, y, DARK_INK, 1.);
        }
        self.text(
            &row.label,
            rect(cell.x, cell.y + 58., cell.w, 21.),
            &self.card_label_center,
            if row.highlighted || state != ControlState::Idle {
                TEXT
            } else {
                MUTED
            },
        );
    }

    fn submenu(&mut self, menu: &Menu) -> Result<()> {
        use submenu::{FOOT, LEFT, LIST_TOP, RIGHT};
        self.menu_icons.prepare(menu, &self.target);
        for (hit, x) in [(Hit::Back, 39.), (Hit::Close, 461.)] {
            let (r, ink) = match Self::menu_state(menu, hit) {
                ControlState::Idle => (15., CONTROL),
                ControlState::Highlighted => (16., CONTROL_HOVER),
                ControlState::Pressed => (14., CONTROL_PRESS),
            };
            self.dot(x, 26., r, ink, 1.);
        }
        self.line((42.0, 20.0), (35.0, 26.0), TEXT, 1.0, 1.6);
        self.line((35.0, 26.0), (42.0, 32.0), TEXT, 1.0, 1.6);
        let detail = match menu.hover {
            _ if menu.timer_picker() || menu.kind == Action::Palette => None,
            Some(Hit::Detail(i) | Hit::Row(i)) => menu.rows.get(i).and_then(|row| {
                let (label, detail) = row_widths(menu.kind, &row.target);
                let long_label = self.text_width(&row.label, &self.title) > label;
                let long_detail = row.compact_detail.is_some()
                    || !row.detail.is_empty() && self.text_width(&row.detail, &self.small) > detail;
                if !long_label && !long_detail {
                    None
                } else if !row.detail.is_empty()
                    && (matches!(row.target, Target::Session(_)) || (long_label && long_detail))
                {
                    Some(format!("{} · {}", row.label, row.detail))
                } else if long_detail {
                    Some(row.detail.clone())
                } else {
                    Some(row.label.clone())
                }
            }),
            _ => None,
        };
        if let Some(name) = detail {
            self.wrapped_name(&name, rect(66.0, 2.0, 368.0, 46.0));
        } else {
            self.text(
                menu.title(),
                rect(72.0, 9.0, 355.0, 34.0),
                &self.media_title,
                TEXT,
            );
        }
        self.line((456.0, 21.0), (466.0, 31.0), TEXT, 1.0, 1.6);
        self.line((466.0, 21.0), (456.0, 31.0), TEXT, 1.0, 1.6);
        self.menu_rule(LEFT, RIGHT, 49., 0.55);
        let bottom = menu.height() - FOOT;
        unsafe {
            self.target.PushAxisAlignedClip(
                &rect(LEFT, LIST_TOP, RIGHT - LEFT, bottom - LIST_TOP),
                D2D1_ANTIALIAS_MODE_ALIASED,
            );
        }
        let result = self.submenu_rows(menu, bottom);
        unsafe { self.target.PopAxisAlignedClip() };
        result?;
        let max = menu.max_scroll();
        if max > 0.0 {
            let height = bottom - LIST_TOP;
            let thumb = (height * (height / (height + max))).max(14.0);
            self.fill(rect(RIGHT - 6.0, LIST_TOP, 3.0, height), 1.0, MUTED, 0.18);
            self.fill(
                rect(
                    RIGHT - 6.0,
                    LIST_TOP + menu.scroll / max * (height - thumb),
                    3.0,
                    thumb,
                ),
                1.0,
                BLUE,
                if menu.hover == Some(Hit::Scrollbar) {
                    1.0
                } else {
                    0.69
                },
            );
        }
        self.menu_footer(menu);
        Ok(())
    }

    fn menu_footer(&self, menu: &Menu) {
        use submenu::{LEFT, RIGHT};
        let top = menu.height() - 42.;
        let (x, y) = (455., top + 15.5);
        let state = Self::menu_state(menu, Hit::Settings);
        let clear = menu.kind == Action::Activities
            || menu.kind == Action::AlertHistory && menu.rows.len() > 1;
        let restore = matches!(menu.kind, Action::TabOrder | Action::MetricOrder);
        let ink = if state == ControlState::Idle && (clear || restore) {
            MUTED
        } else {
            BLUE
        };
        self.menu_rule(LEFT, RIGHT, top - 7., 0.5);
        self.menu_background(rect(LEFT, top, RIGHT - LEFT, 31.), state, false);
        self.text(
            menu.settings(),
            rect(LEFT + 13., top, 382., 31.),
            &self.card_label,
            ink,
        );
        match menu.kind {
            Action::AlertApps => {
                for (dy, span) in [(-4., 7.), (0., 4.5), (4., 2.)] {
                    self.line(
                        (x - span, y + dy),
                        (x + span, y + dy),
                        if menu.filter_apps { BLUE } else { MUTED },
                        1.,
                        1.6,
                    );
                }
            }
            Action::Alerts => self.bell_icon(x, y, ink),
            Action::Settings => self.menu_chevron(x, y, 1., ink),
            Action::RenameBattery => self.check_mark(x, y, ink, 1.),
            Action::Calendar => {
                self.arc((x, y), 6., 0., std::f32::consts::PI, ink, 1.);
                self.arc(
                    (x, y),
                    6.,
                    std::f32::consts::PI,
                    std::f32::consts::TAU,
                    ink,
                    1.,
                );
                self.dot(x, y, 2.3, ink, 1.);
            }
            Action::Bluetooth | Action::Wifi | Action::Input | Action::Output | Action::Mixer => {
                for (a, b) in [
                    ((x - 4., y + 4.), (x + 4., y - 4.)),
                    ((x - 2., y - 4.), (x + 4., y - 4.)),
                    ((x + 4., y - 4.), (x + 4., y + 2.)),
                ] {
                    self.line(a, b, ink, 1., 1.5);
                }
            }
            _ if clear => {
                self.line((x - 7., y - 4.), (x + 7., y - 4.), ink, 1., 1.5);
                self.line((x - 3., y - 6.5), (x + 3., y - 6.5), ink, 1., 1.5);
                self.line((x - 4., y + 6.), (x + 4., y + 6.), ink, 1., 1.5);
                for d in [-1., 1.] {
                    self.line((x + d * 5., y - 3.), (x + d * 4., y + 6.5), ink, 1., 1.5);
                }
            }
            _ if restore => {
                self.arc((x, y), 6., -2.7, 2.3, ink, 1.);
                self.line((x - 6., y - 7.), (x - 6., y - 2.), ink, 1., 1.5);
                self.line((x - 6., y - 2.), (x - 1., y - 2.), ink, 1., 1.5);
            }
            _ => self.menu_chevron(x, y, -1., ink),
        }
    }

    fn timer_picker(&self, menu: &Menu) -> Result<()> {
        if menu.rows.len() != submenu::TIMER_BUTTONS.len() {
            return Ok(());
        }
        let start = &menu.rows[0];
        self.cached_text(
            &start.label,
            rect(160., 72., 180., 50.),
            &self.metric_fps,
            TEXT,
            1.,
            true,
        );
        self.text(
            "min",
            rect(160., 118., 180., 21.),
            &self.card_label_center,
            BLUE,
        );
        self.text(
            &start.detail,
            rect(28., 150., 444., 24.),
            &self.card_label_center,
            MUTED,
        );
        for button in submenu::TIMER_BUTTONS {
            let state = Self::menu_state(menu, Hit::Row(button.row));
            let primary = button.row == 0;
            let fill = match (primary, state) {
                (true, ControlState::Idle) => BLUE,
                (true, ControlState::Highlighted) => TEXT,
                (true, ControlState::Pressed) => tint_between(self.accent, DARK_INK, 0.18),
                (false, ControlState::Idle) => CONTROL,
                (false, ControlState::Highlighted) => CONTROL_HOVER,
                (false, ControlState::Pressed) => CONTROL_PRESS,
            };
            let inset = if state == ControlState::Pressed {
                1.5
            } else {
                0.
            };
            let area = rect(
                button.x + inset,
                button.y + inset,
                button.w - 2. * inset,
                button.h - 2. * inset,
            );
            self.fill(area, button.h * 0.5 - inset, fill, 1.);
            if primary {
                let (x, y) = center(area);
                self.transport(Action::Toggle, (x - 25., y), false, true)?;
                self.text(
                    tr("Iniciar"),
                    rect(x - 16., y - 13., 54., 26.),
                    &self.card_label_center,
                    DARK_INK,
                );
            } else {
                self.cached_text(
                    &menu.rows[button.row].label,
                    area,
                    &self.timer_step,
                    if state == ControlState::Idle {
                        TEXT
                    } else {
                        BLUE
                    },
                    1.,
                    true,
                );
            }
        }
        Ok(())
    }

    fn recent_icon(&self, kind: crate::notifications::Kind, y: f32) {
        use crate::notifications::Kind;
        match kind {
            Kind::Complete => self.check_mark(39., y, BLUE, 1.),
            Kind::Attention => {
                self.fill(rect(37.6, y - 7., 2.8, 9.), 1.4, 0xffca86, 1.);
                self.dot(39., y + 5.5, 1.6, 0xffca86, 1.);
            }
            Kind::Message => {
                for x in [33.5, 39., 44.5] {
                    self.dot(x, y, 1.65, BLUE, 1.);
                }
            }
            Kind::Other => self.bell_icon(39., y, BLUE),
        }
    }

    fn settings_icon(&self, page: Action, y: f32, ink: u32) {
        match page {
            Action::AudioStyle => self.note(39., y, ink),
            Action::Palette => self.swatch(39., y, 7.5, self.accent),
            Action::ClockStyle => {
                self.arc((39., y), 7.5, 0., std::f32::consts::PI, ink, 1.);
                self.arc(
                    (39., y),
                    7.5,
                    std::f32::consts::PI,
                    std::f32::consts::TAU,
                    ink,
                    1.,
                );
                self.line((39., y - 4.5), (39., y), ink, 1., 1.5);
                self.line((39., y), (42.5, y + 2.), ink, 1., 1.5);
            }
            Action::TabOrder => self.sliders_icon(39., y, ink),
            Action::TabVisibility => {
                self.arc((39., y), 7., 0., std::f32::consts::TAU, ink, 1.);
                self.dot(39., y, 2.6, ink, 1.);
            }
            Action::Integrations => self.switches(39., y, ink),
            Action::Capsule => {
                unsafe {
                    self.target.DrawRoundedRectangle(
                        &rounded(rect(29.5, y - 5., 19., 10.), 5.),
                        self.paint(ink, 1.),
                        1.6,
                        None,
                    );
                }
                self.dot(35., y, 2., ink, 1.);
            }
            _ => {}
        }
    }

    fn submenu_rows(&self, menu: &Menu, bottom: f32) -> Result<()> {
        use submenu::{BAR_LEFT, BAR_RIGHT, LEFT};
        if menu.timer_picker() {
            return self.timer_picker(menu);
        }
        if menu.kind == Action::Calendar {
            self.calendar(menu);
            return Ok(());
        }
        if menu.kind == Action::Traffic {
            let net = &menu.traffic;
            for (i, label) in ["Download", "Upload"].into_iter().enumerate() {
                let x = 22. + i as f32 * 239.;
                let ink = if i == 0 { BLUE } else { TEXT };
                self.text(label, rect(x, 57., 216., 21.), &self.detail, MUTED);
                let rate = net
                    .current()
                    .map(|rates| crate::system::traffic::format_rate(rates[i]))
                    .unwrap_or_else(|| "—".into());
                self.text(&rate, rect(x, 78., 216., 29.), &self.media_title, ink);
                let peak = net
                    .history
                    .iter()
                    .flatten()
                    .map(|r| r[i])
                    .fold(1_f64, f64::max);
                self.line((x, 166.), (x + 216., 166.), EDGE, 0.7, 1.);
                let mut prior = None;
                for (j, point) in net.history.iter().rev().enumerate() {
                    let Some(rates) = point else {
                        prior = None;
                        continue;
                    };
                    let p = (
                        x + 216. - j as f32 * (216. / 29.),
                        163. - (rates[i] / peak) as f32 * 49.,
                    );
                    if let Some(q) = prior {
                        self.line(q, p, ink, 0.94, 1.6);
                    }
                    if j == 0 {
                        self.dot(p.0, p.1, 2., ink, 1.);
                    }
                    prior = Some(p);
                }
            }
            self.text(
                tr("30 s   ·   Adaptadores físicos, incluindo a rede local"),
                rect(18., 178., 464., 22.),
                &self.caption,
                MUTED,
            );
            return Ok(());
        }
        let step = menu.row_step();
        let first = (menu.scroll / step) as usize;
        for (i, row) in menu.rows.iter().enumerate().skip(first) {
            let cell = menu.row_bounds(i);
            if cell.y >= bottom {
                break;
            }
            if menu.kind == Action::Palette {
                self.palette_choice(menu, i, cell);
                continue;
            }
            let (y, height) = (cell.y, cell.h);
            let row_right = cell.x + cell.w;
            let cy = y + height * 0.5;
            let area = rect(cell.x, y, cell.w, height);
            let mixer = matches!(row.target, Target::Session(_));
            let page = matches!(
                row.target,
                Target::AlertApps | Target::Page(_) | Target::Recent(..)
            );
            let option = matches!(
                row.target,
                Target::AlertOption(_) | Target::AlertSource(_) | Target::Activity(_)
            );
            let choice = matches!(row.target, Target::Choice(_));
            let muted = menu.kind == Action::Alerts && i > 0 && !menu.rows[0].highlighted;
            let toggle_x = row_right - 48.0;
            let selected = row.highlighted && !option && !page;
            let command = matches!(
                row.target,
                Target::Radio | Target::Refresh | Target::Choice(320..=322)
            );
            let state = Self::menu_state(menu, Hit::Row(i));
            let ink = if selected || command {
                BLUE
            } else if muted {
                MUTED
            } else {
                TEXT
            };
            let icon_ink = if selected || state != ControlState::Idle {
                BLUE
            } else {
                MUTED
            };
            let tab = match menu.kind {
                Action::TabOrder => self.order.get(i),
                Action::TabSlot(_) | Action::TabVisibility => Tab::ALL.get(i),
                _ => None,
            };
            let text_x = if menu.kind == Action::Weather && row.target == Target::Info {
                43.
            } else if menu.kind == Action::Integrations
                || tab.is_some()
                || matches!(
                    menu.kind,
                    Action::Options | Action::Settings | Action::Updates | Action::Support
                )
                || matches!(
                    row.target,
                    Target::Recent(..) | Target::Page(Action::Alerts | Action::Traffic)
                )
            {
                58.
            } else if option || page || choice {
                LEFT + 13.
            } else {
                58.
            };
            if i + 1 < menu.rows.len() && y + step < bottom && y + height > submenu::LIST_TOP {
                self.menu_rule(text_x, row_right - 13., cy + step * 0.5, 0.33);
            }
            if !matches!(row.target, Target::Info) {
                self.menu_background(area, state, selected);
            }
            let version_row = i == 0
                && row.target == Target::Info
                && matches!(menu.kind, Action::Updates | Action::Support);
            if version_row || mixer {
                let bitmap = if let Target::Session(id) = &row.target {
                    self.menu_icons
                        .sessions
                        .get(id)
                        .and_then(|(_, b)| b.as_ref())
                } else {
                    self.menu_icons
                        .onyx
                        .get_or_init(|| {
                            let icon =
                                crate::app::icon::load((20. * self.scale).round() as i32).ok()?;
                            let bitmap = icon_bitmap(&mut None, &self.target, icon);
                            unsafe {
                                let _ = DestroyIcon(icon);
                            }
                            bitmap
                        })
                        .as_ref()
                };
                if let Some(bitmap) = bitmap {
                    unsafe {
                        self.target.DrawBitmap(
                            bitmap,
                            Some(&rect(29.0, cy - 10.0, 20.0, 20.0)),
                            1.0,
                            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            None,
                        );
                    }
                } else if version_row {
                    self.dot(39., cy, 2.5, MUTED, 0.85);
                } else if row.label == tr("Sons do sistema") {
                    self.speaker_level(39.0, cy, 0., ink, 1.);
                } else {
                    self.sliders_icon(39.0, cy, ink);
                }
            } else if menu.kind == Action::RenameBattery {
                if row.target == Target::Info {
                    self.fill(rect(20., y, 460., height), 10., 0x202227, 1.);
                    self.line((34., cy + 12.), (466., cy + 12.), BLUE, 0.8, 1.);
                    continue;
                }
                self.arc((39., cy), 6., -2.7, 2.3, BLUE, 1.);
                self.round_line((33., cy - 6.), (33., cy - 2.), BLUE, 1.5);
                self.round_line((33., cy - 2.), (37., cy - 2.), BLUE, 1.5);
            } else if page || choice {
                if page
                    || matches!(
                        menu.kind,
                        Action::Options | Action::Integrations | Action::Updates | Action::Support
                    )
                {
                    self.menu_chevron(row_right - 27.0, cy, 1.0, icon_ink);
                }
                if let Some(&tab) = tab {
                    self.tab_icon(tab, 39., cy, icon_ink);
                }
                match row.target {
                    Target::Page(Action::Activities) => self.bell_icon(39., cy, icon_ink),
                    Target::Page(Action::Updates) | Target::Choice(432) => {
                        self.download_icon(39., cy)
                    }
                    Target::Choice(431) => {
                        self.arc((39., cy), 6., -0.8, 4.7, BLUE, 1.);
                        self.round_line((39., cy - 9.), (42., cy - 6.), BLUE, 1.6);
                        self.round_line((42., cy - 6.), (39., cy - 3.), BLUE, 1.6);
                    }
                    Target::Choice(433) => {
                        self.round_line((33., cy + 6.), (45., cy - 6.), BLUE, 1.8);
                        self.round_line((36., cy - 6.), (45., cy - 6.), BLUE, 1.8);
                        self.round_line((45., cy - 6.), (45., cy + 3.), BLUE, 1.8);
                    }
                    Target::Page(Action::Support) | Target::Choice(434) => {
                        self.pulse_icon(39., cy, icon_ink)
                    }
                    Target::Choice(430) => self.switches(39., cy, icon_ink),
                    Target::Choice(420) => self.gauge_icon(39., cy, icon_ink),
                    Target::Choice(422) => unsafe {
                        self.target.DrawRoundedRectangle(
                            &rounded(rect(30.5, cy - 6.5, 17., 11.5), 2.),
                            self.paint(icon_ink, 1.),
                            1.5,
                            None,
                        );
                        self.round_line((36., cy + 8.), (42., cy + 8.), icon_ink, 1.5);
                    },
                    Target::Choice(423) => self.bell_icon(39., cy, icon_ink),
                    Target::Choice(421) => {
                        self.arc((39., cy), 7.5, 0., std::f32::consts::TAU, icon_ink, 1.);
                        self.line((32., cy), (46., cy), icon_ink, 1., 1.25);
                        unsafe {
                            self.target.DrawEllipse(
                                &D2D1_ELLIPSE {
                                    point: Vector2::new(39., cy),
                                    radiusX: 3.,
                                    radiusY: 7.5,
                                },
                                self.paint(icon_ink, 1.),
                                1.25,
                                None,
                            );
                        }
                    }
                    Target::Choice(410) => self.tab_icon(Tab::Codex, 39., cy, icon_ink),
                    Target::Choice(411) => self.gauge_icon(39., cy, icon_ink),
                    Target::Choice(412) => {
                        self.dot(39., cy + 4., 3., icon_ink, 1.);
                        self.round_line((39., cy + 4.), (39., cy - 7.), icon_ink, 2.);
                        self.round_line((43., cy - 6.), (46., cy - 6.), icon_ink, 1.5);
                        self.round_line((43., cy - 2.), (45., cy - 2.), icon_ink, 1.5);
                    }
                    Target::Choice(413) => {
                        for edge in [34., 44.] {
                            self.round_line((edge, cy - 1.), (39., cy + 4.), icon_ink, 1.8);
                        }
                        self.round_line((39., cy - 7.), (39., cy + 4.), icon_ink, 1.8);
                        self.round_line((32., cy + 8.), (46., cy + 8.), icon_ink, 1.7);
                    }
                    Target::Choice(414) => self.note(39., cy, icon_ink),
                    Target::Recent(_, kind) => self.recent_icon(kind, cy),
                    Target::Page(page) if menu.kind == Action::Settings => {
                        self.settings_icon(page, cy, icon_ink)
                    }
                    Target::Page(Action::Alerts) => self.bell_icon(39., cy, icon_ink),
                    Target::Page(Action::Traffic) => self.pulse_icon(39., cy, icon_ink),
                    Target::Choice(id @ 110..=112) => self.audio_mark(
                        row_right - 75.0,
                        cy,
                        (id - 110) as u8,
                        [3., 7., 14., 11., 18., 9., 13., 5., 7.],
                    ),
                    _ => {}
                }
            } else if option {
                let track = if row.highlighted && !muted {
                    BLUE
                } else {
                    0x48494e
                };
                self.fill(rect(toggle_x, cy - 9.0, 34.0, 18.0), 9.0, track, 1.0);
                let offset = if row.highlighted { 25.0 } else { 9.0 };
                self.dot(
                    toggle_x + offset,
                    cy,
                    6.5,
                    if track == BLUE { DARK_INK } else { TEXT },
                    1.0,
                );
            } else if matches!(row.target, Target::Refresh) {
                self.arc((39.0, cy), 6.5, -2.7, 2.3, ink, 1.0);
                self.line((31.4, cy - 2.4), (35.7, cy - 1.4), ink, 1.0, 1.3);
            } else if row.target == Target::Radio {
                self.arc((39., cy), 7., -0.98, std::f32::consts::FRAC_PI_2, ink, 1.);
                self.arc((39., cy), 7., std::f32::consts::FRAC_PI_2, 4.12, ink, 1.);
                self.fill(rect(38., cy - 9., 2., 9.), 1., ink, 1.);
            } else if matches!(
                menu.kind,
                Action::Wifi | Action::Bluetooth | Action::Batteries
            ) {
                if let Target::Battery(_, kind) = row.target {
                    let accent = self.battery_ink(row.battery);
                    self.peripheral_icon(kind, 39., cy, accent);
                    self.text(
                        tr("Renomear"),
                        rect(row_right - 131., cy - 11., 86., 22.),
                        &self.card_label_center,
                        BLUE,
                    );
                } else if menu.kind != Action::Batteries {
                    self.radio_icon(menu.kind, 39.0, cy, ink);
                }
                if let Some(percent) = row.battery {
                    let x = row_right - 33.;
                    unsafe {
                        self.target.DrawRoundedRectangle(
                            &rounded(rect(x + 0.5, cy - 5.5, 21., 11.), 2.5),
                            self.paint(TEXT, 1.),
                            1.,
                            None,
                        );
                    }
                    self.fill(rect(x + 23., cy - 2.5, 2., 5.), 1., TEXT, 1.);
                    if percent > 0 {
                        let fill = (17. * f32::from(percent.min(100)) / 100.).max(1.);
                        self.fill(
                            rect(x + 2.5, cy - 3.5, fill, 7.),
                            1.5f32.min(fill * 0.5),
                            BAR_FILL,
                            1.,
                        );
                    }
                }
            } else if matches!(menu.kind, Action::Updates | Action::Support) {
                self.dot(39., cy, 2.5, MUTED, 0.85);
            } else if menu.kind == Action::Weather {
                self.fill(rect(30., cy - 10., 3., 20.), 1.5, BLUE, 0.86);
            } else {
                self.device_icon(row.device_icon, 39.0, cy, ink);
            }
            let (label_width, detail_width) = row_widths(menu.kind, &row.target);
            if menu.kind == Action::TabVisibility {
                self.menu_chevron(row_right - 21., cy, 1., icon_ink);
                self.text(&row.label, rect(text_x, y, 175., height), &self.title, ink);
                self.text(
                    &row.detail,
                    rect(row_right - 246., y, 203., height),
                    &self.time_right,
                    icon_ink,
                );
                continue;
            }
            if matches!(
                menu.kind,
                Action::Options
                    | Action::Settings
                    | Action::Integrations
                    | Action::Updates
                    | Action::Support
            ) {
                self.text(
                    &row.label,
                    rect(text_x, y, label_width, height),
                    &self.title,
                    ink,
                );
                self.text(
                    &row.detail,
                    rect(text_x + label_width + 5., y, detail_width, height),
                    &self.small,
                    MUTED,
                );
                continue;
            }
            if matches!(menu.kind, Action::TabOrder | Action::MetricOrder) {
                // Keep the full localized position and name in the accessible row.
                if let Some((position, name)) = row.label.split_once('·') {
                    self.text(
                        name.trim_start(),
                        rect(text_x, y, 255., height),
                        &self.title,
                        ink,
                    );
                    self.text(
                        position.trim_end(),
                        rect(row_right - 160., y, 110., height),
                        &self.time_right,
                        MUTED,
                    );
                    continue;
                }
            }
            self.text(
                &row.label,
                rect(
                    text_x,
                    if row.detail.is_empty() { y } else { y + 3.0 },
                    label_width,
                    if row.detail.is_empty() { height } else { 19.0 },
                ),
                &self.title,
                ink,
            );
            if !row.detail.is_empty() {
                self.text(
                    row.compact_detail.as_deref().unwrap_or(&row.detail),
                    rect(text_x, y + 21.0, detail_width, 15.0),
                    &self.small,
                    MUTED,
                );
            }
            if selected && !matches!(row.target, Target::Info) {
                self.check_mark(row_right - 27., cy, BLUE, 1.);
            }
            if mixer {
                let state = Self::menu_state(menu, Hit::Level(i));
                self.volume_bar(
                    rect(BAR_LEFT, cy - 9.0, BAR_RIGHT - BAR_LEFT, 18.0),
                    Action::Volume,
                    row.volume,
                    menu.levels[i],
                    0.0,
                    state,
                    None,
                )?;
                let percentage = if row.volume.available {
                    format!("{}%", (row.volume.level * 100.0).round() as u32)
                } else {
                    "—".into()
                };
                self.text(
                    &percentage,
                    rect(262.0, y, 34.0, 40.0),
                    &self.time_right,
                    MUTED,
                );
                self.menu_background(
                    rect(444.0, cy - 14.0, 24.0, 28.0),
                    Self::menu_state(menu, Hit::Mute(i)),
                    false,
                );
                unsafe {
                    let mut base = Matrix3x2::identity();
                    self.target.GetTransform(&mut base);
                    let zoom = 0.84 - 0.05 * menu.levels[i].press.value();
                    let mut smaller = Matrix3x2::scale(zoom, zoom);
                    smaller.M31 = 455.0 * (1. - zoom);
                    smaller.M32 = cy * (1. - zoom);
                    self.target.SetTransform(&(smaller * base));
                    self.speaker_level(
                        455.0,
                        cy,
                        f32::from(row.volume.muted && row.volume.available),
                        if row.volume.available { TEXT } else { MUTED },
                        if row.volume.available {
                            menu.levels[i].level()
                        } else {
                            0.
                        },
                    );
                    self.target.SetTransform(&base);
                }
            }
        }
        Ok(())
    }

    pub(super) fn device_icon(&self, icon: DeviceIcon, x: f32, y: f32, ink: u32) {
        match icon {
            DeviceIcon::Speaker => self.speaker_level(x, y, 0., ink, 1.),
            DeviceIcon::Mic => self.microphone(x, y, 0., ink),
            DeviceIcon::Headphones => {
                self.arc((x, y), 8.0, -std::f32::consts::PI, 0.0, ink, 1.0);
                self.fill(rect(x - 9.0, y, 4.0, 8.0), 1.5, ink, 1.0);
                self.fill(rect(x + 5.0, y, 4.0, 8.0), 1.5, ink, 1.0);
            }
            DeviceIcon::Display => {
                unsafe {
                    self.target.DrawRoundedRectangle(
                        &rounded(rect(x - 9.0, y - 7.0, 18.0, 11.0), 2.0),
                        self.paint(ink, 1.0),
                        1.4,
                        None,
                    )
                };
                self.line((x, y + 5.0), (x, y + 8.0), ink, 1.0, 1.4);
                self.line((x - 4.0, y + 8.0), (x + 4.0, y + 8.0), ink, 1.0, 1.4);
            }
        }
    }
}
