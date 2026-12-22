use super::*;
use crate::i18n::tr;

pub(crate) fn history_rows(
    history: &notifications::History,
    status: notifications::Status,
) -> Vec<Row> {
    let mut rows = vec![Row::new(
        Target::Page(Action::Alerts),
        tr("Configurar notificações"),
        if history.entries().next().is_none() {
            tr_format!("{} · Nenhum aviso recente", status.label())
        } else {
            status.label().to_string()
        },
    )];
    rows.extend(history.entries().map(|item| {
        Row::new(
            Target::Recent(item.source.id().into(), item.kind),
            item.source.name(),
            item.description(),
        )
    }));
    rows
}

pub(crate) fn notification_rows(
    opts: notifications::Options,
    status: notifications::Status,
) -> Vec<Row> {
    let state = if !opts.enabled {
        tr("Desativadas · ligue aqui para receber avisos")
    } else {
        status.label()
    };
    let toggle = |command, label: &str, detail: &str, checked| {
        let mut row = Row::new(Target::AlertOption(command), label, detail);
        row.highlighted = checked;
        row
    };
    vec![
        toggle(
            40,
            tr("Receber notificações do Windows"),
            state,
            opts.enabled,
        ),
        Row::new(
            Target::AlertApps,
            tr("Aplicativos"),
            tr("Escolher quais avisos aparecem na Ilha"),
        ),
        toggle(
            48,
            tr("Permitir novos aplicativos"),
            tr("Regra para apps sem escolha individual"),
            opts.new_apps,
        ),
        toggle(
            43,
            tr("Mostrar prévias"),
            tr("Exibir o conteúdo das mensagens na Ilha"),
            opts.preview,
        ),
    ]
}

pub(crate) fn app_rows(
    catalog: &notifications::Catalog,
    opts: notifications::Options,
    rules: &notifications::Rules,
    first: Option<&str>,
    filtered: bool,
) -> Vec<Row> {
    let apps = catalog.ordered(rules, first);
    let mut labels = std::collections::HashMap::new();
    for source in &apps {
        *labels.entry(source.name().to_lowercase()).or_insert(0usize) += 1;
    }
    apps.into_iter()
        .filter(|s| {
            !filtered
                || catalog.known(s.id())
                || rules.0.contains_key(s.id())
                || !matches!(s, notifications::Source::App { .. })
        })
        .map(|source| {
            let allowed = rules.allows(opts, source.id());
            let detail = if !opts.enabled {
                if allowed {
                    tr("Permitido · avisos gerais desligados")
                } else {
                    tr("Silenciado na Ilha")
                }
            } else if !allowed {
                tr("Silenciado na Ilha")
            } else if Some(source.id()) == first {
                tr("Aviso recente · clique para silenciar")
            } else if rules.0.contains_key(source.id())
                || !matches!(source, notifications::Source::App { .. })
            {
                tr("Permitido na Ilha")
            } else if catalog.known(source.id()) {
                tr("Já notificou · permitido por padrão")
            } else {
                tr("Permitido por padrão")
            };
            let mut row = Row::alert_source(
                source.id(),
                source.name(),
                detail,
                labels[&source.name().to_lowercase()] > 1,
            );
            row.highlighted = allowed;
            row
        })
        .collect()
}

impl App {
    pub(super) fn update_filters(&mut self) {
        self.history
            .filter(self.settings.alerts, &self.settings.rules);
        self.pending
            .filter(self.settings.alerts, &self.settings.rules);
        if let Some(watch) = &self.watch {
            watch.configure(
                self.settings.alerts,
                &self.settings.rules,
                self.metrics.pinned || self.focusing(),
            );
        }
    }

    pub(super) unsafe fn show_page(&mut self, kind: Action) {
        if kind != Action::RenameBattery {
            self.editor.take();
        }
        if kind == Action::AlertApps
            && self.shell
            && self.apps_loading.is_none()
            && !self.catalog.loaded
        {
            let (tx, rx) = std::sync::mpsc::channel();
            let hwnd = self.hwnd.0 as usize;
            if std::thread::Builder::new()
                .name("ilha-aplicativos".into())
                .spawn(move || {
                    if let Ok(apps) = notifications::installed_apps() {
                        let _ = tx.send(apps);
                    }
                    drop(tx);
                    let _ =
                        PostMessageW(Some(HWND(hwnd as *mut _)), APPS_READY, WPARAM(0), LPARAM(0));
                })
                .is_ok()
            {
                self.apps_loading = Some(rx);
            }
        }
        if let Some(menu) = &mut self.submenu {
            menu.from_history = menu.kind == Action::AlertHistory && kind == Action::AlertApps;
            menu.kind = kind;
            menu.traffic = Default::default();
            if kind == Action::Traffic {
                menu.traffic.sample();
            }
            menu.filter_apps = false;
            menu.first_app = self.catalog.recent.clone();
            menu.scroll = 0.0;
            menu.scroll_motion = None;
            let _ = KillTimer(Some(self.hwnd), TIMER_MENU_SCROLL);
            self.rebuild_submenu(true);
        } else {
            self.open_submenu(kind);
        }
    }

    pub(super) unsafe fn open_alert_apps(
        &mut self,
        source: Option<notifications::Source>,
    ) -> Result<()> {
        if let Some(source) = source {
            self.catalog.observe(source);
        }
        self.stop_notice();
        self.state.interaction = false;
        self.state.pinned = true;
        if self.target == View::Panel {
            self.tab.select(self.layout().fallback(Tab::System));
            self.settle_tabs();
        }
        self.reconcile_to(false, Some(Tab::System))?;
        self.show_page(Action::AlertApps);
        self.paint()
    }

    pub(super) fn menu_progress(&self) -> f32 {
        let goal = f32::from(self.submenu.as_ref().is_some_and(|menu| !menu.closing));
        self.menu_started.map_or(goal, |(start, from)| {
            from + (goal - from)
                * submenu::ease(start.elapsed().as_secs_f32() / submenu::DURATION.as_secs_f32())
        })
    }

    unsafe fn resize_submenu(&mut self, animate: bool) {
        let mut to = Visual::at(View::Panel, self.tab.current);
        if let Some(menu) = self.submenu.as_ref().filter(|menu| !menu.closing) {
            to.size.1 = menu.height();
        }
        let from = self
            .animation
            .as_ref()
            .map_or(self.visual, Animation::sample);
        let mut animation = Animation::resize_tab(from, to);
        animation.duration = submenu::DURATION;
        if self.animation.as_ref().map_or(from.size, |a| a.to.size) != to.size {
            self.move_visual(animation, animate);
        }
        if self.animation.is_none() {
            self.menu_started = None;
            if self.submenu.as_ref().is_some_and(|menu| menu.closing) {
                self.clear_submenu();
            }
        }
        self.dirty();
    }

    pub(super) unsafe fn open_submenu(&mut self, kind: Action) {
        if self.submenu.is_some() {
            return;
        }
        self.end_drag();
        self.settle_tabs();
        self.set_hover(None);
        self.pressed = None;
        self.leave = None;
        let _ = KillTimer(Some(self.hwnd), TIMER_LEAVE);
        let mut menu = Menu::new(kind);
        if let Some(cal) = menu.calendar.as_mut().filter(|_| self.shell) {
            cal.load(&Settings::path().with_file_name("agenda.ics"));
        }
        if kind == Action::AlertApps {
            menu.first_app = self.catalog.recent.clone();
        }
        self.submenu = Some(menu);
        if kind == Action::Mixer && self.needs_sessions() {
            self.sessions_requested = true;
            if !self.sessions.connected() {
                self.connect_sessions();
            }
        }
        self.refresh_clock();
        self.menu_started = Some((Instant::now(), 0.0));
        if kind == Action::Bluetooth {
            self.request_bluetooth();
        }
        self.rebuild_submenu(true);
    }

    unsafe fn back_from_submenu(&mut self) {
        self.finish_menu_drag();
        let progress = self.menu_progress();
        if let Some(menu) = &mut self.submenu {
            menu.closing = true;
            menu.scroll_motion = None;
            let _ = KillTimer(Some(self.hwnd), TIMER_MENU_SCROLL);
        }
        self.menu_started = Some((Instant::now(), progress));
        self.resize_submenu(true);
    }

    pub(super) unsafe fn clear_submenu(&mut self) {
        self.editor.take();
        self.city_preview = None;
        self.finish_menu_drag();
        if self.submenu.take().is_some() && self.tab.current == Tab::Home {
            self.refresh_clock();
        }
        self.menu_started = None;
        self.bluetooth_list = None;
        self.bluetooth_devices = None;
        self.bluetooth_refresh_again = false;
        let _ = KillTimer(Some(self.hwnd), TIMER_MENU_SCROLL);
    }

    pub(super) unsafe fn request_bluetooth(&mut self) {
        if self.visual_fixture {
            return;
        }
        if self.bluetooth_list.is_some() {
            self.bluetooth_refresh_again = true;
            return;
        }
        self.bluetooth_devices = None;
        let (tx, rx) = std::sync::mpsc::channel();
        let hwnd = self.hwnd.0 as usize;
        let worker = std::thread::Builder::new().spawn(move || {
            let result = match RoInitialize(RO_INIT_MULTITHREADED) {
                Ok(()) => {
                    let result = system::bluetooth_devices();
                    RoUninitialize();
                    result
                }
                Err(error) => Err(error),
            };
            if tx.send(result).is_ok() {
                system::wake(hwnd, system::BLUETOOTH_LIST);
            }
        });
        match worker {
            Ok(_) => self.bluetooth_list = Some(rx),
            Err(error) => self.bluetooth_devices = Some(Err(Error::from(error))),
        }
    }

    pub(super) unsafe fn bluetooth_ready(&mut self) {
        if let Some(result) = self
            .bluetooth_list
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        {
            self.bluetooth_list = None;
            self.bluetooth_devices = Some(result);
            if std::mem::take(&mut self.bluetooth_refresh_again) {
                self.request_bluetooth();
            }
            self.rebuild_submenu(true);
        }
    }

