use super::*;
use crate::i18n::tr;
use crate::{
    activity::CodexState,
    codex::{Connector, Limits, Window},
};
use std::{
    sync::mpsc,
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) const READY: u32 = WM_APP + 53;
type Reply = (Option<Limits>, Option<Connector>);

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Panel {
    pub state: CodexState,
    pub limits: Option<Limits>,
    pub connector: Option<Connector>,
    pub received: bool,
    pub absent: bool,
    pub loading: bool,
    pub since: Option<Instant>,
}

impl Panel {
    pub fn moving(&self, now: Instant) -> bool {
        let younger_than = |seconds| {
            self.since.is_some_and(|start| {
                now.saturating_duration_since(start) < Duration::from_secs(seconds)
            })
        };
        match self.state {
            CodexState::Work(_) | CodexState::Waiting => true,
            CodexState::Idle => younger_than(1),
            CodexState::Finished => younger_than(2),
            CodexState::Disabled => false,
        }
    }
    pub fn warning(&self) -> bool {
        self.state == CodexState::Waiting
            || (self.state == CodexState::Idle
                && matches!(
                    self.connector,
                    Some(Connector::Review | Connector::Disabled | Connector::Incomplete)
                ))
    }
    pub fn status(&self) -> &'static str {
        if self.absent {
            return tr("Não detectado");
        }
        match self.state {
            CodexState::Idle => match self.connector {
                Some(Connector::Review) => tr("Revise /hooks no Codex"),
                Some(Connector::Disabled) => tr("Ative em /hooks"),
                Some(Connector::Incomplete) => tr("Ajustes › Integrações"),
                None if self.loading => tr("Verificando sinais…"),
                None => tr("Sinais sem confirmação"),
                Some(Connector::Ready) if !self.received => tr("Aguardando sinal"),
                Some(Connector::Ready) => tr("Em repouso"),
            },
            CodexState::Work(_) => tr("Trabalhando"),
            CodexState::Waiting => tr("Aguarda você"),
            CodexState::Finished => tr("Tarefa encerrada"),
            CodexState::Disabled => tr("Sinais desligados"),
        }
    }
}

#[derive(Default)]
pub(super) struct Watch {
    pub panel: Panel,
    rx: Option<mpsc::Receiver<Reply>>,
    last: Option<Instant>,
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn period(minutes: u32) -> String {
    match minutes {
        10080 => tr("Semanal").into(),
        1440 => tr("Diário").into(),
        0 => tr("Uso").into(),
        n if n % 1440 == 0 => tr_format!("{} dias", n / 1440),
        n if n % 60 == 0 => format!("{} h", n / 60),
        n => format!("{n} min"),
    }
}

pub fn renewal(window: Window) -> String {
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let local = window.reset.and_then(|stamp| {
        let ticks = stamp.checked_add(11_644_473_600)?.checked_mul(10_000_000)?;
        let time = FILETIME {
            dwLowDateTime: ticks as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        let mut utc = SYSTEMTIME::default();
        let mut local = SYSTEMTIME::default();
        unsafe {
            FileTimeToSystemTime(&time, &mut utc).ok()?;
            SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
        }
        Some(local)
    });
    local.map_or_else(
        || tr("Renovação não informada").into(),
        |v| {
            tr_format!(
                "Renova em {:02}/{:02} às {:02}:{:02}",
                v.wDay,
                v.wMonth,
                v.wHour,
                v.wMinute
            )
        },
    )
}

fn current(mut data: Limits, now: u64) -> Option<Limits> {
    for w in [&mut data.primary, &mut data.secondary] {
        if w.is_some_and(|v| v.reset.is_some_and(|t| t <= now)) {
            *w = None;
        }
    }
    (data.primary.is_some() || data.secondary.is_some()).then_some(data)
}

impl Watch {
    fn receive(&mut self) {
        let Some(rx) = &self.rx else { return };
        let (limits, connector) = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => (None, None),
        };
        self.rx = None;
        self.panel.loading = false;
        self.panel.limits = limits.and_then(|v| current(v, unix_now()));
        self.panel.connector = connector;
    }

    fn request(&mut self, hwnd: HWND, manual: bool) {
        let delay = if manual { 3 } else { 90 };
        if self.rx.is_some()
            || self
                .last
                .is_some_and(|t| t.elapsed() < Duration::from_secs(delay))
        {
            return;
        }
        self.last = Some(Instant::now());
        let (tx, rx) = mpsc::channel();
        let window = hwnd.0 as usize;
        let worker = std::thread::Builder::new()
            .name("ilha-codex".into())
            .spawn(move || {
                let result = unsafe {
                    if RoInitialize(RO_INIT_MULTITHREADED).is_ok() {
                        let reply = crate::codex::read();
                        RoUninitialize();
                        reply
                    } else {
                        (None, None)
                    }
                };
                if tx.send(result).is_ok() {
                    system::wake(window, READY);
                }
            });
        if worker.is_ok() {
            self.rx = Some(rx);
            self.panel.loading = true;
        } else {
            self.panel.limits = None;
        }
    }
}

impl App {
    pub(super) fn codex_open(&self) -> bool {
        self.target == View::Panel && self.tab.current == Tab::Codex && self.submenu.is_none()
    }

