use super::*;
use crate::i18n::tr;

const FIRST_TAB: u32 = 140;
pub(super) const RESET_TABS: u32 = FIRST_TAB + (Tab::ALL.len() * Tab::ALL.len()) as u32;
pub(super) const RESET_METRICS: u32 = 245;
const NAMES: [&str; 5] = ["CPU", "RAM", "FPS", "GPU", "VRAM"];

fn tab_choice(slot: usize, tab: Tab) -> u32 {
    FIRST_TAB + (Tab::ALL.len() * slot + tab.index()) as u32
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Capsule {
    pub order: [usize; 5],
    pub visible: [bool; 5],
    pub temps: bool,
    pub music: bool,
    pub codex: bool,
    pub downloads: bool,
    pub reactions: bool,
}
impl Default for Capsule {
    fn default() -> Self {
        Self {
            order: [0, 1, 2, 3, 4],
            visible: [true; 5],
            temps: true,
            music: true,
            codex: true,
            downloads: true,
            reactions: true,
        }
    }
}
impl Capsule {
    pub fn size(&self) -> (f32, f32) {
        let count = self.visible.iter().filter(|v| **v).count().max(1);
        (
            render::PINNED.0 - (5 - count) as f32 * 56.,
            render::PINNED.1,
        )
    }
    fn flags(&mut self) -> [&mut bool; 5] {
        [
            &mut self.temps,
            &mut self.music,
            &mut self.codex,
            &mut self.downloads,
            &mut self.reactions,
        ]
    }
    pub(super) fn encode(mut self) -> String {
        let mut s: String = self
            .order
            .map(|i| char::from(b'0' + i as u8))
            .into_iter()
            .collect();
        for flag in self
            .visible
            .into_iter()
            .chain(self.flags().into_iter().map(|f| *f))
        {
            s.push(if flag { '1' } else { '0' });
        }
        s
    }
    pub(super) fn parse(raw: &str) -> Self {
        let bytes = raw.as_bytes();
        let mut c = Self::default();
        if bytes.len() != 15
            || !(b'0'..=b'4').all(|i| bytes[..5].contains(&i))
            || !bytes[5..].iter().all(|&v| matches!(v, b'0' | b'1'))
            || !bytes[5..10].contains(&b'1')
        {
            return c;
        }
        for i in 0..5 {
            c.order[i] = (bytes[i] - b'0') as usize;
            c.visible[i] = bytes[i + 5] == b'1';
        }
        for (flag, &value) in c.flags().into_iter().zip(&bytes[10..]) {
            *flag = value == b'1';
        }
        c
    }
    fn change(&mut self, cmd: u32) {
        match cmd {
            210..=214 => {
                let i = (cmd - 210) as usize;
                if !self.visible[i] || self.visible.iter().filter(|v| **v).count() > 1 {
                    self.visible[i] = !self.visible[i];
                }
            }
            215..=219 => {
                let flag = &mut self.flags()[(cmd - 215) as usize];
                **flag = !**flag;
            }
            220..=244 => {
                let n = (cmd - 220) as usize;
                let from = self.order.iter().position(|&i| i == n % 5).unwrap();
                self.order.swap(from, n / 5);
            }
            RESET_METRICS => self.order = Self::default().order,
            _ => {}
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Preferences {
    pub game: bool,
    pub heat: bool,
    pub bluetooth: bool,
    pub volume: bool,
    pub downloads: bool,
    pub codex: bool,
    pub bars: u8,
    pub accent: u8,
    pub clock: u8,
    pub order: [Tab; Tab::ALL.len()],
    pub capsule: Capsule,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            game: true,
            heat: true,
            bluetooth: true,
            volume: true,
            downloads: true,
            codex: true,
            bars: 0,
            accent: 0,
            clock: 0,
            order: Tab::ALL,
            capsule: Default::default(),
        }
    }
}
impl Preferences {
    pub fn parse(v: &str) -> Self {
        let mut p = Self::default();
        let bytes = v.as_bytes();
        const CURRENT: usize = 9 + Tab::ALL.len();
        if !matches!(bytes.len(), 13 | 14 | CURRENT) || !bytes.iter().all(u8::is_ascii_digit) {
            return p;
        }
        let b = |i: usize| bytes[i] - b'0';
        for (i, value) in p.flags().into_iter().enumerate() {
            *value = b(i) != 0
        }
        if b(6) < 3 {
            p.bars = b(6)
        }
        if b(7) < 6 {
            p.accent = b(7)
        }
        if b(8) < 3 {
            p.clock = b(8)
        }
        // Keep the four (v9) or five (v10–12) saved slots and append newer tabs.
        let mut order = Tab::ALL;
        for (t, digit) in order.iter_mut().zip(&bytes[9..]) {
            if let Some(tab) = Tab::ALL.get((digit - b'0') as usize) {
                *t = *tab
            } else {
                return p;
            }
        }
        p.order = crate::navigation::valid_order(order);
        p
    }
    fn change_tab_order(&mut self, id: u32) {
        if id == RESET_TABS {
            self.order = Tab::ALL;
            return;
        }
        let index = (id - FIRST_TAB) as usize;
        let slot = index / self.order.len();
        let from = Tab::ALL[index % self.order.len()].slot(self.order).index();
        if from < slot {
            self.order[from..=slot].rotate_left(1);
        } else {
            self.order[slot..=from].rotate_right(1);
        }
    }
    fn flags(&mut self) -> [&mut bool; 6] {
        [
            &mut self.game,
            &mut self.heat,
            &mut self.bluetooth,
            &mut self.volume,
            &mut self.downloads,
            &mut self.codex,
        ]
    }
    pub fn encode(mut self) -> String {
        let mut s = String::new();
        for flag in self.flags() {
            s.push(if *flag { '1' } else { '0' })
        }
        for n in [self.bars, self.accent, self.clock] {
            s.push(char::from(b'0' + n))
        }
        for t in self.order {
            s.push(char::from(b'0' + t.index() as u8))
        }
        s
    }
    pub(crate) fn rows(mut self, kind: Action) -> Vec<Row> {
        use Action::*;
        let position = |i: usize| {
            if crate::i18n::english() {
                format!("{} {}", tr("Posição"), i + 1)
            } else {
                format!("{}ª {}", i + 1, tr("Posição").to_lowercase())
            }
        };
        let bars: [&str; 3] = [tr("Barras"), tr("Pontos"), tr("Onda")];
        let colors: [&str; 6] = [
            tr("Azul glacial"),
            tr("Lavanda"),
            tr("Menta"),
            tr("Pêssego"),
            tr("Rosa"),
            tr("Prata"),
        ];
        const CLOCKS: [&str; 3] = ["Figtree Bold", "Geist Semibold", "Geist Light"];
        let choices = |base, names: &[&str], selected: usize| {
            names
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    let mut row = Row::new(Target::Choice(base + i as u32), *name, "");
                    row.highlighted = i == selected;
                    row
                })
                .collect::<Vec<_>>()
        };
        match kind {
            Settings => vec![
                Row::new(
                    Target::Page(AudioStyle),
                    tr("Visualizador de áudio"),
                    bars[self.bars as usize],
                ),
                Row::new(
                    Target::Page(Palette),
                    tr("Cor de destaque"),
                    colors[self.accent as usize],
                ),
                Row::new(
                    Target::Page(ClockStyle),
                    tr("Relógio"),
                    CLOCKS[self.clock as usize],
                ),
                Row::new(
                    Target::Page(TabOrder),
                    tr("Ordem das abas"),
                    tr("Escolher posições"),
                ),
                Row::new(
                    Target::Page(Capsule),
                    tr("Cápsula"),
                    tr("Conteúdo e ordem das métricas"),
                ),
                Row::new(
                    Target::Page(TabVisibility),
                    tr("Abas visíveis"),
                    tr("Automático ou manual"),
                ),
                Row::new(
                    Target::Page(Integrations),
                    tr("Integrações"),
                    tr("Conectores e sensores"),
                ),
            ],
            Capsule => {
                let mut rows = vec![Row::new(
                    Target::Page(MetricOrder),
                    tr("Ordem das métricas"),
                    self.capsule.order.map(|i| NAMES[i]).join("   ·   "),
                )];
                for i in self.capsule.order {
                    let only = self.capsule.visible[i]
                        && self.capsule.visible.iter().filter(|v| **v).count() == 1;
                    let mut row = Row::new(
                        Target::Activity(210 + i as u32),
                        NAMES[i],
                        if only {
                            tr("Mantenha pelo menos uma métrica")
                        } else {
                            tr("Na barra fixada")
                        },
                    );
                    row.highlighted = self.capsule.visible[i];
                    rows.push(row);
                }
                for (i, (label, flag)) in [
                    tr("Temperaturas"),
                    tr("Capa e som"),
                    "Mini Codex",
                    "Downloads",
                    tr("Reações breves"),
                ]
                .into_iter()
                .zip(self.capsule.flags())
                .enumerate()
                {
                    let mut row = Row::new(
                        Target::Activity(215 + i as u32),
                        label,
                        [
                            tr("Ao lado de CPU e GPU"),
                            tr("Quando a barra não estiver fixada"),
                            tr("Atividade e pedidos de atenção"),
                            tr("Progresso do navegador e da Steam"),
                            tr("Mensagens e fim de atividades"),
                        ][i],
                    );
                    row.highlighted = *flag;
                    rows.push(row);
                }
                rows
            }
            MetricOrder => self
                .capsule
                .order
                .into_iter()
                .enumerate()
                .map(|(slot, i)| {
                    Row::new(
                        Target::Page(MetricSlot(slot)),
                        format!(
                            "{}  ·  {}{}",
                            position(slot),
                            NAMES[i],
                            if self.capsule.visible[i] {
                                ""
                            } else {
                                tr("  ·  oculta")
                            }
                        ),
                        "",
                    )
                })
                .collect(),
            MetricSlot(slot) => choices(220 + 5 * slot as u32, &NAMES, self.capsule.order[slot]),
            AudioStyle => choices(110, &bars, self.bars as usize),
            Palette => choices(120, &colors, self.accent as usize),
            ClockStyle => choices(130, &CLOCKS, self.clock as usize),
            TabOrder => self
                .order
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    Row::new(
                        Target::Page(TabSlot(i)),
                        format!("{}  ·  {}", position(i), t.label()),
                        "",
                    )
                })
                .collect(),
            TabSlot(i) => choices(
                tab_choice(i, Tab::ALL[0]),
                &Tab::ALL.map(Tab::label),
                self.order[i].index(),
            ),
            Activities => [
                (
                    5,
                    tr("Tarefas do Codex"),
                    tr("Atividade, espera e tempo da tarefa"),
                ),
                (4, "Downloads", tr("Navegador e Steam")),
                (
                    3,
                    tr("Volume de saída"),
                    tr("Ao mudar o volume pelo teclado ou fone"),
                ),
                (
                    2,
                    tr("Conexão Bluetooth"),
                    tr("Ao conectar ou desconectar um dispositivo"),
                ),
                (
                    0,
                    tr("Modo jogo"),
                    tr("Tempo em foco, FPS e resumo ao sair"),
                ),
                (
                    1,
                    tr("Alerta de temperatura"),
                    tr("CPU e GPU com sensor disponível"),
                ),
            ]
            .into_iter()
            .map(|(i, name, detail)| {
                let mut row = Row::new(Target::Activity(100 + i as u32), name, detail);
                row.highlighted = *self.flags()[i];
                row
            })
            .collect(),
            _ => unreachable!(),
        }
    }
    pub unsafe fn menu(root: HMENU) -> Result<()> {
        AppendMenuW(
            root,
            MF_STRING,
            196,
            &HSTRING::from(tr("Abrir ajustes da Ilha")),
        )?;
        let activity = CreatePopupMenu()?;
        if let Err(e) = AppendMenuW(
            root,
            MF_POPUP,
            activity.0 as usize,
            &HSTRING::from(tr("Atividades")),
        ) {
            let _ = DestroyMenu(activity);
            return Err(e);
        }
        AppendMenuW(
            activity,
            MF_STRING,
            195,
            &HSTRING::from(tr("Configurar na Ilha")),
        )?;
        AppendMenuW(activity, MF_SEPARATOR, 0, PCWSTR::null())?;
        AppendMenuW(
            activity,
            MF_STRING,
            198,
            &HSTRING::from(tr("Limpar indicador do Codex")),
        )?;
        AppendMenuW(
            activity,
            MF_STRING,
            199,
            &HSTRING::from(tr("Rever última partida")),
        )?;
        Ok(())
    }
}
impl App {
    pub(super) unsafe fn extra_command(&mut self, id: u32) -> Result<()> {
        match id {
            100..=105 => {
                let flag = &mut self.settings.extras.flags()[(id - 100) as usize];
                **flag = !**flag;
                if id == 100 {
                    self.game = None;
                    self.pending_summary = false;
                    self.candidate_pid = None;
                    self.watch_metrics()
                }
                if id == 104 {
                    self.steam = if self.settings.extras.downloads {
                        crate::steam::Watch::start(self.hwnd)
                    } else {
                        None
                    };
                    self.activities.clear_downloads()
                }
                if id == 105 {
                    self.codex.panel.received = false;
                    self.activities.clear_codex()
                }
                self.refresh_badge();
                if id == 102 {
                    self.links = self
                        .settings
                        .extras
                        .bluetooth
                        .then(|| system::bt::Watch::start(self.hwnd))
                }
                if id == 101 {
                    self.heat = Heat::default();
                    self.watch_metrics()
                }
            }
            110..=112 => self.settings.extras.bars = (id - 110) as u8,
            120..=125 => self.settings.extras.accent = (id - 120) as u8,
            130..=132 => self.settings.extras.clock = (id - 130) as u8,
            FIRST_TAB..=RESET_TABS => {
                self.settings.extras.change_tab_order(id);
                self.settle_tabs()
            }
            210..=RESET_METRICS => {
                self.settings.extras.capsule.change(id);
                self.watch_metrics();
                self.refresh_badge();
            }
            198 => {
                self.clear_codex_reaction();
                self.activities.clear_codex();
                self.refresh_badge()
            }
            199 => {
                if let Some(alert) = self.last_summary.clone() {
                    self.enqueue(alert)?
                } else {
                    self.enqueue(Alert::local(
                        Local::Game,
                        tr("Partidas"),
                        tr("Nenhuma partida nesta sessão"),
                    ))?
                }
            }
            _ => {}
        }
        self.dirty();
        Ok(())
    }
    pub(super) fn clear_codex_reaction(&mut self) {
        use crate::activity::Reaction::*;
        if matches!(self.reaction, Some((Ended | Complete, _))) {
            self.reaction = None;
        }
    }
    pub(super) unsafe fn react(&mut self, kind: crate::activity::Reaction) {
        use crate::activity::Reaction::*;
        // Hook and notification can describe the same finish in either order.
        if matches!(kind, Ended | Complete)
            && self.reaction.is_some_and(|(last, at)| {
                matches!(last, Ended | Complete) && at.elapsed() < Duration::from_millis(1600)
            })
        {
            return;
        }
        let prefs = self.settings.extras.capsule;
        let show = prefs.reactions
            && match kind {
                Message => true,
                Download => prefs.downloads,
                Ended | Complete => prefs.codex && self.settings.extras.codex,
            };
        if show
            && !self.focusing()
            && self.target == View::Compact
            && !(self.state.fullscreen && self.state.quiet)
        {
            self.reaction = Some((kind, Instant::now()));
            self.refresh_badge();
        }
    }
    pub(super) unsafe fn refresh_badge(&mut self) {
        if self.codex_open() {
            self.update_codex(false);
        }
        use crate::activity::Badge;
        let now = Instant::now();
        let prefs = self.settings.extras.capsule;
        let mut badge = self
            .activities
            .visible_badge(now, prefs.codex, prefs.downloads);
        if self.countdown.active()
            && (self.focusing() || !matches!(badge, Some(Badge::Question(_))))
        {
            badge = Some(Badge::Timer(
                self.countdown.seconds(now),
                self.countdown.progress(now).map(|p| (100. * p) as u8),
                self.countdown.running(),
            ));
        }
        if let Some((kind, at)) = self.reaction {
            if matches!(badge, Some(Badge::Question(_)))
                || now.duration_since(at) >= Duration::from_millis(1600)
                || (self.state.fullscreen && self.state.quiet)
            {
                self.reaction = None;
            } else {
                badge = Some(Badge::Reaction(kind, at));
            }
        }
        if self.badge != badge {
            self.badge = badge;
            if self.target == View::Compact {
                self.dirty()
            }
        }
    }
    pub(super) unsafe fn tick_extras(&mut self) -> Result<()> {
        let now = Instant::now();
        self.refresh_badge();
        if let Some(game) = &mut self.game {
            if game.exited() {
                if let Some((title, line)) = game.summary(now).filter(|_| self.settings.extras.game)
                {
                    self.last_summary = Some(Alert::local(Local::Game, &title, &line));
                    self.pending_summary = true;
                }
                self.game = None;
                self.candidate_pid = None;
            } else {
                game.focus(now)
            }
        }
        if self.pending_summary
            && !self.state.fullscreen
            && self.state.view() != View::Panel
            && !self.state.notice
        {
            self.pending_summary = false;
            if let Some(alert) = self.last_summary.clone() {
                self.enqueue(alert)?;
            }
        }
        if self.game.is_none()
            && self.state.fullscreen
            && (self.settings.extras.game
                || self.settings.extras.heat
                || self.metrics.pinned
                || self.tab.current == Tab::Performance)
        {
            let pid = Game::current();
            if self.candidate_pid != Some(pid) {
                self.candidate_pid = Some(pid);
                self.game = Game::candidate(pid).and_then(|pid| Game::start(pid, now));
            }
        } else if !self.state.fullscreen {
            self.candidate_pid = None
        }
        self.watch_metrics();
        Ok(())
    }
    pub(super) unsafe fn volume_notice(&mut self, previous: Volume) -> Result<()> {
        let v = self.volume;
        if !self.settings.extras.volume
            || self.focusing()
            || !v.available
            || !previous.available
            || previous == v
            || self.target == View::Panel
            || self.suspended()
        {
            return Ok(());
        }
        if self.state.notice
            && self
                .alert
                .as_ref()
                .is_some_and(|a| !matches!(a.item.local, Some(Local::Volume(..))))
        {
            return Ok(());
        }
        let level = (v.level.clamp(0., 1.) * 100.).round() as u8;
        let from = self
            .alert
            .as_ref()
            .and_then(|a| a.volume_position(Instant::now()))
            .unwrap_or(if previous.muted { 0. } else { previous.level });
        let from = if self.animate_controls {
            (from * 100.).round() as u8
        } else if v.muted {
            0
        } else {
            level
        };
        let item = Alert::local(
            Local::Volume(level, v.muted, from),
            if v.muted { tr("Mudo") } else { "Volume" },
            "",
        );
        self.start_alert(item);
        self.reconcile(false)
    }
    pub(super) unsafe fn collect_game(&mut self, s: &crate::performance::Snapshot) -> Result<()> {
        let temps = s.temperatures_at(Instant::now());
        if let Some(game) = self.game.as_mut().filter(|_| self.settings.extras.game) {
            game.collect(
                s.target.as_ref().map(|t| t.pid),
                &s.frame_times,
                temps,
                [s.cpu_source_at.or(s.sampled), s.sampled],
            )
        }
        if self.settings.extras.heat && self.heat_at != s.sampled {
            if self
                .heat_at
                .zip(s.sampled)
                .is_some_and(|(a, b)| b.saturating_duration_since(a) > Duration::from_secs(8))
            {
                self.heat = Heat::default()
            }
            self.heat_at = s.sampled;
            if let Some(text) = self.heat.read(temps, s.cpu_source_at) {
                self.enqueue(Alert::local(Local::Heat, tr("Temperatura alta"), &text))?;
            }
        }
        Ok(())
    }
}
pub(super) unsafe fn cost(mode: &str) -> Result<()> {
    let hwnd = create_window()?;
    let result = (|| {
        let mut app = App::new(hwnd, false)?;
        app.settings.extras = Preferences::default();
        app.state = Visibility::default();
        app.links = Some(system::bt::Watch::start(hwnd));
        app.steam = crate::steam::Watch::start(hwnd);
        app.media = None;
        app.animate_controls = true;
        if let Some(audio) = &app.audio {
            app.mic_watch.connect(audio, hwnd);
        }
        app.reconcile(false)?;
        if mode == "trabalho" {
            app.activities
                .receive(crate::activity::START, 42, Instant::now());
            app.refresh_badge();
        }
        app.monitor_metrics
            .demand(hwnd, crate::performance::Demand::Sensors, false);
        if matches!(mode, "aba-tempo" | "aba-clima") {
            app.state.pinned = true;
            app.animate_controls = false;
            app.reconcile(false)?;
            if mode == "aba-tempo" {
                app.perform(Action::Select(Tab::Timers));
                app.timer_command(308, Instant::now())?;
            } else {
                app.visual_fixture = true;
                app.settings.city = "Curitiba, PR".into();
                app.weather = crate::weather::Watch::demo();
                app.perform(Action::Select(Tab::Weather));
            }
            app.paint()?;
        }
        if matches!(mode, "tempo" | "rede") {
            if mode == "tempo" {
                app.timer_command(308, Instant::now())?;
                if !app.countdown.running() {
                    return Err(Error::new(E_FAIL, "Temporizador inativo"));
                }
            } else {
                app.state.interaction = true;
                app.reconcile(false)?;
                app.perform(Action::Select(Tab::System));
                app.open_submenu(Action::Traffic);
                if !app
                    .submenu
                    .as_ref()
                    .is_some_and(|m| m.kind == Action::Traffic)
                {
                    return Err(Error::new(E_FAIL, "Painel de rede indisponível"));
                }
            }
        }
        if matches!(mode, "tempo" | "rede" | "aba-tempo" | "aba-clima")
            && SetTimer(Some(hwnd), TIMER_FULLSCREEN, 1000, None) == 0
        {
            return Err(Error::from_thread());
        }
        APP.with_borrow_mut(|slot| *slot = Some(app));
        if SetTimer(Some(hwnd), TIMER_DIAGNOSTIC, 12000, None) == 0 {
            return Err(Error::from_thread());
        }
        let mut msg = MSG::default();
        let mut count = 0;
        let mut samples = 0;
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.message == REPAINT {
                count += 1
            }
            if msg.message == crate::performance::PERFORMANCE_CHANGED {
                samples += 1
            }
            DispatchMessageW(&msg);
        }
        println!("Ensaio de 12 s · {mode} · {count} mensagens de repintura · {samples} amostras térmicas.");
        Ok(())
    })();
    drop(APP.with_borrow_mut(Option::take));
    let _ = DestroyWindow(hwnd);
    result
}
pub(super) unsafe fn verify() -> Result<()> {
    use crate::activity::{self as ac, Badge};
    let hwnd = create_window()?;
    let result = (|| {
        let mut app = App::new(hwnd, false)?;
        let foreground = GetForegroundWindow();
        app.visual_fixture = true;
        app.animate_controls = false;
        app.state = Visibility::default();
        app.settings.extras = Preferences::default();
        app.reconcile(false)?;
        macro_rules! check {
            ($x:expr) => {
                let passed = $x;
                if !passed {
                    return Err(Error::new(
                        E_FAIL,
                        concat!("Verificação de atividade na linha ", line!()),
                    ));
                }
            };
        }
        let send = |app: &mut App, code: usize, key: u64| -> Result<()> {
            ac::post(code, key);
            let mut msg = MSG::default();
            if !PeekMessageW(&mut msg, Some(hwnd), ac::SIGNAL, ac::SIGNAL, PM_REMOVE).as_bool() {
                return Err(Error::new(E_FAIL, "Mensagem ausente"));
            }
            app.handle(msg.message, msg.wParam, msg.lParam)?;
            app.paint()
        };
        let mut hash = None;
        for (event, state) in [
            ("UserPromptSubmit", ac::START),
            ("PermissionRequest", ac::ASK),
            ("PostToolUse", ac::RESUME),
            ("Stop", ac::END),
        ] {
            let msg = format!(
                r#"{{"hook_event_name":"{event}","turn_id":"controlado","prompt":"ignorar"}}"#
            );
            let (code, key) = ac::hook_message(&msg).ok_or_else(|| Error::from_hresult(E_FAIL))?;
            check!(code == state && *hash.get_or_insert(key) == key);
            send(&mut app, code, key)?;
            check!(match code {
                ac::ASK => matches!(app.badge, Some(Badge::Question(_))),
                ac::END => matches!(app.badge, Some(Badge::Reaction(ac::Reaction::Ended, _))),
                _ => matches!(app.badge, Some(Badge::Work(_))),
            });
        }
        check!(ac::hook_message("invalido").is_none());
        check!(ac::hook_message(r#"{"hook_event_name":"PreToolUse","turn_id":"teste","tool_name":"request_user_input"}"#).map(|v|v.0)==Some(ac::ASK));
        check!(
            ac::hook_message(r#"{"hook_event_name":"Interrupt","turn_id":"teste"}"#).map(|v| v.0)
                == Some(ac::END)
        );
        app.animate_controls = true;
        app.music = diagnostics::sample_music();
        send(&mut app, ac::START, 123)?;
        check!(app.badge_timer && !app.playback_bars_timer);
        send(&mut app, ac::ASK, 123)?;
        check!(!app.badge_timer && !app.playback_bars_timer);
        app.music = Music::default();
        send(&mut app, ac::END, 123)?;
        app.reaction.as_mut().unwrap().1 -= Duration::from_secs(2);
        app.paint()?;
        check!(app.badge.is_none() && !app.badge_timer);
        app.animate_controls = false;
        let code = ac::read_download(&mut &b"\x02\0\0\x0052"[..]).unwrap();
        send(&mut app, code, 0)?;
        check!(app.badge == Some(Badge::Transfer(false, Some(52))));
        send(&mut app, 201, 0)?;
        check!(app.badge.is_none());
        send(&mut app, 377, 0)?;
        check!(app.badge == Some(Badge::Transfer(true, Some(77))));
        send(&mut app, 400, 0)?;
        check!(app.target == View::Notice);
        check!(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0);
        app.stop_notice();
        app.reconcile(false)?;
        let mut prev = Volume {
            level: 0.33,
            muted: false,
            available: true,
        };
        for n in [0, 52, 100] {
            app.volume = Volume {
                level: n as f32 / 100.,
                muted: n == 0,
                available: true,
            };
            app.volume_notice(prev)?;
            app.paint()?;
            check!(app
                .alert
                .as_ref()
                .is_some_and(|a| a.item.local == Some(Local::Volume(n, n == 0, n))));
            prev = app.volume;
        }
        app.stop_notice();
        app.reconcile(false)?;
        app.metrics.toggle_pin(Instant::now(), false);
        app.visual.size = render::PINNED;
        app.paint()?;
        app.animate_controls = true;
        send(&mut app, ac::RESUME, 333)?;
        check!(app.metrics.pinned && app.badge_timer && matches!(app.badge, Some(Badge::Work(_))));
        send(&mut app, ac::ASK, 333)?;
        check!(
            app.visual.size == render::PINNED
                && !app.badge_timer
                && matches!(app.badge, Some(Badge::Question(_)))
        );
        send(&mut app, ac::END, 333)?;
        check!(
            matches!(app.badge, Some(Badge::Reaction(ac::Reaction::Ended, _)))
                && app.metrics.pinned
        );
        let first = app.reaction;
        app.enqueue(Alert::demo(Kind::Complete))?;
        check!(app.reaction == first);
        app.enqueue(Alert::demo(Kind::Message))?;
        send(&mut app, ac::START, 334)?;
        check!(matches!(
            app.badge,
            Some(Badge::Reaction(ac::Reaction::Message, _))
        ));
        app.enqueue(Alert::local(Local::Download, "Teste", ""))?;
        app.menu_command(198)?;
        check!(matches!(
            app.badge,
            Some(Badge::Reaction(ac::Reaction::Download, _))
        ));
        app.reaction.as_mut().unwrap().1 -= Duration::from_secs(2);
        app.paint()?;
        check!(app.badge.is_none() && !app.badge_timer);
        app.animate_controls = false;
        println!("Indicador do Codex com métricas fixadas · retomada em andamento, pergunta e fim passaram.");
        let mut sample = crate::performance::Snapshot {
            temperatures: [None, Some(86)],
            ..Default::default()
        };
        let t = Instant::now();
        for i in 0..3 {
            sample.sampled = Some(t + Duration::from_secs(i * 2));
            app.collect_game(&sample)?;
        }
        check!(
            app.target == View::Notice
                && app.alert.as_ref().unwrap().item.local == Some(Local::Heat)
        );
        app.stop_notice();
        app.reconcile(false)?;
        check!(
            app.target == View::Compact && app.visual.size == render::PINNED && app.metrics.pinned
        );
        let mut low = diagnostics::battery_samples();
        low.truncate(3);
        low[0].percent = Some(19);
        low[1].percent = Some(20);
        app.aliases.save(low[2].id, "Fone de teste", None)?;
        app.batteries.accept(low);
        app.state.fullscreen = true;
        app.state.quiet = true;
        app.battery_notice()?;
        check!(!app.state.notice);
        app.state.fullscreen = false;
        app.timer_command(308, Instant::now())?;
        app.battery_notice()?;
        check!(!app.state.notice);
        app.timer_command(303, Instant::now())?;
        app.handle(system::peripherals::READY, WPARAM(0), LPARAM(0))?;
        app.paint()?;
        check!(
            app.target == View::Notice
                && app
                    .alert
                    .as_ref()
                    .is_some_and(|a| a.item.source.name() == "Fone de teste"
                        && a.item.subtitle().contains("11%"))
        );
        check!(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0);
        app.battery_notice()?;
        check!(app.alert.as_ref().unwrap().item.source.name() == "Fone de teste");
        app.notice_deadline = Some(Instant::now());
        app.timer(TIMER_NOTICE)?;
        check!(app.target == View::Compact && app.visual.size == render::PINNED);
        app.metrics.toggle_pin(Instant::now(), false);
        app.state.pinned = true;
        app.reconcile(false)?;
        app.battery_notice()?;
        check!(app.target == View::Panel && !app.state.notice);
        app.state.pinned = false;
        app.reconcile(false)?;
        app.battery_notice()?;
        check!(
            app.target == View::Notice
                && app.alert.as_ref().is_some_and(
                    |a| a.item.source.name() == "RS7" && a.item.subtitle().contains("19%")
                )
        );
        app.notice_deadline = Some(Instant::now());
        app.timer(TIMER_NOTICE)?;
        app.battery_notice()?;
        check!(
            !app.state.notice && app.target == View::Compact && foreground == GetForegroundWindow()
        );
        println!("Bateria baixa simulada · apelido, ordem, 19 e 20%, silêncio, concentração, painel, fixação, foco e clique atravessando passaram.");
        app.state.pinned = true;
        app.reconcile(false)?;
        for id in [
            111,
            122,
            131,
            tab_choice(0, Tab::Weather),
            tab_choice(1, Tab::Timers),
            tab_choice(5, Tab::Home),
            tab_choice(6, Tab::Weather),
            RESET_TABS,
        ] {
            app.menu_command(id)?;
            if (FIRST_TAB..RESET_TABS).contains(&id) {
                let index = (id - FIRST_TAB) as usize;
                check!(
                    app.settings.extras.order[index / Tab::ALL.len()]
                        == Tab::ALL[index % Tab::ALL.len()]
                );
            }
            app.paint()?;
            for (index, tab) in app.settings.extras.order.into_iter().enumerate() {
                let (x, y) = render::tab_center(Tab::ALL[index]);
                check!(app.panel_hit(x, y) == Some(Action::Select(tab)));
                app.perform(Action::Select(tab));
                app.paint()?;
                check!(app.tab.current == tab);
                let edges = app.tab_motion.edges();
                check!((edges[0] + edges[1] - 2. * x).abs() < 0.01);
            }
        }
        check!(
            app.settings.extras.order == Tab::ALL
                && app.settings.extras.accent == 2
                && app.settings.extras.bars == 1
                && app.settings.extras.clock == 1
        );
        check!(GetForegroundWindow() == foreground);
        println!("Janela isolada · JSON de teste do Codex → mensagem Win32 → trabalho, espera, retomada e fim. Progresso simulado do navegador e Steam, aviso transparente a cliques, volume simulado 0/52/100, alerta térmico com restauração da fixação, estilos, reordenação, seleção e foco passaram.");
        Ok(())
    })();
    let _ = DestroyWindow(hwnd);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capsule_order_and_visibility_are_independent_and_bounded() {
        let mut c = Capsule::default();
        c.change(224);
        assert_eq!(c.order, [4, 1, 2, 3, 0]);
        for id in 210..=219 {
            c.change(id);
        }
        assert_eq!(c.visible, [false, false, false, false, true]);
        assert!(!c.music && !c.temps && !c.reactions && !c.codex && !c.downloads);
        assert_eq!(Capsule::parse(&c.encode()), c);
        for bad in ["", "001341111111111", "012340000011111", "01234111111111x"] {
            assert_eq!(Capsule::parse(bad), Capsule::default());
        }
        c.change(RESET_METRICS);
        assert_eq!(c.order, Capsule::default().order);
    }
    #[test]
    fn older_profiles_keep_custom_order_and_append_only_new_tabs() {
        let old = Preferences::parse("1010102513120");
        assert_eq!(
            old.order,
            [
                Tab::Performance,
                Tab::Music,
                Tab::System,
                Tab::Home,
                Tab::Codex,
                Tab::Timers,
                Tab::Weather,
            ]
        );
        assert_eq!(old.encode(), "1010102513120456");
        let previous = Preferences::parse("01010115240321");
        assert_eq!(previous.encode(), "0101011524032156");
        assert_eq!(Preferences::parse(&previous.encode()), previous);
        assert_eq!(Preferences::parse("1111110000123").order, Tab::ALL);
        assert_eq!(Preferences::parse("1111110004123").order, Tab::ALL);
    }

    #[test]
    fn all_tab_rows_fit_above_the_footer_and_can_be_clicked() {
        let prefs = Preferences::default();
        for kind in [Action::TabOrder, Action::TabSlot(Tab::Weather.index())] {
            let mut menu = Menu::new(kind);
            menu.set_rows(prefs.rows(kind));
            assert_eq!(menu.max_scroll(), 0.);
            assert!(menu.row_height() >= 24.);
            assert_eq!(menu.rows.len(), Tab::ALL.len());
            for (i, row) in menu.rows.iter().enumerate() {
                let y = submenu::LIST_TOP + i as f32 * menu.row_step();
                assert_eq!(
                    menu.hit(110., y + menu.row_height() * 0.5),
                    Some(Hit::Row(i))
                );
                if kind == Action::TabOrder {
                    assert_eq!(row.target, Target::Page(Action::TabSlot(i)));
                }
            }
            assert_eq!(menu.hit(110., menu.height() - 24.), Some(Hit::Settings));
        }
    }

    #[test]
    fn all_tab_choices_move_only_one_tab_and_stay_below_tray_commands() {
        let mut prefs = Preferences::default();
        let mut next = FIRST_TAB;
        for slot in 0..Tab::ALL.len() {
            let rows = prefs.rows(Action::TabSlot(slot));
            assert_eq!(rows.len(), Tab::ALL.len());
            let selected = prefs.order[slot];
            for (i, row) in rows.iter().enumerate() {
                let tab = Tab::ALL[i];
                assert_eq!(row.target, Target::Choice(next));
                assert_eq!(row.highlighted, tab == selected);
                assert_eq!(row.label, tab.label());
                let others =
                    |order: [Tab; Tab::ALL.len()]| order.into_iter().filter(move |t| *t != tab);
                let before = prefs.order;
                prefs.change_tab_order(next);
                assert_eq!(prefs.order[slot], tab);
                assert!(others(before).eq(others(prefs.order)));
                assert_eq!(Preferences::parse(&prefs.encode()), prefs);
                next += 1;
            }
        }
        assert_eq!(next, RESET_TABS);
        assert!(next < 195);
        prefs.change_tab_order(RESET_TABS);
        assert_eq!(prefs.order, Tab::ALL);
    }

    #[test]
    fn settings_roundtrip_and_bad_order() {
        let p = Preferences {
            order: [
                Tab::Codex,
                Tab::Weather,
                Tab::Music,
                Tab::Performance,
                Tab::Timers,
                Tab::Home,
                Tab::System,
            ],
            clock: 1,
            game: false,
            ..Preferences::default()
        };
        assert_eq!(Preferences::parse(&p.encode()), p);
        assert_eq!(Preferences::parse("1111110000011").order, Tab::ALL);
        assert_eq!(Preferences::parse("11111100001233").order, Tab::ALL);
        assert_eq!(Preferences::parse("11111100001239").order, Tab::ALL);
        assert_eq!(Preferences::parse("1111110000123455").order, Tab::ALL);
        assert_eq!(Preferences::parse("1111110000123457").order, Tab::ALL);
    }
}