    pub(super) unsafe fn rebuild_submenu(&mut self, animate: bool) {
        let Some(menu) = self.submenu.as_ref().filter(|menu| !menu.closing) else {
            return;
        };
        let kind = menu.kind;
        let mut rows = match kind {
            Action::Input | Action::Output => {
                let input = kind == Action::Input;
                self.audio
                    .as_ref()
                    .and_then(|audio| audio.devices(input).ok())
                    .unwrap_or_default()
                    .into_iter()
                    .map(|device| {
                        let mut row = Row::new(
                            Target::Device(device.id),
                            device.name,
                            if device.selected {
                                tr("Padrão de multimídia")
                            } else {
                                ""
                            },
                        );
                        row.highlighted = device.selected;
                        row.device_icon = device.icon;
                        row
                    })
                    .collect()
            }
            Action::Mixer => self
                .sessions
                .entries
                .iter()
                .map(|session| {
                    let mut row = Row::new(
                        Target::Session(session.id.clone()),
                        session.friendly_name(),
                        &*session.endpoint,
                    );
                    row.volume = session.state;
                    row.icon = session.icon();
                    row
                })
                .collect(),
            Action::Bluetooth | Action::Wifi => self.radio_rows(kind),
            Action::Traffic => vec![Row::new(Target::Info, tr("Tráfego de rede"), "")],
            Action::Calendar => Vec::new(),
            Action::Batteries => self.aliases.rows(&self.batteries.levels),
            Action::RenameBattery => self.rename_rows(),
            Action::Weather => self.weather_rows(),
            Action::DurationPicker | Action::FocusPicker => self.timer_rows(kind),
            Action::Alerts => notification_rows(self.settings.alerts, self.alert_status),
            Action::AlertHistory => history_rows(&self.history, self.alert_status),
            Action::TabVisibility => self.visibility_rows(),
            Action::Integrations => self.integration_rows(),
            Action::Options => self.options_rows(),
            Action::Updates => self.update_rows(),
            Action::Support => self.support_rows(),
            Action::Settings
            | Action::Capsule
            | Action::MetricOrder
            | Action::MetricSlot(_)
            | Action::Activities
            | Action::AudioStyle
            | Action::Palette
            | Action::ClockStyle
            | Action::TabOrder
            | Action::TabSlot(_) => self.settings.extras.rows(kind),
            Action::AlertApps => app_rows(
                &self.catalog,
                self.settings.alerts,
                &self.settings.rules,
                menu.first_app.as_deref(),
                menu.filter_apps,
            ),
            _ => unreachable!(),
        };
        if kind == Action::Activities {
            let state = if self.shell {
                startup::enabled()
            } else {
                Ok(false)
            };
            let mut row = Row::new(
                if state.is_ok() {
                    Target::Activity(startup::COMMAND)
                } else {
                    Target::Info
                },
                tr("Iniciar com o Windows"),
                if state.is_ok() {
                    tr("Restaurar a última fixação ao entrar")
                } else {
                    tr("Entrada indisponível ou de outra cópia")
                },
            );
            row.highlighted = state.unwrap_or(false);
            rows.push(row);
        }
        if rows.is_empty() && kind != Action::Calendar {
            let label = if kind == Action::Mixer {
                tr("Nenhuma sessão de áudio disponível")
            } else {
                tr("Nenhum dispositivo disponível")
            };
            let mut row = Row::new(Target::Info, label, "");
            if kind == Action::Input {
                row.device_icon = submenu::DeviceIcon::Mic;
            }
            rows.push(row);
        }
        let menu = self.submenu.as_mut().unwrap();
        menu.set_rows(rows);
        if menu.drag.as_ref().is_some_and(|id| {
            !menu.rows.iter().any(|row| {
                matches!(&row.target, Target::Session(key) if key == id) && row.volume.available
            })
        }) {
            self.finish_menu_drag();
        }
        self.resize_submenu(animate);
    }

    fn radio_rows(&self, kind: Action) -> Vec<Row> {
        let wifi = kind == Action::Wifi;
        let connection = self.panel_connections();
        let status = if wifi {
            connection.wifi
        } else {
            connection.bluetooth
        };
        let mut detail = if wifi && status == RadioStatus::Connected {
            if self.visual_fixture {
                "Rede de teste".into()
            } else {
                system::wifi_name().unwrap_or_else(|| tr("Rede sem fio atual").into())
            }
        } else {
            String::new()
        };
        if self.radio_failed_until.is_some() {
            detail = tr("O Windows não confirmou a alteração").into();
        }
        let mut rows = vec![Row::new(
            Target::Info,
            submenu::radio_label(kind, status),
            detail,
        )];
        if matches!(
            status,
            RadioStatus::Off | RadioStatus::On | RadioStatus::Connected
        ) && (self.visual_fixture
            || self
                .radios
                .as_ref()
                .is_some_and(|watch| watch.can_toggle(wifi)))
        {
            let label = if status == RadioStatus::Off {
                tr("Ativar")
            } else {
                tr("Desativar")
            };
            rows.push(Row::new(
                Target::Radio,
                format!("{label} {}", if wifi { "Wi-Fi" } else { "Bluetooth" }),
                "",
            ));
        }
        if wifi {
            rows.push(Row::new(
                Target::Page(Action::Traffic),
                tr("Velocidade da rede"),
                tr("Download e upload   ·   Últimos 30 s"),
            ));
        } else {
            match &self.bluetooth_devices {
                Some(Ok(devices)) if !devices.is_empty() => {
                    rows.extend(devices.iter().map(|device| {
                        let connected = status != RadioStatus::Off
                            && status != RadioStatus::Disabled
                            && device.connected;
                        let battery = device.battery.filter(|_| connected);
                        let display = self.aliases.display(device.id, &device.name);
                        let mut row = Row::new(
                            Target::Battery(device.id, device.kind),
                            display,
                            if connected {
                                battery.map_or_else(
                                    || tr("Conectado   ·   Sem nível informado").to_owned(),
                                    |n| tr_format!("Conectado   ·   {n}% de bateria", n = n),
                                )
                            } else if device.paired {
                                tr("Pareado").to_owned()
                            } else {
                                tr("Conexão não confirmada").to_owned()
                            },
                        );
                        if display != device.name {
                            row.detail.push_str("   ·   ");
                            row.detail.push_str(&device.name);
                        }
                        row.battery = battery;
                        row
                    }));
                }
                Some(Ok(_)) => rows.push(Row::new(
                    Target::Info,
                    tr("Nenhum dispositivo pareado ou conectado"),
                    "",
                )),
                Some(Err(_)) => rows.push(Row::new(
                    Target::Info,
                    tr("Lista indisponível"),
                    tr("O Windows não forneceu os dispositivos"),
                )),
                None => rows.push(Row::new(Target::Info, tr("Consultando dispositivos…"), "")),
            }
            if self.bluetooth_list.is_none() {
                rows.push(Row::new(Target::Refresh, tr("Atualizar dispositivos"), ""));
            }
        }
        rows
    }

    fn menu_hit(&self, x: f32, y: f32) -> Option<Hit> {
        let menu = self.submenu.as_ref()?;
        if y >= self.visual.size.1 || !self.renderer.contains(x, y) {
            return None;
        }
        let shift =
            (self.visual.size.0 - render::PANEL.0) * 0.5 + 10.0 * (1.0 - self.menu_progress());
        menu.hit(x - shift, y)
    }

    pub(super) unsafe fn menu_pointer(&mut self, msg: u32, x: f32, y: f32) {
        let hit = self.menu_hit(x, y);
        let Some(menu) = &mut self.submenu else {
            return;
        };
        match msg {
            WM_MOUSEMOVE => {
                let changed = menu.hover != hit;
                menu.hover = hit;
                if menu.drag.is_some() {
                    self.menu_volume(x);
                }
                self.track();
                if changed {
                    self.dirty();
                }
            }
            WM_MOUSELEAVE => {
                self.tracking = false;
                menu.hover = None;
                if menu.drag.is_none() {
                    menu.pressed = None;
                }
                self.dirty();
            }
            WM_LBUTTONDOWN if !menu.closing => {
                menu.hover = hit;
                menu.pressed = hit;
                if let Some(Hit::Level(i)) = hit {
                    if let Target::Session(id) = &menu.rows[i].target {
                        menu.drag = Some(id.clone());
                        menu.scroll_motion = None;
                        let _ = KillTimer(Some(self.hwnd), TIMER_MENU_SCROLL);
                        SetCapture(self.hwnd);
                        let _ = SetTimer(Some(self.hwnd), TIMER_DRAG, FRAME_MS, None);
                        self.menu_volume(x);
                    }
                }
                self.dirty();
            }
            WM_LBUTTONUP => {
                let pressed = menu.pressed.take();
                if menu.drag.is_some() {
                    self.menu_volume(x);
                    self.finish_menu_drag();
                } else if let Some(hit) = hit.filter(|&hit| pressed == Some(hit)) {
                    if hit == Hit::Scrollbar {
                        let menu = self.submenu.as_ref().unwrap();
                        let position = ((y - submenu::LIST_TOP)
                            / (menu.height() - submenu::FOOT - submenu::LIST_TOP))
                            .clamp(0.0, 1.0);
                        self.scroll_menu_to(position * menu.max_scroll());
                    } else {
                        self.menu_action(hit);
                    }
                }
                self.dirty();
            }
            WM_CAPTURECHANGED => {
                self.finish_menu_drag();
                self.dirty();
            }
            _ => {}
        }
    }

    pub(super) unsafe fn menu_scroll(&mut self, x: f32, y: f32, delta: i16) {
        let Some(menu) = self.submenu.as_mut().filter(|menu| {
            !menu.closing
                && menu.drag.is_none()
                && (submenu::LEFT..submenu::RIGHT).contains(&x)
                && (submenu::LIST_TOP..menu.height() - submenu::FOOT).contains(&y)
        }) else {
            return;
        };
        let base = menu
            .scroll_motion
            .map_or(menu.scroll, |(_, target, _)| target);
        let goal = (base - f32::from(delta) / 120.0 * menu.row_step() * 1.55)
            .clamp(0.0, menu.max_scroll());
        self.scroll_menu_to(goal);
    }

    unsafe fn scroll_menu_to(&mut self, goal: f32) {
        let step = self.animation_step();
        let Some(menu) = self
            .submenu
            .as_mut()
            .filter(|menu| !menu.closing && menu.drag.is_none())
        else {
            return;
        };
        if (goal - menu.scroll).abs() < f32::EPSILON && menu.scroll_motion.is_none() {
            return;
        }
        menu.hover = None;
        menu.pressed = None;
        if self.animate_controls && SetTimer(Some(self.hwnd), TIMER_MENU_SCROLL, step, None) != 0 {
            menu.scroll_motion = Some((menu.scroll, goal, Instant::now()));
        } else {
            menu.scroll = goal;
        }
        self.dirty();
    }

    pub(super) unsafe fn menu_volume(&mut self, x: f32) {
        let shift =
            (self.visual.size.0 - render::PANEL.0) * 0.5 + 10.0 * (1.0 - self.menu_progress());
        if let Some(id) = self.submenu.as_ref().and_then(|menu| menu.drag.clone()) {
            self.set_menu_session_level(&id, Menu::level(x - shift));
        }
    }

    unsafe fn set_menu_session_level(&mut self, id: &(String, String), level: f32) {
        let Some(session) = self
            .sessions
            .entries
            .iter_mut()
            .find(|session| &session.id == id && session.state.available)
        else {
            return;
        };
        if needs_volume_write(session.state.level, level) {
            session.level(level);
            if let Some(menu) = self.submenu.as_mut() {
                if let Some((row, bar)) = menu
                    .rows
                    .iter_mut()
                    .zip(&mut menu.levels)
                    .find(|(row, _)| matches!(&row.target,Target::Session(key) if key==id))
                {
                    row.volume = session.state;
                    bar.set_level(session.state.level);
                }
            }
            self.refresh_session_target();
            self.dirty();
        }
    }