    pub(super) unsafe fn update_codex(&mut self, manual: bool) {
        let before = self.codex.panel;
        self.codex.receive();
        self.codex.panel.absent = !self.codex_installed;
        if !self.codex_open() {
            self.codex.panel.since = None;
            return;
        }
        let now = Instant::now();
        let state = if self.settings.extras.codex {
            self.activities.codex_state(now)
        } else {
            CodexState::Disabled
        };
        if before.since.is_none()
            || std::mem::discriminant(&state) != std::mem::discriminant(&before.state)
        {
            self.codex.panel.since = Some(now);
        }
        self.codex.panel.state = state;
        if self.shell && self.codex_installed {
            if let Some(data) = self.codex.panel.limits {
                let valid = current(data, unix_now());
                if valid != Some(data) {
                    self.codex.panel.limits = valid;
                    self.codex.last = None;
                }
            }
            self.codex.request(self.hwnd, manual);
        }
        if before != self.codex.panel {
            self.dirty();
        }
    }

    pub(super) fn codex_summary(&self) -> String {
        let panel = self.codex.panel;
        let mut text = panel.status().to_owned();
        if let Some(data) = panel.limits {
            for w in [data.primary, data.secondary].into_iter().flatten() {
                text.push_str(&tr_format!(
                    ", {} com {}% restantes, {}",
                    period(w.minutes),
                    w.remaining,
                    renewal(w)
                ));
            }
        } else if panel.loading {
            text.push_str(tr(", consultando limites"));
        } else {
            text.push_str(tr(", limites indisponíveis"));
        }
        text
    }
}

pub(super) fn verify() -> Result<()> {
    diagnostics::isolated(|| unsafe {
        let hwnd = create_window()?;
        let result = verify_window(hwnd);
        let _ = DestroyWindow(hwnd);
        result
    })
}

unsafe fn verify_window(hwnd: HWND) -> Result<()> {
    let mut app = App::new(hwnd, false)?;
    app.animate_controls = false;
    app.state.pinned = true;
    app.reconcile_to(false, Some(Tab::Codex))?;
    let start = Instant::now();
    app.codex.request(hwnd, false);
    app.paint()?;
    let mut msg = MSG::default();
    while app.codex.rx.is_some() && start.elapsed() < Duration::from_secs(12) {
        if PeekMessageW(&mut msg, Some(hwnd), READY, READY, PM_REMOVE).as_bool() {
            app.handle(msg.message, msg.wParam, msg.lParam)?;
            app.paint()?;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    let data = app
        .codex
        .panel
        .limits
        .ok_or_else(|| Error::new(E_FAIL, "Limites do Codex indisponíveis."))?;
    app.accessible.verify_panel(Tab::ALL.len() + 1)?;
    println!(
        "Consulta e painel em {:.2} s. Conector: {:?}",
        start.elapsed().as_secs_f32(),
        app.codex.panel.connector
    );
    println!("{}", app.codex_summary());
    app.codex.request(hwnd, false);
    if app.codex.rx.is_some() {
        return Err(Error::from_hresult(E_FAIL));
    }
    use crate::activity::{self, SIGNAL};
    // Start halfway through a task, with the tab closed and the receiver not ready.
    app.perform(Action::Select(Tab::System));
    window_proc(hwnd, SIGNAL, WPARAM(activity::RESUME), LPARAM(7));
    drain_codex(&mut app);
    app.perform(Action::Select(Tab::Codex));
    if app.codex.panel.status() != tr("Trabalhando") || !app.codex.panel.received {
        return Err(Error::new(E_FAIL, "Retomada antes de abrir a aba perdida."));
    }
    APP.with_borrow_mut(|_| {
        for event in [activity::ASK, activity::RESUME, activity::END] {
            window_proc(hwnd, SIGNAL, WPARAM(event), LPARAM(7));
        }
    });
    drain_codex(&mut app);
    if app.codex.panel.status() != tr("Tarefa encerrada") || app.badge.is_some() {
        return Err(Error::new(E_FAIL, "Sinais reentrantes fora de ordem."));
    }
    println!("Retomada na inicialização e entrega durante outra mensagem passaram.");
    for (event, label) in [
        ("UserPromptSubmit", tr("Trabalhando")),
        ("PermissionRequest", tr("Aguarda você")),
        ("PostToolUse", tr("Trabalhando")),
        ("Stop", tr("Tarefa encerrada")),
    ] {
        let payload = format!(r#"{{"turn_id":"controlado","hook_event_name":"{event}"}}"#);
        let (code, key) =
            crate::activity::hook_message(&payload).ok_or_else(|| Error::from_hresult(E_FAIL))?;
        crate::activity::post(code, key);
        let signal = crate::activity::SIGNAL;
        if !PeekMessageW(&mut msg, Some(hwnd), signal, signal, PM_REMOVE).as_bool() {
            return Err(Error::new(E_FAIL, "Evento ausente na janela isolada."));
        }
        app.handle(msg.message, msg.wParam, msg.lParam)?;
        app.paint()?;
        if app.codex.panel.status() != label || app.codex.panel.limits != Some(data) {
            return Err(Error::new(E_FAIL, "Estado ou cota inesperados."));
        }
    }
    println!("Sinais controlados por Win32 no painel com cota real passaram.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limits_alone_do_not_prove_idle_or_override_live_work() {
        let mut panel = Panel {
            limits: Some(Limits::default()),
            ..Default::default()
        };
        assert_ne!(panel.status(), "Em repouso");
        panel.connector = Some(Connector::Ready);
        assert_eq!(panel.status(), "Aguardando sinal");
        panel.received = true;
        assert_eq!(panel.status(), "Em repouso");
        for status in [
            Connector::Incomplete,
            Connector::Disabled,
            Connector::Review,
        ] {
            panel.connector = Some(status);
            panel.state = CodexState::Idle;
            assert!(panel.warning());
            assert_ne!(panel.status(), "Em repouso");
            panel.state = CodexState::Work(4);
            assert_eq!(panel.status(), "Trabalhando");
            assert!(!panel.warning());
        }
    }
    #[test]
    fn face_rests_after_entering_and_finishing() {
        let now = Instant::now();
        let mut panel = Panel {
            since: Some(now),
            ..Default::default()
        };
        assert!(panel.moving(now));
        assert!(!panel.moving(now + Duration::from_secs(1)));
        panel.state = CodexState::Finished;
        assert!(panel.moving(now + Duration::from_secs(1)));
        assert!(!panel.moving(now + Duration::from_secs(2)));
        panel.state = CodexState::Disabled;
        assert!(!panel.moving(now));
    }
    #[test]
    fn expired_usage_is_never_shown_as_renewed() {
        let week = Window {
            minutes: 10080,
            remaining: 0,
            reset: Some(700),
        };
        let data = Limits {
            primary: Some(Window {
                reset: Some(200),
                ..week
            }),
            secondary: Some(week),
        };
        assert_eq!(
            current(data, 200),
            Some(Limits {
                primary: None,
                secondary: Some(week)
            })
        );
        assert!(current(data, 700).is_none());
        assert_eq!(period(300), "5 h");
        assert_eq!(period(10080), "Semanal");
    }
}