    pub(super) unsafe fn finish_menu_drag(&mut self) {
        if self
            .submenu
            .as_mut()
            .and_then(|menu| menu.drag.take())
            .is_some()
        {
            let _ = KillTimer(Some(self.hwnd), TIMER_DRAG);
            if GetCapture() == self.hwnd {
                let _ = ReleaseCapture();
            }
        }
    }

    pub(super) fn panel_controls(
        &self,
        frame: UiaRect,
        scale: f64,
    ) -> Vec<crate::accessibility::MenuControl> {
        let mut controls = Vec::with_capacity(Tab::ALL.len() + 9);
        let mut add = |action, name: String, x: f32, y: f32, w: f32, h: f32, volume| {
            controls.push(crate::accessibility::MenuControl {
                hit: Hit::Panel(action),
                name,
                target: None,
                volume,
                rect: UiaRect {
                    left: frame.left + f64::from(x) * scale,
                    top: frame.top + f64::from(y) * scale,
                    width: f64::from(w) * scale,
                    height: f64::from(h) * scale,
                },
            });
        };
        let layout = self.layout();
        for &tab in layout.tabs() {
            let mut b = render::tab_bounds(tab.slot(layout.order));
            b.left += layout.offset();
            b.right += layout.offset();
            let mut name = tr_format!("Aba {}", tab.label());
            if tab == self.tab.current {
                name.push_str(tr(", selecionada"));
                if tab == Tab::Codex {
                    name.push_str(", ");
                    name.push_str(&self.codex_summary());
                } else if tab == Tab::Music {
                    if self.music.session == 0 {
                        name.push_str(tr(", Nenhuma mídia em reprodução"));
                    } else {
                        name.push_str(", ");
                        name.push_str(self.music.display_title());
                        if !self.music.artist.trim().is_empty() {
                            name.push_str(", ");
                            name.push_str(&self.music.artist);
                        }
                    }
                } else if tab == Tab::Home {
                    if let Some(forecast) = self.weather.forecast() {
                        name.push_str(&format!(", {}", forecast.temperature));
                    }
                } else if tab == Tab::Performance {
                    if let Some(line) = &self.metrics.game_line {
                        name.push_str(", ");
                        name.push_str(line);
                    }
                }
            }
            add(
                Action::Select(tab),
                name,
                b.left,
                b.top,
                b.right - b.left,
                b.bottom - b.top,
                None,
            );
        }
        let mut button = |action,
                          name: String,
                          r: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F,
                          volume| {
            if r.top >= 40. && !self.page_ready() {
                return;
            }
            add(
                action,
                name,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                volume,
            )
        };
        if matches!(self.tab.current, Tab::Home | Tab::System) {
            for (action, name) in [
                (Action::Mute, tr("Mudo da saída")),
                (Action::MicMute, tr("Mudo do microfone")),
            ] {
                button(
                    action,
                    name.into(),
                    render::volume_bounds(self.tab.current, action),
                    Some(self.current_volume(action)),
                );
            }
        }
        if self.tab.current == Tab::Home {
            if !self.batteries.levels.is_empty() {
                button(
                    Action::Batteries,
                    self.aliases.summary(&self.batteries.levels),
                    render::BATTERIES,
                    None,
                );
            }
            button(
                Action::Calendar,
                tr("Calendário e compromissos").into(),
                render::CALENDAR_AREA,
                None,
            );
        }
        if self.tab.current == Tab::Timers {
            let panel = self.timer_panel();
            for &(action, area) in panel.controls() {
                button(action, panel.label(action, Instant::now()), area, None);
            }
        }
        if self.tab.current == Tab::Weather {
            let mut description = tr("Escolher cidade").to_owned();
            for (title, detail) in self.weather.details() {
                description.push_str(&format!(", {title}, {detail}"));
            }
            button(
                Action::Weather,
                description,
                render::city_button(self.settings.city.is_empty()),
                None,
            );
        }
        if self.tab.current == Tab::Performance {
            button(
                Action::Charts,
                if self.metrics.charts {
                    tr("Voltar aos medidores")
                } else {
                    tr("Mostrar gráficos dos últimos 60 segundos")
                }
                .into(),
                render::CHART_BUTTON,
                None,
            );
        }
        if self.tab.current == Tab::Codex {
            button(
                Action::RefreshCodex,
                tr("Atualizar limites do Codex").into(),
                render::SETTINGS_BUTTON,
                None,
            );
        }
        if self.tab.current == Tab::System {
            button(
                Action::Settings,
                tr("Ajustes da Ilha").into(),
                render::SETTINGS_BUTTON,
                None,
            );
            let state = self.panel_connections();
            for (action, r) in render::CARDS {
                let label = match action {
                    Action::Wifi => format!("Wi-Fi, {}", state.wifi.label()),
                    Action::Bluetooth => format!("Bluetooth, {}", state.bluetooth.label()),
                    Action::Output => tr_format!(
                        "Saída, {}",
                        self.audio.as_ref().map_or("", |a| &a.output.name)
                    ),
                    Action::Input => tr_format!(
                        "Entrada, {}",
                        self.audio.as_ref().map_or("", |a| &a.input.name)
                    ),
                    Action::Alerts => tr_format!("Avisos, {}", self.alert_status.label()),
                    _ => tr("Mixer de áudio").into(),
                };
                button(action, label, r, None);
            }
        }
        if self.tab.current == Tab::Music && self.music.session != 0 {
            for ((action, r), (label, available)) in render::TRANSPORT.into_iter().zip([
                (tr("Faixa anterior"), self.music.previous),
                (
                    if self.music.playing {
                        tr("Pausar")
                    } else {
                        tr("Reproduzir")
                    },
                    self.music.toggle,
                ),
                (tr("Próxima faixa"), self.music.next),
            ]) {
                button(
                    action,
                    label.into(),
                    r,
                    if available {
                        None
                    } else {
                        Some(Volume::default())
                    },
                );
            }
        }
        controls
    }

    pub(super) fn accessible_menu(
        &self,
        menu: &Menu,
        frame: UiaRect,
        scale: f64,
    ) -> Vec<crate::accessibility::MenuControl> {
        use crate::accessibility::MenuControl;
        let shift =
            (self.visual.size.0 - render::PANEL.0) * 0.5 + 10.0 * (1.0 - self.menu_progress());
        let area = |x: f32, y: f32, width: f32, height: f32| UiaRect {
            left: frame.left + f64::from(x + shift) * scale,
            top: frame.top + f64::from(y) * scale,
            width: f64::from(width) * scale,
            height: f64::from(height) * scale,
        };
        let mut controls = vec![MenuControl {
            hit: Hit::Back,
            name: tr("Voltar").into(),
            target: None,
            rect: area(submenu::LEFT, 8.0, 44.0, 36.0),
            volume: None,
        }];
        let bottom = (menu.height() - submenu::FOOT).min(self.visual.size.1);
        if let Some(cal) = &menu.calendar {
            controls.extend(cal.controls().filter(|c| c.y + c.h <= bottom).map(|c| {
                let mut name = c.label;
                if c.id == cal.selected.day as usize {
                    for (time, title) in cal.appointments() {
                        name.push_str(&format!(", {time}, {title}"));
                    }
                }
                MenuControl {
                    hit: Hit::Calendar(c.id),
                    name,
                    target: None,
                    rect: area(c.x, c.y, c.w, c.h),
                    volume: None,
                }
            }));
        }
        let list_rows = if menu.timer_picker() {
            if let Some(start) = menu.rows.first() {
                for button in submenu::TIMER_BUTTONS {
                    let Some(row) = menu.rows.get(button.row) else {
                        continue;
                    };
                    if button.y + button.h > bottom {
                        continue;
                    }
                    let name = if button.row == 0 {
                        tr_format!("Iniciar, {} min, {}", start.label, start.detail)
                    } else {
                        tr_format!("{}, duração atual {} min", row.detail, start.label)
                    };
                    controls.push(MenuControl {
                        hit: Hit::Row(button.row),
                        name,
                        target: Some(row.target.clone()),
                        rect: area(button.x, button.y, button.w, button.h),
                        volume: None,
                    });
                }
            }
            &[][..]
        } else {
            menu.rows.as_slice()
        };
        let step = menu.row_step();
        for (i, row) in list_rows
            .iter()
            .enumerate()
            .skip((menu.scroll / step) as usize)
        {
            let cell = menu.row_bounds(i);
            if cell.y >= bottom {
                break;
            }
            let top = cell.y.max(submenu::LIST_TOP);
            let height = (cell.y + cell.h).min(bottom) - top;
            if height <= 0.0 {
                continue;
            }
            let name = if matches!(row.target, Target::Battery(..)) {
                tr_format!("{}, {}, renomear", row.label, row.detail)
            } else if row.target == Target::Info
                && !matches!(
                    menu.kind,
                    Action::Bluetooth | Action::Updates | Action::Support
                )
            {
                // Only static status text. The visual rows may include an SSID or a city.
                let status = match menu.kind {
                    Action::Batteries => tr("Sem baterias disponíveis"),
                    Action::RenameBattery => tr("Nome na Ilha. Enter salva, Esc cancela"),
                    Action::Wifi => submenu::radio_label(menu.kind, self.panel_connections().wifi),
                    Action::Weather if self.city_preview.as_ref().is_some_and(String::is_empty) => {
                        tr("Cidade inválida")
                    }
                    Action::Weather if self.settings.city.is_empty() => tr("Clima desativado"),
                    Action::Weather => tr("Cidade selecionada"),
                    Action::Input | Action::Output => tr("Nenhum dispositivo disponível"),
                    Action::Mixer => tr("Nenhuma sessão de áudio disponível"),
                    Action::Activities => tr("Iniciar com o Windows indisponível"),
                    _ => continue,
                };
                status.to_owned()
            } else if row.detail.is_empty() {
                row.label.clone()
            } else {
                format!("{}, {}", row.label, row.detail)
            };
            let name = if matches!(
                row.target,
                Target::AlertOption(_)
                    | Target::AlertSource(_)
                    | Target::Choice(0..=299)
                    | Target::Activity(_)
            ) {
                format!(
                    "{name}, {}",
                    if row.highlighted {
                        tr("marcado")
                    } else {
                        tr("desmarcado")
                    }
                )
            } else {
                name
            };
            let name = if matches!(row.target, Target::Choice(302)) {
                format!("{name}, {}, {}", menu.rows[0].detail, menu.rows[0].label)
            } else {
                name
            };
            match row.target {
                Target::Session(_) if row.volume.available => {
                    for (hit, label, x, width) in [
                        (
                            Hit::Level(i),
                            "Volume",
                            submenu::BAR_LEFT,
                            submenu::BAR_RIGHT - submenu::BAR_LEFT,
                        ),
                        (Hit::Mute(i), tr("Mudo"), 444.0, 24.0),
                    ] {
                        controls.push(MenuControl {
                            hit,
                            target: Some(row.target.clone()),
                            name: format!("{label}: {name}"),
                            rect: area(x, top, width, height),
                            volume: Some(row.volume),
                        });
                    }
                }
                Target::Info
                | Target::Device(_)
                | Target::Battery(..)
                | Target::ResetBattery
                | Target::Radio
                | Target::Refresh
                | Target::AlertOption(_)
                | Target::AlertSource(_)
                | Target::Recent(..)
                | Target::Page(_)
                | Target::Choice(_)
                | Target::Activity(_)
                | Target::AlertApps => {
                    controls.push(MenuControl {
                        hit: if row.target == Target::Info {
                            Hit::Detail(i)
                        } else {
                            Hit::Row(i)
                        },
                        target: Some(row.target.clone()),
                        name,
                        rect: area(cell.x, top, cell.w, height),
                        volume: None,
                    });
                }
                Target::Session(_) => {}
            }
        }
        let max_scroll = menu.max_scroll();
        if max_scroll > 0.0 && bottom > submenu::LIST_TOP {
            controls.push(MenuControl {
                hit: Hit::Scrollbar,
                name: tr_format!("Rolagem de {}", menu.title()),
                target: None,
                rect: area(
                    submenu::SCROLL_LEFT,
                    submenu::LIST_TOP,
                    submenu::RIGHT - submenu::SCROLL_LEFT,
                    bottom - submenu::LIST_TOP,
                ),
                // The UIA range bridge uses a normalized level for both sliders and scrollbars.
                volume: Some(Volume {
                    level: menu.scroll / max_scroll,
                    available: menu.drag.is_none(),
                    muted: false,
                }),
            });
        }
        if menu.height() - 10.0 <= self.visual.size.1 {
            controls.push(MenuControl {
                hit: Hit::Settings,
                name: menu.settings().into(),
                target: None,
                rect: area(
                    submenu::LEFT,
                    menu.height() - 43.0,
                    submenu::RIGHT - submenu::LEFT,
                    33.0,
                ),
                volume: None,
            });
        }
        controls.push(MenuControl {
            hit: Hit::Close,
            name: tr("Recolher ilha").into(),
            target: None,
            rect: area(440.0, 8.0, 42.0, 36.0),
            volume: None,
        });
        controls
    }

    pub(super) unsafe fn accessible_menu_action(
        &mut self,
        control: crate::accessibility::MenuControl,
        command: crate::accessibility::MenuCommand,
    ) {
        use crate::accessibility::MenuCommand;
        if let (Hit::Panel(action), MenuCommand::Invoke) = (control.hit, command) {
            if self.active_panel()
                && self.submenu.is_none()
                && self
                    .panel_controls(UiaRect::default(), 1.0)
                    .iter()
                    .any(|current| {
                        current.hit == control.hit && current.volume.is_none_or(|v| v.available)
                    })
            {
                self.perform(action);
            }
            return;
        }
        let Some(menu) = self.submenu.as_ref().filter(|menu| !menu.closing) else {
            return;
        };
        let hit = control.hit;
        if let Hit::Row(i) | Hit::Level(i) | Hit::Mute(i) = hit {
            if menu.rows.get(i).map(|row| &row.target) != control.target.as_ref() {
                return;
            }
        }
        match (hit, command) {
            (Hit::Scrollbar, MenuCommand::Level(level)) if (0.0..=1.0).contains(&level) => {
                self.scroll_menu_to(level * menu.max_scroll());
            }
            (Hit::Level(_), MenuCommand::Level(level)) if (0.0..=1.0).contains(&level) => {
                if let Some(Target::Session(id)) = &control.target {
                    self.set_menu_session_level(id, level);
                }
            }
            (
                Hit::Back
                | Hit::Close
                | Hit::Settings
                | Hit::Row(_)
                | Hit::Mute(_)
                | Hit::Calendar(_),
                MenuCommand::Invoke,
            ) => self.menu_action(hit),
            _ => {}
        }
    }

    unsafe fn menu_action(&mut self, hit: Hit) {
        let Some(menu) = self.submenu.as_ref() else {
            return;
        };
        let kind = menu.kind;
        match hit {
            Hit::Settings if kind == Action::Batteries => self.back_from_submenu(),
            Hit::Back | Hit::Settings if kind == Action::RenameBattery => {
                self.finish_name(hit == Hit::Settings);
            }
            Hit::Calendar(_) | Hit::Settings if kind == Action::Calendar => {
                if let Some(cal) = self.submenu.as_mut().and_then(|m| m.calendar.as_mut()) {
                    cal.today = Reading::now().0.date;
                    cal.select(if let Hit::Calendar(id) = hit { id } else { 0 });
                    self.dirty();
                }
            }
            Hit::Calendar(_) => {}
            Hit::Back | Hit::Settings if kind == Action::Traffic => self.show_page(Action::Wifi),
            Hit::Settings
                if matches!(
                    kind,
                    Action::DurationPicker | Action::FocusPicker | Action::Weather
                ) =>
            {
                self.back_from_submenu()
            }
            Hit::Settings if kind == Action::AlertApps => {
                let menu = self.submenu.as_mut().unwrap();
                menu.filter_apps = !menu.filter_apps;
                menu.scroll = 0.;
                menu.scroll_motion = None;
                let _ = KillTimer(Some(self.hwnd), TIMER_MENU_SCROLL);
                self.rebuild_submenu(true);
            }
            Hit::Settings if kind == Action::Settings => self.show_page(Action::Options),
            Hit::Back if kind == Action::Activities => self.show_page(Action::Options),
            Hit::Back | Hit::Settings if matches!(kind, Action::Updates | Action::Support) => {
                self.show_page(Action::Options)
            }
            Hit::Settings if kind == Action::Activities => {
                report(tr("Limpar indicador"), self.menu_command(198));
                self.rebuild_submenu(false);
            }
            Hit::Settings if kind == Action::MetricOrder => {
                report(
                    tr("Restaurar métricas"),
                    self.menu_command(extras::RESET_METRICS),
                );
                self.rebuild_submenu(false);
            }
            Hit::Back if kind == Action::MetricOrder => self.show_page(Action::Capsule),
            Hit::Settings | Hit::Back if matches!(kind, Action::MetricSlot(_)) => {
                self.show_page(Action::MetricOrder)
            }
            Hit::Settings if kind == Action::TabOrder => {
                report(tr("Restaurar abas"), self.menu_command(extras::RESET_TABS));
                self.rebuild_submenu(false);
            }
            Hit::Settings | Hit::Back if matches!(kind, Action::TabSlot(_)) => {
                self.show_page(Action::TabOrder)
            }
            Hit::Settings | Hit::Back
                if matches!(
                    kind,
                    Action::AudioStyle
                        | Action::Capsule
                        | Action::ClockStyle
                        | Action::Palette
                        | Action::TabOrder
                        | Action::TabVisibility
                        | Action::Integrations
                        | Action::Options
                ) =>
            {
                self.show_page(Action::Settings)
            }
            Hit::Settings if kind == Action::AlertHistory => {
                if self.history.entries().next().is_none() {
                    self.back_from_submenu();
                } else {
                    self.history.clear();
                    self.rebuild_submenu(true);
                }
            }
            Hit::Back if kind == Action::Alerts || menu.from_history => {
                self.show_page(Action::AlertHistory)
            }
            Hit::Back if kind == Action::AlertApps => self.show_page(Action::Alerts),
            Hit::Back => self.back_from_submenu(),
            Hit::Close => {
                report(tr("Recolher ilha"), self.toggle());
            }
            Hit::Panel(_) | Hit::Detail(_) => {}
            Hit::Settings if kind == Action::Alerts => {
                let command = if self.settings.alerts.whatsapp {
                    45
                } else {
                    46
                };
                report(tr("Teste de aviso"), self.menu_command(command));
            }
            Hit::Settings => self.open_settings(kind),
            Hit::Level(_) | Hit::Scrollbar => {}
            Hit::Row(i) | Hit::Mute(i) => {
                let Some(row) = menu.rows.get(i) else {
                    return;
                };
                match &row.target {
                    Target::Battery(id, _) => self.begin_name(*id),
                    Target::ResetBattery => self.reset_name(),
                    Target::Device(id) if !row.highlighted => {
                        if let Some(audio) = &mut self.audio {
                            if report(
                                tr("Seleção de dispositivo"),
                                audio.select(kind == Action::Input, id),
                            )
                            .is_some()
                            {
                                self.volume = audio.output.read();
                                self.mic = audio.input.read();
                                if self.shell {
                                    self.mic_watch.connect(audio, self.hwnd);
                                }
                                self.liquid[0] = Liquid::at(self.volume.level);
                                self.liquid[1] = Liquid::at(self.mic.level);
                                self.mute_swap = [None; 3];
                                if self.sessions_requested {
                                    self.sessions.connect(audio, self.hwnd);
                                    self.refresh_session_target();
                                }
                                self.rebuild_submenu(true);
                            } else {
                                self.open_settings(kind);
                            }
                        }
                    }
                    Target::Session(id) if hit == Hit::Mute(i) => {
                        if let Some(session) = self
                            .sessions
                            .entries
                            .iter_mut()
                            .find(|session| &session.id == id)
                        {
                            session.mute();
                            self.refresh_session_target();
                            self.rebuild_submenu(false);
                        }
                    }
                    Target::Page(page) => self.show_page(*page),
                    Target::Choice(command) | Target::Activity(command) => {
                        let command = *command;
                        report(tr("Ajustes da Ilha"), self.menu_command(command));
                        if matches!(kind, Action::DurationPicker | Action::FocusPicker)
                            && matches!(command, 301 | 308)
                        {
                            self.back_from_submenu();
                        } else if matches!(kind, Action::TabSlot(_)) {
                            self.show_page(Action::TabOrder);
                        } else if matches!(kind, Action::MetricSlot(_)) {
                            self.show_page(Action::MetricOrder);
                        } else {
                            self.rebuild_submenu(false);
                        }
                    }
                    Target::AlertApps => self.show_page(Action::AlertApps),
                    Target::Recent(id, _) => {
                        let id = id.clone();
                        self.show_page(Action::AlertApps);
                        if let Some(menu) = &mut self.submenu {
                            menu.first_app = Some(id);
                            self.rebuild_submenu(false);
                        }
                    }
                    Target::AlertSource(id) => {
                        self.settings
                            .rules
                            .set(&mut self.settings.alerts, id, !row.highlighted);
                        self.update_filters();
                        if self.shell {
                            report(tr("Salvar aplicativos"), self.settings.save());
                        }
                        self.rebuild_submenu(false);
                    }
                    Target::AlertOption(command) => {
                        report(tr("Notificações"), self.menu_command(*command));
                    }
                    Target::Radio => {
                        self.perform(kind);
                        self.rebuild_submenu(true);
                    }
                    Target::Refresh => {
                        self.request_bluetooth();
                        self.rebuild_submenu(true);
                    }
                    _ => {}
                }
            }
        }
    }
}

fn battery_samples() -> Vec<system::BluetoothDeviceInfo> {
    [
        (
            "Fones Bluetooth com cancelamento de ruído e microfone integrado",
            true,
            Some(0),
        ),
        ("Teclado sem fio", true, Some(100)),
        ("Caixa de som", true, None),
        ("Mouse sem fio", false, Some(63)),
    ]
    .into_iter()
    .enumerate()
    .map(
        |(i, (name, connected, battery))| system::BluetoothDeviceInfo {
            id: i as u64 + 51,
            bluetooth: true,
            kind: [
                system::peripherals::Kind::Audio,
                system::peripherals::Kind::Keyboard,
                system::peripherals::Kind::Speaker,
                system::peripherals::Kind::Mouse,
            ][i],
            name: name.into(),
            connected,
            paired: true,
            battery,
        },
    )
    .collect()
}

pub(super) unsafe fn portable_previews(dir: &std::path::Path) -> Result<()> {
    let hwnd = create_window()?;
    let result = (|| {
        let mut app = App::new(hwnd, false)?;
        app.visual_fixture = true;
        app.codex_installed = false;
        app.animate_controls = false;
        app.state.interaction = true;
        app.reconcile(false)?;
        for (label, kind) in [
            ("settings", Action::Settings),
            ("visibility", Action::TabVisibility),
            ("integrations", Action::Integrations),
            ("options", Action::Options),
            ("updates", Action::Updates),
            ("support", Action::Support),
        ] {
            app.show_page(kind);
            diagnostics::menu_export(dir, label, app.submenu.as_ref().unwrap())?;
        }
        use crate::updates::Status;
        for (label, status) in [
            ("updates-private", Status::Inaccessible),
            ("updates-empty", Status::NoRelease),
            ("updates-manual", Status::Manual("1.0.1".into())),
        ] {
            app.updates.status = status;
            app.show_page(Action::Updates);
            diagnostics::menu_export(dir, label, app.submenu.as_ref().unwrap())?;
        }
        Ok(())
    })();
    let _ = DestroyWindow(hwnd);
    result
}

pub(super) unsafe fn battery_previews(dir: &std::path::Path) -> Result<()> {
    let hwnd = create_window()?;
    let result = (|| {
        let mut app = App::new(hwnd, false)?;
        app.visual_fixture = true;
        app.connections.bluetooth = RadioStatus::On;
        app.bluetooth_devices = Some(Ok(battery_samples()));
        app.aliases.save(51, "Fones do PC", None)?;
        let mut menu = Menu::new(Action::Bluetooth);
        menu.set_rows(app.radio_rows(Action::Bluetooth));
        menu.scroll = menu.row_step() * 2.;
        diagnostics::menu_export(dir, "bluetooth", &menu)?;
        let mut list = Menu::new(Action::Batteries);
        let mut sample = diagnostics::battery_samples();
        app.aliases.save(1, "Mouse do PC", None)?;
        app.aliases.save(2, "Teclado", None)?;
        list.set_rows(app.aliases.rows(&sample[..2]));
        diagnostics::menu_export(dir, "nomes", &list)?;
        sample[2].id = 51;
        list.set_rows(app.aliases.rows(&sample));
        list.hover = Some(Hit::Row(1));
        diagnostics::menu_export(dir, "lista", &list)
    })();
    let _ = DestroyWindow(hwnd);
    result
}

pub(super) unsafe fn tool_previews(dir: &std::path::Path) -> Result<()> {
    let hwnd = create_window()?;
    let result = (|| {
        let mut app = App::new(hwnd, false)?;
        app.visual_fixture = true;
        app.settings = Default::default();
        app.connections.bluetooth = RadioStatus::On;
        app.connections.wifi = RadioStatus::Connected;
        app.bluetooth_devices = Some(Ok(vec![system::BluetoothDeviceInfo {
            id: 51,
            kind: system::peripherals::Kind::Audio,
            bluetooth: true,
            name: "Fones de teste".into(),
            connected: true,
            paired: true,
            battery: Some(84),
        }]));
        for (label, kind) in [
            ("focus", Action::FocusPicker),
            ("city", Action::Weather),
            ("battery", Action::Bluetooth),
            ("wifi-traffic", Action::Wifi),
            ("duration", Action::DurationPicker),
        ] {
            let mut menu = Menu::new(kind);
            menu.set_rows(match kind {
                Action::Weather => app.weather_rows(),
                Action::Bluetooth | Action::Wifi => app.radio_rows(kind),
                _ => app.timer_rows(kind),
            });
            diagnostics::menu_export(dir, label, &menu)?;
        }
        let mut palette = Menu::new(Action::Palette);
        palette.set_rows(
            extras::Preferences {
                accent: 5,
                ..Default::default()
            }
            .rows(Action::Palette),
        );
        palette.hover = Some(Hit::Row(1));
        diagnostics::menu_export(dir, "palette-hover", &palette)?;
        palette.pressed = palette.hover;
        diagnostics::menu_export(dir, "palette-pressed", &palette)?;
        for (label, kind) in [
            ("duration", Action::DurationPicker),
            ("focus", Action::FocusPicker),
        ] {
            let mut menu = Menu::new(kind);
            for (limit, minutes) in [("min", 1), ("max", 1440)] {
                if kind == Action::FocusPicker {
                    app.focus_minutes = minutes;
                } else {
                    app.minutes = minutes;
                }
                menu.set_rows(app.timer_rows(kind));
                diagnostics::menu_export(dir, &format!("{label}-{limit}"), &menu)?;
            }
            menu.hover = Some(Hit::Row(2));
            diagnostics::menu_export(dir, &format!("{label}-hover"), &menu)?;
            menu.hover = Some(Hit::Row(0));
            menu.pressed = menu.hover;
            diagnostics::menu_export(dir, &format!("{label}-pressed"), &menu)?;
        }
        app.bluetooth_devices = Some(Ok(battery_samples()));
        let mut bluetooth = Menu::new(Action::Bluetooth);
        bluetooth.set_rows(app.radio_rows(Action::Bluetooth));
        bluetooth.scroll = 2. * bluetooth.row_step();
        diagnostics::menu_export(dir, "battery-range", &bluetooth)?;
        bluetooth.hover = Some(Hit::Row(2));
        diagnostics::menu_export(dir, "battery-long", &bluetooth)?;
        let mut apps = Menu::new(Action::AlertApps);
        apps.set_rows(
            ["trabalho", "pessoal"]
                .map(|suffix| {
                    let id = format!("exemplo.notificacoes.cliente.versao.desktop.{suffix}");
                    let mut row = Row::alert_source(&id, "Mensagens", "Permitido por padrão", true);
                    row.highlighted = true;
                    row
                })
                .into(),
        );
        apps.hover = Some(Hit::Row(1));
        diagnostics::menu_export(dir, "apps-detail", &apps)?;
        Ok(())
    })();
    let _ = DestroyWindow(hwnd);
    result
}

pub(super) unsafe fn verify() -> Result<()> {
    let hwnd = create_window()?;
    let result = (|| {
        let mut app = App::new(hwnd, false)?;
        app.visual_fixture = true;
        app.audio = None;
        app.radios = None;
        app.state.interaction = true;
        app.animate_controls = false;
        app.reconcile(false)?;
        app.perform(Action::Select(Tab::System));
        app.paint()?;
        let foreground = GetForegroundWindow();
        let press = |x: f32, y: f32, scale: f32| {
            LPARAM(((x * scale) as u16 as isize) | (((y * scale) as u16 as isize) << 16))
        };
        let click = |app: &mut App, x, y| -> Result<()> {
            let point = press(x, y, app.scale());
            app.pointer(WM_LBUTTONDOWN, point)?;
            app.pointer(WM_LBUTTONUP, point)
        };
        macro_rules! check {
            ($ok:expr) => {
                let passed = $ok;
                if !passed {
                    return Err(Error::new(
                        E_FAIL,
                        concat!("Prova de submenu falhou na linha ", line!()),
                    ));
                }
            };
        }
        let uia_input = |app: &mut App, hit, percent| -> Result<()> {
            use crate::accessibility::MENU_COMMAND;
            app.accessible.verify_menu_input(hwnd, hit, percent)?;
            let mut msg = MSG::default();
            check!(
                PeekMessageW(&mut msg, Some(hwnd), MENU_COMMAND, MENU_COMMAND, PM_REMOVE).as_bool()
            );
            check!(app.handle(msg.message, msg.wParam, msg.lParam)?);
            app.paint()
        };
        // No shell, access prompt, listener, or profile write in this diagnostic.
        app.settings.extras = Default::default();
        app.codex.panel.limits = Some(crate::codex::Limits {
            primary: Some(crate::codex::Window {
                remaining: 87,
                minutes: 300,
                reset: None,
            }),
            secondary: None,
        });
        app.codex.panel.received = true;
        app.settings.modes.0[Tab::Codex.index()] = crate::navigation::Mode::Show;
        app.presence_changed(false);
        check!(
            app.layout().contains(Tab::Codex)
                && app.codex.panel.limits.is_none()
                && !app.codex.panel.received
        );
        check!(!app.codex_summary().contains("87%") && app.codex.panel.absent);
        app.settings.modes = Default::default();
        app.apply_visibility();
        app.paint()?;
        let layout = app.layout();
        check!(
            layout.tabs().len() == 6
                && app.hit_tab(135., 22.).is_none()
                && app.hit_tab(365., 22.).is_none()
        );
        for (i, t) in layout.tabs().iter().enumerate() {
            let x = render::tab_center(Tab::ALL[i]).0 + layout.offset();
            check!(app.panel_hit(x, 22.) == Some(Action::Select(*t)));
            let controls = app.panel_controls(UiaRect::default(), 1.5);
            let node = &controls[i];
            check!(
                node.hit == Hit::Panel(Action::Select(*t))
                    && (node.rect.left + node.rect.width * 0.5 - f64::from(x) * 1.5).abs() < 0.1
            );
            check!(!controls
                .iter()
                .any(|c| c.hit == Hit::Panel(Action::Select(Tab::Codex))));
        }
        app.perform(Action::Select(Tab::Codex));
        check!(app.tab.current == Tab::System);
        app.presence_changed(true);
        check!(
            app.layout().contains(Tab::Codex)
                && !app.codex.panel.absent
                && app.codex.panel.limits.is_none()
        );
        println!("Detecção simulada · Codex ausente e instalado, seis abas centradas e áreas UIA em 150%.");
        app.settings.city.clear();
        app.perform(Action::Select(Tab::Home));
        app.paint()?;
        check!(app.panel_hit(74., 146.).is_none());
        app.batteries.levels = diagnostics::battery_samples();
        app.paint()?;
        check!(app.panel_hit(74., 146.) == Some(Action::Batteries));
        click(&mut app, 74., 146.)?;
        app.paint()?;
        check!(app
            .submenu
            .as_ref()
            .is_some_and(|m| m.kind == Action::Batteries && m.rows.len() == 5));
        let finish = |app: &mut App, name: &str, key| -> Result<()> {
            app.verify_editor(name, key)?;
            let mut msg = MSG::default();
            check!(PeekMessageW(
                &mut msg,
                Some(hwnd),
                battery_names::FINISH,
                battery_names::FINISH,
                PM_REMOVE
            )
            .as_bool());
            check!(app.handle(msg.message, msg.wParam, msg.lParam)?);
            app.paint()?;
            check!(
                app.editor.is_none()
                    && app
                        .submenu
                        .as_ref()
                        .is_some_and(|m| m.kind == Action::Batteries)
            );
            Ok(())
        };
        click(&mut app, 395., 76.)?;
        app.paint()?;
        finish(&mut app, "Meu mouse", VK_RETURN)?;
        check!(app.submenu.as_ref().unwrap().rows[0].label == "Meu mouse");
        uia_input(&mut app, Hit::Row(0), None)?;
        finish(&mut app, "Descartar", VK_ESCAPE)?;
        check!(app.submenu.as_ref().unwrap().rows[0].label == "Meu mouse");
        click(&mut app, 395., 76.)?;
        app.paint()?;
        click(&mut app, 180., 122.)?;
        app.paint()?;
        check!(app.editor.is_none() && app.submenu.as_ref().unwrap().rows[0].label == "RS7");
        click(&mut app, 395., 122.)?;
        app.batteries.levels.swap(0, 1);
        finish(&mut app, "Meu teclado", VK_RETURN)?;
        check!(app.submenu.as_ref().unwrap().rows[0].label == "Meu teclado");
        check!(app.submenu.as_ref().unwrap().rows[1].label == "RS7");
        click(&mut app, 395., 76.)?;
        let removed = app.batteries.levels.remove(0);
        finish(&mut app, "Outro nome", VK_RETURN)?;
        check!(app.submenu.as_ref().unwrap().rows[0].label == "RS7");
        app.batteries.levels.insert(0, removed);
        app.rebuild_submenu(false);
        check!(app.submenu.as_ref().unwrap().rows[0].label == "Outro nome");
        click(&mut app, 395., 76.)?;
        app.paint()?;
        click(&mut app, 172., 175.)?;
        app.paint()?;
        check!(app.editor.is_none() && app.submenu.as_ref().unwrap().rows[0].label == "Outro nome");
        uia_input(&mut app, Hit::Back, None)?;
        check!(app.submenu.is_none());
        app.batteries.levels.clear();
        println!("Baterias · lista, campo de edição, Enter, Esc, salvar, restaurar, reordenação e reconexão simulada passaram.");
        app.paint()?;
        click(&mut app, 350., 125.)?;
        app.paint()?;
        let month = app
            .submenu
            .as_ref()
            .unwrap()
            .calendar
            .as_ref()
            .unwrap()
            .selected
            .month;
        uia_input(&mut app, Hit::Calendar(33), None)?;
        check!(
            app.submenu
                .as_ref()
                .unwrap()
                .calendar
                .as_ref()
                .unwrap()
                .selected
                .month
                == month % 12 + 1
        );
        uia_input(&mut app, Hit::Calendar(12), None)?;
        check!(
            app.submenu
                .as_ref()
                .unwrap()
                .calendar
                .as_ref()
                .unwrap()
                .selected
                .day
                == 12
        );
        click(&mut app, 33., 70.)?;
        check!(
            app.submenu
                .as_ref()
                .unwrap()
                .calendar
                .as_ref()
                .unwrap()
                .selected
                .month
                == month
        );
        click(&mut app, 250., 280.)?;
        check!(
            app.submenu
                .as_ref()
                .unwrap()
                .calendar
                .as_ref()
                .unwrap()
                .selected
                == Reading::now().0.date
        );
        click(&mut app, 39., 26.)?;
        app.paint()?;
        check!(app.panel_hit(430., 22.).is_none());
        app.weather = crate::weather::Watch::demo();
        app.settings.city = "Curitiba, PR".into();
        app.paint()?;
        check!(app.panel_hit(430., 22.) == Some(Action::Select(Tab::Weather)));
        app.weather = Default::default();
        app.settings.city.clear();
        let (x, y) = render::tab_center(Tab::Weather);
        click(&mut app, x, y)?;
        app.paint()?;
        check!(app.tab.current == Tab::Weather && app.submenu.is_none());
        app.accessible.verify_panel(Tab::ALL.len() + 1)?;
        click(&mut app, 250., 140.)?;
        check!(app
            .submenu
            .as_ref()
            .is_some_and(|m| m.kind == Action::Weather));
        app.city_preview = Some(String::new());
        app.rebuild_submenu(false);
        app.paint()?;
        app.accessible.verify_panel(5)?;
        check!(app
            .accessible_menu(app.submenu.as_ref().unwrap(), UiaRect::default(), 1.)
            .iter()
            .any(|c| c.hit == Hit::Detail(0) && c.name == "Cidade inválida"));
        app.city_preview = Some("Curitiba, PR".into());
        app.rebuild_submenu(false);
        click(&mut app, 125., 72.)?;
        check!(app.settings.city == "Curitiba, PR");
        check!(app.submenu.as_ref().is_some_and(|m| m.max_scroll() == 0.));
        let controls = app.accessible_menu(app.submenu.as_ref().unwrap(), UiaRect::default(), 1.);
        check!(controls
            .iter()
            .any(|c| c.hit == Hit::Detail(0) && c.name == "Cidade selecionada"));
        check!(controls.iter().all(|c| !c.name.contains("Curitiba")));
        click(&mut app, 39., 26.)?;
        app.paint()?;
        check!(app.panel_hit(250., 140.).is_none());
        click(&mut app, 430., 22.)?;
        app.paint()?;
        check!(app
            .submenu
            .as_ref()
            .is_some_and(|m| m.kind == Action::Weather));
        app.weather_command(322)?;
        check!(app.settings.city.is_empty());
        click(&mut app, 39., 26.)?;
        app.paint()?;
        let (x, y) = render::tab_center(Tab::Timers);
        click(&mut app, x, y)?;
        app.paint()?;
        check!(app.tab.current == Tab::Timers && app.submenu.is_none());
        app.accessible.verify_panel(Tab::ALL.len() + 3)?;
        click(&mut app, 90., 98.)?;
        app.paint()?;
        app.accessible.verify_panel(Tab::ALL.len() + 2)?;
        check!(app.countdown.running() && app.countdown.limit().is_none());
        click(&mut app, 345., 105.)?;
        check!(!app.countdown.running() && app.countdown.active());
        click(&mut app, 345., 105.)?;
        click(&mut app, 435., 105.)?;
        check!(!app.countdown.active());
        click(&mut app, 250., 98.)?;
        check!(app
            .submenu
            .as_ref()
            .is_some_and(|m| m.kind == Action::DurationPicker && m.max_scroll() == 0.));
        // Hit testing uses the last painted silhouette. Present the taller picker first.
        app.paint()?;
        let verify_picker = |app: &App, minutes: u32| -> Result<()> {
            let menu = app.submenu.as_ref().unwrap();
            app.accessible.verify_panel(8)?;
            let controls = app.accessible_menu(menu, UiaRect::default(), 1.);
            let expected = [
                (4, 60., 108., "Subtrair 5 minutos"),
                (2, 122., 108., "Subtrair 1 minuto"),
                (1, 378., 108., "Adicionar 1 minuto"),
                (3, 440., 108., "Adicionar 5 minutos"),
                (0, 250., 205., "Iniciar"),
            ];
            for (control, (row, x, y, label)) in controls[1..6].iter().zip(expected) {
                check!(control.hit == Hit::Row(row));
                check!(
                    control.name.starts_with(label)
                        && control.name.contains(&format!("{minutes} min"))
                );
                check!(control.target.as_ref() == Some(&menu.rows[row].target));
                let area = control.rect;
                check!(area.left + area.width * 0.5 == x && area.top + area.height * 0.5 == y);
                check!(app.menu_hit(x as f32, y as f32) == Some(control.hit));
                check!(app
                    .menu_hit(area.left as f32 + 1., area.top as f32 + 1.)
                    .is_none());
            }
            for (x, y) in [
                (91., 108.),
                (250., 108.),
                (250., 162.),
                (409., 108.),
                (250., 228.),
            ] {
                check!(app.menu_hit(x, y).is_none());
            }
            Ok(())
        };
        verify_picker(&app, 5)?;
        click(&mut app, 440., 108.)?;
        check!(app.minutes == 10);
        click(&mut app, 60., 108.)?;
        check!(app.minutes == 5);
        click(&mut app, 60., 108.)?;
        click(&mut app, 122., 108.)?;
        app.paint()?;
        verify_picker(&app, 1)?;
        uia_input(&mut app, Hit::Row(3), None)?;
        uia_input(&mut app, Hit::Row(2), None)?;
        click(&mut app, 378., 108.)?;
        check!(app.minutes == 6 && !app.countdown.active());
        click(&mut app, 250., 205.)?;
        check!(app.countdown.limit() == Some(Duration::from_secs(360)));
        check!(app.submenu.is_none());
        app.paint()?;
        click(&mut app, 435., 105.)?;
        click(&mut app, 410., 98.)?;
        app.paint()?;
        verify_picker(&app, 25)?;
        app.focus_minutes = 1439;
        app.rebuild_submenu(false);
        app.paint()?;
        uia_input(&mut app, Hit::Row(3), None)?;
        uia_input(&mut app, Hit::Row(1), None)?;
        check!(app.focus_minutes == 1440 && !app.countdown.active());
        verify_picker(&app, 1440)?;
        app.focus_minutes = 25;
        app.rebuild_submenu(false);
        app.paint()?;
        uia_input(&mut app, Hit::Row(0), None)?;
        check!(app.focusing() && app.focus_minutes == 25);
        app.paint()?;
        click(&mut app, 345., 105.)?;
        check!(!app.focusing());
        click(&mut app, 345., 105.)?;
        check!(app.focusing());
        app.state.interaction = false;
        app.reconcile(false)?;
        app.enqueue(Alert::demo(Kind::Message))?;
        app.volume = MEDIA_FIXTURE_VOLUME;
        app.volume_notice(Volume {
            level: 0.2,
            ..MEDIA_FIXTURE_VOLUME
        })?;
        check!(app.target == View::Compact && !app.state.notice);
        app.enqueue(Alert::local(Local::Heat, "Alerta térmico", "Teste"))?;
        check!(app.target == View::Notice);
        app.stop_notice();
        app.metrics.pinned = true;
        app.state.interaction = true;
        app.reconcile(false)?;
        app.tick_countdown(Instant::now() + Duration::from_secs(1501))?;
        check!(!app.focusing() && app.timer_notice.is_some());
        app.state.interaction = false;
        app.reconcile(false)?;
        check!(
            app.target == View::Notice
                && app
                    .alert
                    .as_ref()
                    .is_some_and(|a| a.item.local == Some(Local::Timer))
        );
        app.stop_notice();
        app.metrics.pinned = false;
        app.state.interaction = true;
        app.reconcile(false)?;
        app.perform(Action::Select(Tab::System));
        app.open_submenu(Action::Wifi);
        app.show_page(Action::Traffic);
        app.paint()?;
        check!(app
            .submenu
            .as_ref()
            .is_some_and(|m| m.traffic.history.len() == 1));
        click(&mut app, 39., 26.)?;
        check!(app
            .submenu
            .as_ref()
            .is_some_and(|m| m.kind == Action::Wifi && m.traffic.history.is_empty()));
        click(&mut app, 39., 26.)?;
        app.paint()?;
        check!(foreground == GetForegroundWindow());
        println!("Calendário, cidade simulada, cronômetro, duração, concentração, filtro de avisos, fim após painel fixado e rede sob demanda passaram.");
        click(&mut app, 434., 22.)?;
        app.paint()?;
        check!(app
            .submenu
            .as_ref()
            .is_some_and(|m| m.kind == Action::Settings));
        app.accessible.verify_panel(10)?;
        check!(app.submenu.as_ref().unwrap().max_scroll() == 0.);
        uia_input(&mut app, Hit::Row(6), None)?;
        check!(app.submenu.as_ref().unwrap().kind == Action::Integrations);
        app.accessible.verify_panel(8)?;
        check!(app.submenu.as_ref().unwrap().max_scroll() == 0.);
        click(&mut app, 38., 26.)?;
        app.paint()?;
        uia_input(&mut app, Hit::Row(5), None)?;
        check!(app.submenu.as_ref().unwrap().kind == Action::TabVisibility);
        app.accessible.verify_panel(10)?;
        for expected in [
            crate::navigation::Mode::Show,
            crate::navigation::Mode::Hide,
            crate::navigation::Mode::Auto,
        ] {
            uia_input(&mut app, Hit::Row(Tab::Codex.index()), None)?;
            check!(app.settings.modes.0[Tab::Codex.index()] == expected);
            check!(
                app.layout().contains(Tab::Codex) == (expected != crate::navigation::Mode::Hide)
            );
        }
        click(&mut app, 38., 26.)?;
        click(&mut app, 110., 181.)?;
        check!(app.submenu.as_ref().unwrap().kind == Action::Capsule);
        app.paint()?;
        app.accessible.verify_panel(8)?;
        uia_input(&mut app, Hit::Scrollbar, Some(100.))?;
        let capsule = app.submenu.as_ref().unwrap();
        check!(capsule.scroll == capsule.max_scroll() && capsule.scroll > 0.);
        check!(app
            .accessible_menu(capsule, UiaRect::default(), 1.)
            .iter()
            .any(|c| c.hit == Hit::Row(capsule.rows.len() - 1)));
        uia_input(&mut app, Hit::Scrollbar, Some(0.))?;
        check!(app.submenu.as_ref().unwrap().scroll == 0.);
        click(&mut app, 440., 122.)?;
        check!(!app.settings.extras.capsule.visible[0]);
        click(&mut app, 440., 122.)?;
        click(&mut app, 110., 76.)?;
        click(&mut app, 110., 76.)?;
        click(&mut app, 110., 218.)?;
        check!(app.settings.extras.capsule.order == [4, 1, 2, 3, 0]);
        click(&mut app, 110., 269.)?;
        check!(app.settings.extras.capsule == extras::Capsule::default());
        click(&mut app, 38., 26.)?;
        click(&mut app, 38., 26.)?;
        for (y, kind) in [
            (70., Action::AudioStyle),
            (97., Action::Palette),
            (125., Action::ClockStyle),
        ] {
            click(&mut app, 170., y)?;
            check!(app.submenu.as_ref().is_some_and(|m| m.kind == kind));
            if kind == Action::Palette {
                app.paint()?;
                app.accessible.verify_panel(9)?;
                let menu = app.submenu.as_ref().unwrap();
                check!(menu.max_scroll() == 0.);
                let controls = app.accessible_menu(menu, UiaRect::default(), 1.25);
                check!(!controls.iter().any(|c| c.hit == Hit::Scrollbar));
                for i in 0..6 {
                    let cell = menu.row_bounds(i);
                    check!(controls.iter().any(|c| {
                        c.hit == Hit::Row(i)
                            && c.target == Some(Target::Choice(120 + i as u32))
                            && c.rect.left == f64::from(cell.x) * 1.25
                            && c.rect.top == f64::from(cell.y) * 1.25
                            && c.rect.width == f64::from(cell.w) * 1.25
                            && c.rect.height == f64::from(cell.h) * 1.25
                    }));
                }
                uia_input(&mut app, Hit::Row(5), None)?;
                check!(app.settings.extras.accent == 5);
                click(&mut app, 250., 128.)?;
            } else {
                click(&mut app, 100., 122.)?;
            }
            app.paint()?;
            check!(app.submenu.as_ref().unwrap().rows[1].highlighted);
            click(&mut app, 38., 26.)?;
        }
        let prefs = app.settings.extras;
        check!([prefs.bars, prefs.clock, prefs.accent] == [1, 1, 1]);
        click(&mut app, 110., 153.)?;
        app.paint()?;
        app.accessible.verify_panel(10)?;
        check!(app.submenu.as_ref().unwrap().max_scroll() == 0.0);
        click(&mut app, 110., 76.)?;
        app.paint()?;
        app.accessible.verify_panel(10)?;
        click(&mut app, 110., 235.)?;
        check!(app.settings.extras.order[0] == Tab::Weather);
        click(&mut app, 110., 235.)?;
        check!(app.submenu.as_ref().unwrap().kind == Action::TabSlot(6));
        click(&mut app, 110., 76.)?;
        check!(app.settings.extras.order[6] == Tab::Home);
        click(&mut app, 110., 269.)?;
        check!(app.settings.extras.order == Tab::ALL);
        click(&mut app, 38., 26.)?;
        click(&mut app, 110., 269.)?;
        app.paint()?;
        check!(app.submenu.as_ref().unwrap().kind == Action::Options);
        for _ in 0..4 {
            uia_input(&mut app, Hit::Row(1), None)?;
        }
        check!(app.settings.profile == options::Profile::Auto);
        for _ in 0..3 {
            uia_input(&mut app, Hit::Row(3), None)?;
        }
        for _ in 0..4 {
            uia_input(&mut app, Hit::Row(4), None)?;
        }
        check!(app.settings.display == super::displays::Mode::Primary);
        check!(app.settings.destination == super::displays::Destination::Smart);
        for (i, kind) in [(5, Action::Updates), (6, Action::Support)] {
            uia_input(&mut app, Hit::Row(i), None)?;
            check!(app.submenu.as_ref().unwrap().kind == kind);
            if i == 5 {
                for _ in 0..3 {
                    uia_input(&mut app, Hit::Row(1), None)?;
                }
                check!(app.settings.channel == crate::updates::Channel::Stable);
                check!(matches!(app.updates.status, crate::updates::Status::Idle));
            }
            uia_input(&mut app, Hit::Back, None)?;
            check!(app.submenu.as_ref().unwrap().kind == Action::Options);
        }
        for (label, row) in [
            ("Português (Brasil)", "Idioma"),
            ("English", "Language"),
            ("Português (Brasil)", "Idioma"),
        ] {
            if crate::i18n::english() {
                uia_input(&mut app, Hit::Row(2), None)?;
            }
            uia_input(&mut app, Hit::Row(2), None)?;
            let language = &app.submenu.as_ref().unwrap().rows[2];
            check!(language.label == row && language.detail == label);
        }
        uia_input(&mut app, Hit::Row(0), None)?;
        check!(app.submenu.as_ref().unwrap().kind == Action::Activities);
        click(&mut app, 450., 76.)?;
        check!(!app.settings.extras.codex);
        click(&mut app, 450., 76.)?;
        check!(app.settings.extras.codex);
        click(&mut app, 38., 26.)?;
        click(&mut app, 38., 26.)?;
        click(&mut app, 38., 26.)?;
        check!(app.submenu.is_none());
        app.settings.extras = Default::default();
        app.paint()?;
        println!("Ajustes internos · estilos, seleção, ordem, restauração, atividade do Codex, retorno e acessibilidade passaram.");

        use notifications::Source;
        app.settings.alerts = Default::default();
        app.settings.rules = Default::default();
        app.catalog.add(
            (0..8).map(|i| Source::identify(&format!("demo.{i}"), &format!("App {i}")).unwrap()),
        );
        click(&mut app, 455.0, 118.0)?;
        app.paint()?;
        check!(app
            .submenu
            .as_ref()
            .is_some_and(|m| m.kind == Action::AlertHistory && m.rows.len() == 1));
        app.accessible.verify_panel(4)?;
        click(&mut app, 120., 75.)?;
        app.paint()?;
        check!(app
            .submenu
            .as_ref()
            .is_some_and(|m| m.kind == Action::Alerts && m.rows.len() == 4));
        app.accessible.verify_panel(7)?;
        click(&mut app, 455., 75.)?;
        app.alert_status = notifications::Status::Poll;
        app.refresh_alert_controls();
        check!(app.submenu.as_ref().unwrap().rows[0]
            .detail
            .contains("Ativas"));
        app.metrics.pinned = true;
        check!(app.suspended() && !app.listener_paused());
        let mut recent = Alert::demo(Kind::Message);
        recent.detail = "Privado".into();
        app.history.record(&recent, Reading::now().0);
        app.enqueue(recent)?;
        check!(!app.state.notice);
        app.metrics.pinned = false;
        click(&mut app, 38., 26.)?;
        app.paint()?;
        app.accessible.verify_panel(5)?;
        check!(app
            .submenu
            .as_ref()
            .is_some_and(|m| m.kind == Action::AlertHistory
                && m.rows.len() == 2
                && !m.rows[1].detail.contains("Privado")));
        click(&mut app, 140., 121.)?;
        check!(app
            .submenu
            .as_ref()
            .is_some_and(|m| m.kind == Action::AlertApps
                && m.rows[0].target == Target::AlertSource(Source::Whatsapp.id().into())));
        click(&mut app, 38., 26.)?;
        check!(app.submenu.as_ref().unwrap().kind == Action::AlertHistory);
        click(&mut app, 200., 177.)?;
        check!(app.history.entries().next().is_none());
        click(&mut app, 120., 75.)?;
        app.paint()?;
        check!(app.submenu.as_ref().unwrap().kind == Action::Alerts);
        println!("Histórico temporário · vazio, fixação, privacidade, acessibilidade, atalho de origem e limpeza passaram.");
        click(&mut app, 455., 167.)?;
        click(&mut app, 455., 213.)?;
        let opts = app.settings.alerts;
        check!(opts.enabled && !opts.new_apps && opts.preview);
        click(&mut app, 455., 121.)?;
        app.paint()?;
        check!(app
            .submenu
            .as_ref()
            .is_some_and(|m| m.kind == Action::AlertApps
                && m.rows.len() == 10
                && m.max_scroll() > 0.));
        for y in [75., 121., 167.] {
            click(&mut app, 455., y)?;
            app.paint()?;
        }
        let opts = app.settings.alerts;
        check!(
            !opts.codex
                && !opts.whatsapp
                && app.settings.rules.allows(opts, "demo.0")
                && !app.settings.rules.allows(opts, "demo.1")
        );
        app.menu_scroll(200., 110., -120);
        app.paint()?;
        check!(app.submenu.as_ref().unwrap().scroll > 0.);
        click(&mut app, 255., 269.)?;
        app.paint()?;
        check!(app
            .submenu
            .as_ref()
            .is_some_and(|m| m.rows.len() == 3 && m.filter_apps && m.scroll == 0.));
        click(&mut app, 38., 26.)?;
        app.paint()?;
        check!(app.submenu.as_ref().unwrap().kind == Action::Alerts);
        app.music = diagnostics::sample_music();
        app.music.source = "msedge.exe".into();
        click(&mut app, 255.0, 269.0)?;
        app.paint()?;
        check!(
            app.target == View::Notice
                && app
                    .alert
                    .as_ref()
                    .is_some_and(|a| a.item.kind == Kind::Complete)
        );
        app.notice_deadline = Some(Instant::now());
        app.timer(TIMER_NOTICE)?;
        check!(app.target == View::Compact && app.music.playing && app.submenu.is_none());
        app.settings.alerts.new_apps = true;
        for (id, x, y) in [("sample.generic", 290., 43.), ("sample.body", 122., 22.)] {
            let mut alert = Alert::demo(Kind::Other);
            alert.source = Source::identify(id, "Áudio").unwrap();
            app.enqueue(alert)?;
            app.paint()?;
            check!(app.target == View::Notice);
            click(&mut app, x, y)?;
            app.paint()?;
            check!(app
                .submenu
                .as_ref()
                .is_some_and(|m| m.kind == Action::AlertApps
                    && m.rows[0].target == Target::AlertSource(id.into())));
            click(&mut app, 455., 75.)?;
            check!(!app.settings.rules.allows(app.settings.alerts, id));
            click(&mut app, 461., 26.)?;
            app.paint()?;
            check!(app.target == View::Compact && app.submenu.is_none());
        }
        check!(GetForegroundWindow() == foreground);
        app.animate_controls = true;
        app.enqueue(Alert::demo(Kind::Attention))?;
        app.paint()?;
        check!(app.animation.is_some());
        click(&mut app, 65., 16.)?;
        check!(
            app.tab.current == Tab::System
                && app
                    .submenu
                    .as_ref()
                    .is_some_and(|m| m.kind == Action::AlertApps)
        );
        if let Some(anim) = &mut app.animation {
            anim.time -= anim.duration;
        }
        app.timer(TIMER_ANIM)?;
        app.paint()?;
        check!(app.active_panel() && app.menu_progress() == 1.);
        app.animate_controls = false;
        click(&mut app, 461., 26.)?;
        check!(app.target == View::Compact && GetForegroundWindow() == foreground);
        app.music = Music::default();
        app.settings.alerts = Default::default();
        app.settings.rules = Default::default();
        app.alert_status = Default::default();
        app.state.interaction = true;
        app.reconcile(false)?;
        app.perform(Action::Select(Tab::System));
        app.paint()?;
        println!("Avisos simulados passaram com vídeo, acessibilidade, rolagem, clique no aviso e nas opções, silenciamento e foco preservado.");
        for y in [65.0, 117.0] {
            app.pointer(WM_LBUTTONDOWN, press(348.0, y, app.scale()))?;
            check!(app.radio_failed_until.is_none());
            app.pointer(WM_LBUTTONUP, press(15.0, y, app.scale()))?;
            check!(app.radio_failed_until.is_none() && app.pressed.is_none());
        }
        for (kind, y, radio) in [
            (Action::Bluetooth, 109.0, RadioStatus::On),
            (Action::Bluetooth, 109.0, RadioStatus::Off),
            (Action::Bluetooth, 109.0, RadioStatus::Unknown),
            (Action::Bluetooth, 109.0, RadioStatus::Disabled),
            (Action::Wifi, 59.0, RadioStatus::Connected),
            (Action::Wifi, 59.0, RadioStatus::Off),
            (Action::Wifi, 59.0, RadioStatus::Unknown),
        ] {
            app.wifi_connected = false;
            app.connections = Connections {
                wifi: radio,
                bluetooth: radio,
            };
            for (x, y) in [(301.0, y - 8.0), (348.0, y + 8.0), (399.0, y + 27.0)] {
                app.pointer(WM_RBUTTONUP, press(x, y, app.scale()))?;
                app.paint()?;
                let menu = app.submenu.as_ref().unwrap();
                check!(
                    menu.kind == kind && menu.rows[0].label == submenu::radio_label(kind, radio)
                );
                if kind == Action::Wifi && radio == RadioStatus::Connected {
                    app.accessible.verify_panel(6)?;
                    let controls = app.accessible_menu(menu, UiaRect::default(), 1.);
                    check!(menu.rows[0].detail == "Rede de teste");
                    check!(controls
                        .iter()
                        .any(|c| c.hit == Hit::Detail(0) && c.name == "Conectado"));
                    check!(controls.iter().all(|c| !c.name.contains("Rede de teste")));
                }
                check!(
                    menu.rows.iter().any(|row| row.target == Target::Radio)
                        == matches!(
                            radio,
                            RadioStatus::On | RadioStatus::Off | RadioStatus::Connected
                        )
                );
                check!(
                    app.radio_failed_until.is_none()
                        && app.connections.bluetooth == radio
                        && app.connections.wifi == radio
                );
                app.pointer(WM_MOUSELEAVE, LPARAM(0))?;
                app.timer(TIMER_LEAVE)?;
                check!(app.submenu.is_some() && app.target == View::Panel);
                click(&mut app, 38.0, 26.0)?;
                check!(app.submenu.is_none() && app.tab.current == Tab::System);
                app.paint()?;
            }
        }
        for (kind, x, y) in [
            (Action::Output, 232.0, 65.0),
            (Action::Input, 232.0, 117.0),
            (Action::Mixer, 447.0, 68.0),
        ] {
            click(&mut app, x, y)?;
            check!(app.submenu.as_ref().is_some_and(|menu| menu.kind == kind));
            app.paint()?;
            click(&mut app, 39.0, 26.0)?;
            app.paint()?;
        }
        app.open_submenu(Action::Mixer);
        app.submenu.as_mut().unwrap().set_rows(
            (0..8)
                .map(|i| {
                    let mut row = Row::new(
                        Target::Session(("saída de teste".into(), i.to_string())),
                        "Sessão de teste",
                        "",
                    );
                    row.volume = Volume {
                        level: 0.52,
                        muted: false,
                        available: true,
                    };
                    row
                })
                .collect(),
        );
        app.resize_submenu(false);
        app.paint()?;
        app.accessible.verify_menu(hwnd)?;
        app.animate_controls = true;
        app.menu_scroll(99.0, 70.0, -120);
        check!(app.submenu.as_ref().unwrap().scroll_motion.is_some());
        app.submenu
            .as_mut()
            .unwrap()
            .scroll_motion
            .as_mut()
            .unwrap()
            .2 -= submenu::SCROLL_DURATION;
        app.timer(TIMER_MENU_SCROLL)?;
        check!(app.submenu.as_ref().unwrap().scroll > submenu::ROW);
        click(&mut app, 477.0, 210.0)?;
        check!(app.submenu.as_ref().unwrap().scroll_motion.is_some());
        let hit = app.menu_hit(357.0, 91.0);
        check!(matches!(hit, Some(Hit::Level(_))));
        app.pointer(WM_LBUTTONDOWN, press(357.0, 91.0, app.scale()))?;
        let drag = app.submenu.as_ref().unwrap().drag.clone();
        check!(drag.is_some());
        app.pointer(WM_MOUSELEAVE, LPARAM(0))?;
        app.timer(TIMER_LEAVE)?;
        check!(app.submenu.as_ref().unwrap().drag == drag && app.target == View::Panel);
        app.pointer(WM_LBUTTONUP, press(492.0, 160.0, app.scale()))?;
        check!(app.submenu.as_ref().unwrap().drag.is_none());
        check!(Menu::level(0.0) == 0.0 && Menu::level(470.0) == 1.0);
        click(&mut app, 39.0, 26.0)?;
        check!(app.submenu.as_ref().is_some_and(|menu| menu.closing));
        check!(app
            .animation
            .as_ref()
            .is_some_and(|anim| anim.duration == submenu::DURATION));
        app.animation.as_mut().unwrap().time -= submenu::DURATION;
        app.timer(TIMER_ANIM)?;
        check!(app.submenu.is_none() && app.visual.size == render::size(View::Panel, Tab::System));
        app.animate_controls = false;
        app.connections.bluetooth = RadioStatus::On;
        app.bluetooth_devices = Some(Ok(battery_samples()));
        app.open_submenu(Action::Bluetooth);
        app.paint()?;
        let bluetooth = app.submenu.as_ref().unwrap();
        check!(bluetooth.rows[2..6].iter().map(|row| row.battery).eq([
            Some(0),
            Some(100),
            None,
            None
        ]));
        check!(bluetooth.rows[5].detail == "Pareado");
        app.accessible.verify_panel(8)?;
        check!(app
            .accessible_menu(bluetooth, UiaRect::default(), 1.)
            .iter()
            .any(|c| c.hit == Hit::Row(2)
                && c.name.contains("0% de bateria")
                && c.name.contains("renomear")));
        uia_input(&mut app, Hit::Row(2), None)?;
        app.verify_editor("Fone azul", VK_RETURN)?;
        let mut saved = MSG::default();
        check!(PeekMessageW(
            &mut saved,
            Some(hwnd),
            battery_names::FINISH,
            battery_names::FINISH,
            PM_REMOVE
        )
        .as_bool());
        check!(app.handle(saved.message, saved.wParam, saved.lParam)?);
        app.paint()?;
        let bluetooth = app.submenu.as_ref().unwrap();
        check!(
            bluetooth.kind == Action::Bluetooth
                && bluetooth.rows[2].label == "Fone azul"
                && bluetooth.rows[2].battery == Some(0)
        );
        let mut earbud = diagnostics::battery_samples().remove(2);
        earbud.id = 51;
        check!(app.aliases.rows(&[earbud])[0].label == "Fone azul");
        app.connections.bluetooth = RadioStatus::Off;
        check!(app
            .radio_rows(Action::Bluetooth)
            .iter()
            .all(|r| r.battery.is_none()));
        println!("Bluetooth simulado · mesmo apelido no Sistema e na Principal, 0%, 100%, sem nível, pareado e rádio desligado passaram.");
        click(&mut app, 461.0, 26.0)?;
        check!(app.target == View::Compact && app.submenu.is_none());
        check!(foreground == GetForegroundWindow());
        println!("Menus isolados: seletores, mixer, cartões nos estados simulados, rolagem, arraste, retorno, foco e leitura via UI Automation passaram.");
        Ok(())
    })();
    let _ = DestroyWindow(hwnd);
    result
}
