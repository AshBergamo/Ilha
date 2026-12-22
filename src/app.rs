use crate::i18n::tr;
use crate::{
    clock::{Date, Reading},
    diagnostics,
    media::{Media, MUSIC_CHANGED},
    model::*,
    notifications::{self, Alert, Kind, Showing},
    playback_bars::{PlaybackBars, DOTS, REST},
    render::{self, Frame, Renderer},
    sessions::Sessions,
    submenu::{self, Hit, Menu, Row, Target},
    system::{self, Audio, NetworkWatch, RadioWatch},
    tab_motion::TabMotion,
};
use std::{
    cell::{Cell, RefCell},
    os::windows::ffi::OsStrExt,
    time::{Duration, Instant},
};
use windows::{
    core::{w, Error, Result, HSTRING, PCWSTR},
    Win32::{
        Foundation::*,
        Graphics::{
            Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS},
            Gdi::*,
        },
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW, WinRT::*},
        UI::{
            Accessibility::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*,
            WindowsAndMessaging::*,
        },
    },
};
use windows_core::BOOL;

mod battery_names;
pub(crate) mod codex_panel;
mod displays;
pub(crate) mod extras;
pub(crate) mod icon;
pub(crate) mod menus;
pub(crate) mod options;
mod preferences;
mod release;
mod settings;
use settings::Settings;
mod startup;
pub(crate) mod timer;
mod tools;
use crate::{
    notifications::Local,
    performance::game::{Game, Heat},
};

const TRAY: u32 = WM_APP + 1;
const FOREGROUND: u32 = WM_APP + 2;
const REPAINT: u32 = WM_APP + 7;
const CONNECT_SESSIONS: u32 = WM_APP + 62;
// winuser.h defines these messages for TrackMouseEvent.
const WM_MOUSEHOVER: u32 = 0x02a1;
const WM_MOUSELEAVE: u32 = 0x02a3;
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
const TIMER_EDGE: usize = 1;
const TIMER_ANIM: usize = 2;
const TIMER_LEAVE: usize = 3;
const TIMER_NOTICE: usize = 4;
const TIMER_PROGRESS: usize = 5;
const TIMER_DIAGNOSTIC: usize = 6;
const TIMER_RADIO_FAILURE: usize = 8;
const TIMER_FULLSCREEN: usize = 9;
const TIMER_DRAG: usize = 10;
const TIMER_LIQUID: usize = 11;
const TIMER_TABS: usize = 12;
const TIMER_CLOCK: usize = 13;
const EDGE_REVEAL_HALF_WIDTH: f32 = 107.0;
const TIMER_DATE: usize = 14;
const TOOL_MOTION: Duration = Duration::from_millis(225);
const TIMER_METRICS: usize = 15;
const TIMER_MENU_SCROLL: usize = 16;
const TIMER_PLAYBACK_BARS: usize = 17;
const TIMER_HINT: usize = 18;
const TIMER_COUNTDOWN: usize = 19;
const TIMER_BT: usize = 20;
const TIMER_BADGE: usize = 21;
const APPS_READY: u32 = WM_APP + 19;
const HINT_MS: u32 = 320;
pub(crate) const DATE_SWAP: Duration = Duration::from_millis(120);
pub(crate) const TAB_RESIZE: Duration = Duration::from_millis(150);
const NOTICE_OPEN_MS: u64 = 190;
const NOTICE_CLOSE_MS: u64 = 160;
pub(crate) const EDGE_NOTICE_OPEN_MS: u64 = 270;
pub(crate) const EDGE_NOTICE_CLOSE_MS: u64 = 210;
const HOTKEY_IDS: [i32; 3] = [1, 2, 3];
const HOTKEYS: [(u32, PCWSTR); 3] = [
    (b'I' as u32, w!("Ctrl + Alt + I")),
    (b'J' as u32, w!("Ctrl + Alt + J")),
    (b'K' as u32, w!("Ctrl + Alt + K")),
];
const MEDIA_FIXTURE_VOLUME: Volume = Volume {
    level: 0.58,
    muted: false,
    available: true,
};

pub const WINDOW_STYLE: WINDOW_EX_STYLE =
    WINDOW_EX_STYLE(WS_EX_LAYERED.0 | WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0);

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static PENDING_CODEX: RefCell<std::collections::VecDeque<(WPARAM, LPARAM)>> = const { RefCell::new(std::collections::VecDeque::new()) };
    static EVENT_WINDOW: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static FOREGROUND_POSTED: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, Copy)]
struct Visual {
    size: (f32, f32),
    reveal: f32,
}

impl Visual {
    fn at(view: View, tab: Tab) -> Self {
        Self {
            size: render::size(view, tab),
            reveal: if matches!(view, View::Panel | View::Notice) {
                1.0
            } else {
                0.0
            },
        }
    }
}

struct Animation {
    from: Visual,
    to: Visual,
    time: Instant,
    duration: Duration,
    open: bool,
    draw: View,
}

impl Animation {
    fn resize_tab(from: Visual, to: Visual) -> Self {
        Self {
            from,
            to,
            time: Instant::now(),
            duration: TAB_RESIZE,
            open: true,
            draw: View::Panel,
        }
    }

    fn sample(&self) -> Visual {
        self.at((self.time.elapsed().as_secs_f32() / self.duration.as_secs_f32()).min(1.0))
    }

    fn crosses_edge(&self) -> bool {
        self.draw == View::Notice
            && (self.from.size.1 < render::COMPACT.1 || self.to.size.1 < render::COMPACT.1)
    }

    fn at(&self, progress: f32) -> Visual {
        // Use exact endpoints, including the settled 1.0 used by the drawing cache.
        if progress >= 1.0 {
            return self.to;
        }
        if progress <= 0.0 {
            return self.from;
        }
        // Reverse the shell curve on collapse so content can leave before the edges.
        let t = if self.crosses_edge() {
            // Ease from the screen edge, then retrace the same path on dismissal.
            let p = if self.open { progress } else { 1.0 - progress };
            let expansion = 1.0 - (1.0 - p).powi(2) * (1.0 + 0.6 * p);
            if self.open {
                expansion
            } else {
                1.0 - expansion
            }
        } else if !self.open {
            progress.powi(3)
        } else if self.from.reveal == 1.0
            && self.to.reveal == 1.0
            && self.to.size.1 < self.from.size.1
        {
            progress * progress * (3.0 - 2.0 * progress)
        } else {
            1.0 - (1.0 - progress).powi(3)
        };
        let lerp = |a, b| a + (b - a) * t;
        let fade = if self.draw == View::Notice && self.open && self.from.reveal == 0.0 {
            ((t - 0.34) / 0.66).clamp(0.0, 1.0)
        } else if self.open && self.from.reveal == 0.0 {
            ((t - 0.63) / 0.37).clamp(0.0, 1.0)
        } else if self.open {
            t
        } else if self.draw == View::Notice {
            (t / 0.66).min(1.0)
        } else {
            (t / 0.37).min(1.0)
        };
        Visual {
            size: (
                lerp(self.from.size.0, self.to.size.0),
                lerp(self.from.size.1, self.to.size.1),
            ),
            reveal: self.from.reveal + (self.to.reveal - self.from.reveal) * fade,
        }
    }
}

pub(crate) fn animation_pose(draw: View, tab: Tab, open: bool, progress: f32) -> ((f32, f32), f32) {
    motion_pose(View::Compact, draw, tab, open, progress)
}

pub(crate) fn edge_notice_pose(open: bool, progress: f32) -> ((f32, f32), f32) {
    motion_pose(View::Hidden, View::Notice, Tab::System, open, progress)
}

fn motion_pose(rest: View, draw: View, tab: Tab, open: bool, progress: f32) -> ((f32, f32), f32) {
    let (from, to) = if open { (rest, draw) } else { (draw, rest) };
    let visual = Animation {
        from: Visual::at(from, tab),
        to: Visual::at(to, tab),
        open,
        draw,
        time: Instant::now(),
        duration: Duration::from_millis(if open { OPEN_MS } else { CLOSE_MS }),
    }
    .at(progress);
    (visual.size, visual.reveal)
}

pub(crate) fn pinned_pose(progress: f32) -> ((f32, f32), f32) {
    let visual = Animation {
        from: Visual {
            size: render::PINNED,
            reveal: 0.0,
        },
        to: Visual::at(View::Panel, Tab::Performance),
        time: Instant::now(),
        duration: Duration::from_millis(OPEN_MS),
        open: true,
        draw: View::Panel,
    }
    .at(progress);
    (visual.size, visual.reveal)
}

pub(crate) fn reversal_pose(tab: Tab, reverse: bool) -> ((f32, f32), f32) {
    let (size, reveal) = animation_pose(View::Panel, tab, true, 0.43);
    let midpoint = Visual { size, reveal };
    let visual = if reverse {
        Animation {
            from: midpoint,
            to: Visual::at(View::Compact, tab),
            time: Instant::now(),
            duration: Duration::from_millis(CLOSE_MS),
            open: false,
            draw: View::Panel,
        }
        .at(0.0)
    } else {
        midpoint
    };
    (visual.size, visual.reveal)
}

pub(crate) fn tab_resize_pose(from: (f32, f32), to: Tab, progress: f32) -> (f32, f32) {
    Animation::resize_tab(
        Visual {
            size: from,
            reveal: 1.,
        },
        Visual::at(View::Panel, to),
    )
    .at(progress)
    .size
}

struct App {
    hwnd: HWND,
    renderer: Renderer,
    dpi: u32,
    fit: f32,
    monitor: MONITORINFO,
    screens: displays::Screens,
    settings: Settings,
    updates: crate::updates::Updates,
    request: Option<release::Request>,
    pace: options::Profile,
    on_battery: bool,
    multiple: bool,
    hotkey: Option<usize>,
    state: Visibility,
    target: View,
    tab: PanelTab,
    codex_installed: bool,
    last_detection: Instant,
    metrics: crate::performance::Display,
    monitor_metrics: crate::performance::Monitor,
    metrics_checked: Option<Instant>,
    activities: crate::activity::Activities,
    codex: codex_panel::Watch,
    badge: Option<crate::activity::Badge>,
    reaction: Option<(crate::activity::Reaction, Instant)>,
    badge_timer: bool,
    steam: Option<crate::steam::Watch>,
    game: Option<Game>,
    links: Option<system::bt::Watch>,
    batteries: system::peripherals::Watch,
    aliases: battery_names::Aliases,
    editor: Option<battery_names::Editor>,
    last_summary: Option<Alert>,
    heat: Heat,
    heat_at: Option<Instant>,
    candidate_pid: Option<u32>,
    pending_summary: bool,
    tab_motion: TabMotion,
    tab_motion_tick: Option<Instant>,
    clock: Option<Reading>,
    date_swap: Option<(Date, Instant)>,
    time_swap: Option<(Reading, Instant)>,
    track_swap: Option<(Music, Instant)>,
    radio_swap: Option<(Connections, Instant)>,
    mute_swap: [Option<(f32, Instant)>; 3],
    tool_motion: Option<([f32; 3], Instant)>,
    prior_tab: Option<Tab>,
    visual: Visual,
    animation: Option<Animation>,
    shown: bool,
    edge_timer: bool,
    edge_armed: bool,
    edge_since: Option<Instant>,
    leave: Option<Instant>,
    notice_deadline: Option<Instant>,
    demo: Option<Music>,
    notice_music: Option<Music>,
    alert: Option<Showing>,
    pending: notifications::Queue,
    history: notifications::History,
    watch: Option<notifications::Watch>,
    catalog: notifications::Catalog,
    apps_loading: Option<std::sync::mpsc::Receiver<Vec<notifications::Source>>>,
    alert_press: Option<Instant>,
    alert_status: notifications::Status,
    visual_fixture: bool,
    tracking: bool,
    dragging: Option<Action>,
    drag_media: Option<(String, String)>,
    hovered: Option<Action>,
    hint: bool,
    hint_deadline: Option<Instant>,
    pressed: Option<Action>,
    repaint_posted: bool,
    progress_timer: bool,
    music: Music,
    music_initialized: bool,
    playback_bars: PlaybackBars,
    playback_bars_timer: bool,
    sessions_requested: bool,
    volume: Volume,
    mic: Volume,
    mic_watch: system::mic::Watch,
    countdown: timer::Timer,
    weather: crate::weather::Watch,
    city_preview: Option<String>,
    minutes: u32,
    timer_finished: bool,
    timer_notice: Option<&'static str>,
    focus_session: bool,
    focus_minutes: u32,
    sessions: Sessions,
    session_volume: Volume,
    liquid: [Liquid; 3],
    liquid_tick: Option<Instant>,
    animate_controls: bool,
    session_index: Option<usize>,
    submenu: Option<Menu>,
    menu_started: Option<(Instant, f32)>,
    bluetooth_list: Option<std::sync::mpsc::Receiver<Result<Vec<system::BluetoothDeviceInfo>>>>,
    bluetooth_devices: Option<Result<Vec<system::BluetoothDeviceInfo>>>,
    bluetooth_refresh_again: bool,
    radio_failed_until: Option<Instant>,
    accessible: crate::accessibility::Accessibility,
    session_serial: usize,
    media_target: Option<(u64, (String, String))>,
    wifi_connected: bool,
    connections: Connections,
    radios: Option<RadioWatch>,
    media: Option<Media>,
    audio: Option<Audio>,
    _network_watch: Option<NetworkWatch>,
    hooks: [HWINEVENTHOOK; 2],
    location_thread: u32,
    tray: NOTIFYICONDATAW,
    tray_size: i32,
    taskbar_created: u32,
    shell: bool,
}

fn report<T, E: std::fmt::Display>(label: &str, result: std::result::Result<T, E>) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(error) => {
            eprintln!("{label}: {error}");
            None
        }
    }
}

unsafe fn monitor() -> MONITORINFO {
    let handle = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let _ = GetMonitorInfoW(handle, &mut info);
    info
}

fn bounds(rect: RECT) -> Bounds {
    Bounds {
        left: rect.left,
        right: rect.right,
        top: rect.top,
        bottom: rect.bottom,
    }
}

unsafe fn foreground_fullscreen(monitor: MONITORINFO) -> bool {
    let active = GetForegroundWindow();
    if active.is_invalid()
        || active == GetDesktopWindow()
        || active == GetShellWindow()
        || IsIconic(active).as_bool()
    {
        return false;
    }
    let mut class = [0u16; 40];
    let len = GetClassNameW(active, &mut class);
    if len > 0
        && [
            "Progman",
            "WorkerW",
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
            "IlhaPessoal",
        ]
        .contains(&String::from_utf16_lossy(&class[..len as usize]).as_str())
    {
        return false;
    }
    let mut frame = RECT::default();
    if DwmGetWindowAttribute(
        active,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        (&mut frame as *mut RECT).cast(),
        size_of::<RECT>() as u32,
    )
    .is_err()
        && GetWindowRect(active, &mut frame).is_err()
    {
        return false;
    }
    let style = GetWindowLongW(active, GWL_STYLE) as u32;
    let framed = IsZoomed(active).as_bool() && style & WS_CAPTION.0 == WS_CAPTION.0;
    fullscreen(
        bounds(frame),
        bounds(monitor.rcMonitor),
        bounds(monitor.rcWork),
        framed,
    )
}

unsafe extern "system" fn win_event(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _: u32,
    _: u32,
) {
    if matches!(
        event,
        EVENT_OBJECT_STATECHANGE | EVENT_OBJECT_LOCATIONCHANGE
    ) && (id_object != OBJID_WINDOW.0 || id_child != 0 || hwnd != GetForegroundWindow())
    {
        return;
    }
    EVENT_WINDOW.with(|window| {
        let own = window.get();
        if hwnd != own && !own.is_invalid() {
            FOREGROUND_POSTED.with(|pending| {
                if !pending.replace(true)
                    && PostMessageW(Some(own), FOREGROUND, WPARAM(0), LPARAM(0)).is_err()
                {
                    pending.set(false);
                }
            });
        }
    });
}

pub unsafe fn set_visible(hwnd: HWND, visible: bool) -> Result<()> {
    if visible {
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )
    } else {
        let _ = ShowWindow(hwnd, SW_HIDE);
        Ok(())
    }
}

unsafe fn add_tray(tray: &NOTIFYICONDATAW) -> bool {
    if Shell_NotifyIconW(NIM_ADD, tray).as_bool() {
        let mut version = *tray;
        version.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &version);
        true
    } else {
        false
    }
}

impl App {
    unsafe fn new(hwnd: HWND, shell: bool) -> Result<Self> {
        let settings = if shell {
            Settings::load(&Settings::path())
        } else {
            Settings::default()
        };
        if shell {
            settings.language.activate();
        }
        let dpi = GetDpiForSystem().clamp(96, 768);
        let monitor = monitor();
        let screen = monitor.rcMonitor;
        let fit =
            render::fit_to_monitor(screen.right - screen.left, screen.bottom - screen.top, dpi);
        let renderer = Renderer::for_monitor(dpi, fit)?;
        let tray_size = icon::tray_size();
        let mut tray = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: TRAY,
            hIcon: icon::load(tray_size)?,
            ..Default::default()
        };
        for (slot, unit) in tray
            .szTip
            .iter_mut()
            .zip(tr("Obsidiana • clique direito para opções").encode_utf16())
        {
            *slot = unit;
        }
        let foreground_hook = if shell {
            if !add_tray(&tray) {
                let error = Error::from_thread();
                let _ = DestroyIcon(tray.hIcon);
                return Err(error);
            }
            EVENT_WINDOW.set(hwnd);
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(win_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        } else {
            HWINEVENTHOOK::default()
        };
        let audio = report(tr("Saída de áudio"), Audio::new(hwnd));
        let volume = audio
            .as_ref()
            .map(|audio| audio.output.read())
            .unwrap_or_default();
        let mic = audio
            .as_ref()
            .map(|audio| audio.input.read())
            .unwrap_or_default();
        let mut mic_watch = system::mic::Watch::default();
        if shell {
            if let Some(audio) = &audio {
                mic_watch.connect(audio, hwnd);
            }
        }
        let mut app = Self {
            hwnd,
            renderer,
            dpi,
            fit,
            monitor,
            screens: displays::Screens::default(),
            settings: settings.clone(),
            updates: Default::default(),
            request: None,
            pace: options::Profile::Balanced,
            on_battery: false,
            multiple: false,
            hotkey: None,
            state: Visibility {
                quiet: settings.quiet,
                ..Default::default()
            },
            target: View::Hidden,
            tab: PanelTab::default(),
            codex_installed: !shell || crate::codex::installed(),
            last_detection: Instant::now(),
            metrics: crate::performance::Display::default(),
            monitor_metrics: crate::performance::Monitor::default(),
            metrics_checked: None,
            links: (shell && settings.extras.bluetooth).then(|| system::bt::Watch::start(hwnd)),
            batteries: Default::default(),
            aliases: if shell {
                battery_names::Aliases::load()
            } else {
                Default::default()
            },
            editor: None,
            activities: Default::default(),
            codex: Default::default(),
            badge: None,
            reaction: None,
            badge_timer: false,
            steam: if shell && settings.extras.downloads {
                crate::steam::Watch::start(hwnd)
            } else {
                None
            },
            candidate_pid: None,
            pending_summary: false,
            game: None,
            last_summary: None,
            heat: Heat::default(),
            heat_at: None,
            tab_motion: TabMotion::new(PanelTab::default().current.slot(settings.extras.order)),
            tab_motion_tick: None,
            clock: None,
            date_swap: None,
            time_swap: None,
            track_swap: None,
            radio_swap: None,
            mute_swap: [None; 3],
            tool_motion: None,
            prior_tab: None,
            visual: Visual::at(View::Hidden, Tab::System),
            animation: None,
            shown: false,
            edge_timer: false,
            edge_armed: true,
            edge_since: None,
            leave: None,
            notice_deadline: None,
            demo: None,
            notice_music: None,
            alert: None,
            pending: Default::default(),
            history: Default::default(),
            watch: None,
            catalog: Default::default(),
            apps_loading: None,
            alert_press: None,
            alert_status: Default::default(),
            visual_fixture: false,
            tracking: false,
            dragging: None,
            drag_media: None,
            hovered: None,
            hint: false,
            hint_deadline: None,
            pressed: None,
            repaint_posted: false,
            progress_timer: false,
            music: Music::default(),
            music_initialized: false,
            playback_bars: PlaybackBars::default(),
            playback_bars_timer: false,
            sessions_requested: false,
            volume,
            mic,
            mic_watch,
            countdown: Default::default(),
            weather: Default::default(),
            city_preview: None,
            minutes: 5,
            timer_finished: false,
            timer_notice: None,
            focus_session: false,
            focus_minutes: 25,
            sessions: Sessions::default(),
            session_volume: Volume::default(),
            liquid: [Liquid::at(0.0); 3],
            liquid_tick: None,
            animate_controls: client_animation_enabled(),
            session_index: None,
            submenu: None,
            menu_started: None,
            bluetooth_list: None,
            bluetooth_devices: None,
            bluetooth_refresh_again: false,
            radio_failed_until: None,
            accessible: crate::accessibility::Accessibility::default(),
            session_serial: 0,
            media_target: None,
            wifi_connected: system::wifi_connected(),
            connections: Connections::default(),
            radios: report(tr("Observador de rádios"), RadioWatch::new(hwnd)),
            media: report(tr("Observador de mídia"), Media::new(hwnd)),
            audio,
            _network_watch: report(tr("Observador de rede"), NetworkWatch::new(hwnd)),
            hooks: [foreground_hook, HWINEVENTHOOK::default()],
            location_thread: 0,
            tray,
            tray_size,
            taskbar_created: if shell {
                RegisterWindowMessageW(w!("TaskbarCreated"))
            } else {
                0
            },
            shell,
        };
        app.apply_visibility();
        if shell {
            app.discover_screens()?;
            app.power_changed();
            for hotkey in [
                settings.hotkey,
                (settings.hotkey + 1) % 3,
                (settings.hotkey + 2) % 3,
            ] {
                if app.set_hotkey(hotkey) {
                    break;
                }
            }
            if app.hotkey != Some(settings.hotkey) {
                app.hotkey_warning();
            }
            app.state.fullscreen = foreground_fullscreen(app.monitor);
            app.listen();
            app.watch_foreground_location();
            // Some windows resize in place without delivering an accessibility event.
            if SetTimer(Some(hwnd), TIMER_FULLSCREEN, 1000, None) == 0 {
                return Err(Error::from_thread());
            }
        }
        Ok(app)
    }

    unsafe fn watch_foreground_location(&mut self) {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        if thread == self.location_thread {
            return;
        }
        if !self.hooks[1].is_invalid() {
            let _ = UnhookWinEvent(self.hooks[1]);
        }
        self.hooks[1] = if thread == 0 {
            HWINEVENTHOOK::default()
        } else {
            SetWinEventHook(
                EVENT_OBJECT_STATECHANGE,
                EVENT_OBJECT_LOCATIONCHANGE,
                None,
                Some(win_event),
                0,
                thread,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        self.location_thread = thread;
    }

    unsafe fn hotkey_warning(&self) {
        if !self.shell {
            return;
        }
        let mut alert = self.tray;
        alert.uFlags = NIF_INFO;
        alert.dwInfoFlags = NIIF_WARNING;
        let message = if let Some(i) = self.hotkey {
            tr_format!(
                "Use Ctrl + Alt + {}. Você pode trocar o atalho pela bandeja.",
                ["I", "J", "K"][i]
            )
        } else {
            tr("Abra a Ilha pela bandeja e escolha outro atalho.").to_string()
        };
        for (slot, unit) in alert
            .szInfoTitle
            .iter_mut()
            .zip(tr("Atalho da Ilha indisponível").encode_utf16())
        {
            *slot = unit;
        }
        for (slot, unit) in alert.szInfo.iter_mut().zip(message.encode_utf16()) {
            *slot = unit;
        }
        let _ = Shell_NotifyIconW(NIM_MODIFY, &alert);
    }

    unsafe fn set_hotkey(&mut self, index: usize) -> bool {
        if self.hotkey == Some(index) {
            return true;
        }
        if report(
            tr("Atalho indisponível"),
            RegisterHotKey(
                Some(self.hwnd),
                HOTKEY_IDS[index],
                MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                HOTKEYS[index].0,
            ),
        )
        .is_none()
        {
            return false;
        }
        if let Some(old) = self.hotkey.replace(index) {
            let _ = UnregisterHotKey(Some(self.hwnd), HOTKEY_IDS[old]);
        }
        true
    }

    fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0 * self.fit
    }

    fn center(&self) -> i32 {
        self.monitor.rcMonitor.left
            + (self.monitor.rcMonitor.right - self.monitor.rcMonitor.left) / 2
    }

    unsafe fn watch_progress(&mut self, visible: bool) {
        let needed = visible
            && self.active_panel()
            && self.tab.current == Tab::Music
            && self.submenu.is_none()
            && self.music.playing
            && self.music.progress.is_some_and(|progress| {
                progress.position(true, Instant::now()) < progress.duration
            });
        if needed && !self.progress_timer {
            self.progress_timer = SetTimer(Some(self.hwnd), TIMER_PROGRESS, 1000, None) != 0;
        } else if !needed && self.progress_timer {
            let _ = KillTimer(Some(self.hwnd), TIMER_PROGRESS);
            self.progress_timer = false;
        }
    }

    unsafe fn stop_clock(&mut self) {
        if self.clock.take().is_some() {
            let _ = KillTimer(Some(self.hwnd), TIMER_CLOCK);
        }
        self.stop_date_swap();
    }

    unsafe fn stop_date_swap(&mut self) {
        self.date_swap = None;
        self.time_swap = None;
        self.track_swap = None;
        self.radio_swap = None;
        self.mute_swap = [None; 3];
        self.tool_motion = None;
        let _ = KillTimer(Some(self.hwnd), TIMER_DATE);
    }

    unsafe fn refresh_batteries(&mut self) {
        if !self.shell || self.visual_fixture {
            return;
        }
        let details = self
            .submenu
            .as_ref()
            .is_some_and(|menu| menu.kind == Action::Batteries && !menu.closing);
        let visible = self.target == View::Panel
            && self.tab.current == Tab::Home
            && (self.submenu.is_none() || details);
        if self.batteries.update(self.hwnd, visible) && visible {
            if details {
                self.rebuild_submenu(true);
            }
            self.dirty();
        }
    }

    unsafe fn battery_notice(&mut self) -> Result<()> {
        if self.state.notice
            || self.animation.is_some()
            || self.state.view() == View::Panel
            || self.listener_paused()
            || self.focusing()
        {
            return Ok(());
        }
        // Pick one fresh reading at a time. A delayed notice must not outlive its device.
        if let Some((b, percent)) = self.batteries.next_low() {
            let id = b.id;
            self.start_alert(Alert::battery(
                b.kind,
                self.aliases.display(id, &b.name),
                percent,
            ));
            if self.state.notice {
                self.batteries.warned(id);
                self.reconcile(false)?;
            }
        }
        Ok(())
    }

    unsafe fn refresh_clock(&mut self) {
        self.refresh_batteries();
        self.refresh_weather();
        if self.target == View::Hidden {
            self.stop_clock();
            return;
        }
        if self.target != View::Panel {
            if !self
                .animation
                .as_ref()
                .is_some_and(|motion| motion.draw == View::Panel)
            {
                self.stop_clock();
            } else if self.clock.is_some() {
                let _ = KillTimer(Some(self.hwnd), TIMER_CLOCK);
            }
            return;
        }
        let (now, interval) = Reading::now();
        if self.tab.current != Tab::Home || self.submenu.is_some() {
            if self.tab.current == Tab::Weather && !self.settings.city.is_empty() {
                let _ = SetTimer(Some(self.hwnd), TIMER_CLOCK, interval, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), TIMER_CLOCK);
            }
            self.clock = Some(now);
            self.time_swap = None;
            self.date_swap = None;
            return;
        }
        if let Some(previous) = self.clock.filter(|previous| *previous != now) {
            if self.animate_controls
                && self.tab.current == Tab::Home
                && SetTimer(Some(self.hwnd), TIMER_DATE, self.animation_step(), None) != 0
            {
                let start = Instant::now();
                self.time_swap = Some((previous, start));
                if previous.date != now.date && self.active_panel() && self.tab.current == Tab::Home
                {
                    self.date_swap = Some((previous.date, start));
                }
            }
        }
        if self.clock.replace(now) != Some(now) {
            self.dirty();
        }
        let _ = SetTimer(Some(self.hwnd), TIMER_CLOCK, interval, None);
    }

    fn panel_connections(&self) -> Connections {
        let mut connections = self.connections;
        if self.wifi_connected {
            connections.wifi = RadioStatus::Connected;
        }
        connections
    }

    unsafe fn animate_radio(&mut self, previous: Connections) {
        if self.animate_controls
            && self.target == View::Panel
            && self.tab.current == Tab::System
            && previous != self.panel_connections()
            && SetTimer(Some(self.hwnd), TIMER_DATE, self.animation_step(), None) != 0
        {
            self.radio_swap = Some((previous, Instant::now()));
        }
    }

    unsafe fn animate_mute(&mut self, index: usize, previous: Volume, current: Volume) {
        if self.animate_controls
            && self.target == View::Panel
            && self.submenu.is_none()
            && ((index == 2 && self.tab.current == Tab::Music)
                || (index < 2 && matches!(self.tab.current, Tab::Home | Tab::System)))
            && previous.available
            && current.available
            && previous.muted != current.muted
            && SetTimer(Some(self.hwnd), TIMER_DATE, self.animation_step(), None) != 0
        {
            let now = Instant::now();
            let old = self.mute_swap[index].map(|(from, start)| (from, now.duration_since(start)));
            self.mute_swap[index] = Some((render::mute_fraction(previous.muted, old), now));
        } else if !current.available || previous.muted != current.muted {
            self.mute_swap[index] = None;
        }
    }

    unsafe fn update_liquid(&mut self, show: bool) {
        let now = Instant::now();
        let elapsed = self
            .liquid_tick
            .map_or(0.0, |last| now.duration_since(last).as_secs_f32());
        let mut moving = false;
        let endpoints = matches!(self.tab.current, Tab::Home | Tab::System);
        for (index, (volume, action, on_tab)) in [
            (self.volume, Action::Volume, endpoints),
            (self.mic, Action::MicVolume, endpoints),
            (
                self.media_volume(),
                Action::MediaVolume,
                self.tab.current == Tab::Music && self.music.session != 0,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let bar = &mut self.liquid[index];
            if !show || !on_tab || (!volume.available && index != 2) {
                *bar = Liquid::at(volume.level);
                continue;
            }
            if !volume.available || !self.animate_controls || self.dragging == Some(action) {
                bar.set_level(volume.level);
            } else {
                moving |= bar.advance(volume.level, elapsed);
            }
            moving |= bar.interact(
                self.dragging.or(self.hovered) == Some(action),
                index < 2 && self.pressed == Some([Action::Mute, Action::MicMute][index]),
                if self.animate_controls { elapsed } else { 1. },
            );
        }
        if let Some(menu) = self.submenu.as_mut().filter(|m| m.kind == Action::Mixer) {
            moving |= menu.advance_audio(
                elapsed,
                self.animate_controls && !menu.closing && self.target == View::Panel,
            );
        }
        if moving {
            if self.liquid_tick.is_some()
                || SetTimer(Some(self.hwnd), TIMER_LIQUID, self.animation_step(), None) != 0
            {
                self.liquid_tick = Some(now);
            } else {
                if let Some(menu) = self.submenu.as_mut().filter(|m| m.kind == Action::Mixer) {
                    menu.advance_audio(0., false);
                }
                self.liquid = [
                    Liquid::at(self.volume.level),
                    Liquid::at(self.mic.level),
                    Liquid::at(self.media_volume().level),
                ];
            }
        } else if self.liquid_tick.take().is_some() {
            let _ = KillTimer(Some(self.hwnd), TIMER_LIQUID);
        }
    }

    fn needs_sessions(&self) -> bool {
        if self.visual_fixture || self.audio.is_none() {
            return false;
        }
        if let Some(menu) = &self.submenu {
            return self.target == View::Panel && menu.kind == Action::Mixer;
        }
        if self.music.session == 0 || self.music.source.is_empty() || self.music.competing_source {
            return false;
        }
        match self.target {
            View::Panel => {
                self.tab.current == Tab::Music
                    || (self.prior_tab.is_some()
                        && self.layout().order[self.tab_motion.page().slot.index()] == Tab::Music)
            }
            View::Compact => {
                self.settings.extras.capsule.music
                    && self.badge.is_none()
                    && !self.metrics.pinned
                    && self.animate_controls
                    && self.music.playing
            }
            _ => false,
        }
    }

    fn connect_sessions(&mut self) {
        if let Some(audio) = &self.audio {
            self.sessions.connect(audio, self.hwnd);
            self.refresh_session_target();
        }
    }

    // Defer endpoint enumeration until after the first frame. Recheck demand on
    // dispatch because a fast redirect or a notification can hide the consumer.
    unsafe fn sync_sessions(&mut self) {
        let wanted = self.needs_sessions();
        if wanted == self.sessions_requested {
            return;
        }
        self.sessions_requested = wanted;
        if !wanted {
            self.sessions = Sessions::default();
            self.refresh_session_target();
        } else if !self.sessions.connected() {
            self.sessions_requested =
                PostMessageW(Some(self.hwnd), CONNECT_SESSIONS, WPARAM(0), LPARAM(0)).is_ok();
        }
    }

    unsafe fn set_playback_bars_timer(&mut self, needed: bool) {
        if needed && !self.playback_bars_timer {
            self.playback_bars_timer = SetTimer(
                Some(self.hwnd),
                TIMER_PLAYBACK_BARS,
                self.meter_step(),
                None,
            ) != 0;
        } else if !needed && self.playback_bars_timer {
            let _ = KillTimer(Some(self.hwnd), TIMER_PLAYBACK_BARS);
            self.playback_bars_timer = false;
        }
    }

    unsafe fn compact_playback_bars(&mut self, draw: View, now: Instant) -> Option<[f32; 9]> {
        if self.music.session == 0 {
            self.set_playback_bars_timer(false);
            self.playback_bars.suspend();
            self.playback_bars.heights = DOTS;
            return None;
        }
        let playing = self.music.playing;
        let still = if playing { REST } else { DOTS };
        if !self.settings.extras.capsule.music
            || draw != View::Compact
            || self.metrics.pinned
            || self.badge.is_some()
        {
            self.set_playback_bars_timer(false);
            self.playback_bars.suspend();
            if !playing || !self.animate_controls {
                self.playback_bars.heights = still;
            }
            let transitioning = self.animation.is_some()
                && self.settings.extras.capsule.music
                && !self.metrics.pinned
                && matches!(draw, View::Panel | View::Notice);
            return transitioning.then_some(self.playback_bars.heights);
        }
        if !self.animate_controls {
            self.set_playback_bars_timer(false);
            self.playback_bars.suspend();
            self.playback_bars.heights = still;
            return Some(still);
        }
        let session = self
            .session_index
            .and_then(|index| self.sessions.entries.get(index));
        let needed = self
            .playback_bars
            .update(now, playing, || session.and_then(|session| session.peak()));
        self.set_playback_bars_timer(needed);
        Some(if needed && !self.playback_bars_timer {
            still
        } else {
            self.playback_bars.heights
        })
    }

    unsafe fn paint(&mut self) -> Result<()> {
        let now = Instant::now();
        if self.reaction.is_some_and(|(_, at)| {
            self.target != View::Compact || now.duration_since(at) >= Duration::from_millis(1600)
        }) {
            self.reaction = None;
            self.refresh_badge();
        }
        let work = self.animate_controls
            && ((self.target == View::Compact
                && matches!(
                    self.badge,
                    Some(crate::activity::Badge::Work(_) | crate::activity::Badge::Reaction(..))
                ))
                || (self.codex_open() && self.codex.panel.moving(now)));
        if work != self.badge_timer {
            if work {
                self.badge_timer = SetTimer(
                    Some(self.hwnd),
                    TIMER_BADGE,
                    if self.pace == options::Profile::Eco {
                        150
                    } else {
                        80
                    },
                    None,
                ) != 0;
            } else {
                let _ = KillTimer(Some(self.hwnd), TIMER_BADGE);
                self.badge_timer = false;
            }
        }
        let prefs = self.settings.extras;
        self.renderer
            .personalize(prefs.bars, prefs.accent, prefs.clock, prefs.order);
        self.renderer.set_layout(self.layout());
        if let Some(last) = self.tab_motion_tick {
            // A final resize tick may precede the page swap. Reapply the natural
            // height every frame so a temporary floor cannot become the resting size.
            if self.animation.is_none() && self.target == View::Panel {
                self.visual = Visual::at(View::Panel, self.tab.current);
            }
            self.tab_motion
                .advance(now.duration_since(last).as_secs_f32());
            if self.tab_motion.moving() {
                self.tab_motion_tick = Some(now);
            } else {
                self.settle_tabs();
            }
        }
        self.sync_sessions();
        self.update_liquid(self.active_panel() && self.submenu.is_none());
        let hidden = self.target == View::Hidden && self.animation.is_none();
        if hidden {
            self.route_notice(false)?;
            self.compact_playback_bars(View::Hidden, now);
            if self.shown {
                set_visible(self.hwnd, false)?;
                self.shown = false;
                self.tracking = false;
            }
            self.watch_progress(false);
            self.accessible
                .update(crate::accessibility::State::default());
            if !self.screens.mirrored() {
                return Ok(());
            }
        }
        let draw = if let Some(animation) = &self.animation {
            self.visual = animation.sample();
            animation.draw
        } else {
            self.target
        };
        if self.prior_tab.is_some() && self.active_panel() {
            self.visual.size.1 = self.tab_motion.fit(self.visual.size.1, self.layout().order);
        }
        self.route_notice(draw == View::Notice)?;
        let compact_bars = self.compact_playback_bars(draw, now);
        let style = WINDOW_STYLE.0
            | if draw == View::Notice
                && (self.alert.as_ref().is_none_or(|a| a.item.local.is_some())
                    || !self.state.notice)
            {
                WS_EX_TRANSPARENT.0
            } else {
                0
            };
        if GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32 != style {
            SetWindowLongW(self.hwnd, GWL_EXSTYLE, style as i32);
            SetWindowPos(
                self.hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            )?;
        }
        let frame = Frame {
            capsule: prefs.capsule,
            weather: (!self.settings.city.is_empty()).then_some(&self.weather),
            timers: self.timer_panel(),
            view: draw,
            badge: self.badge.filter(|b| {
                draw == View::Compact
                    || self.metrics.pinned
                    || matches!(b, crate::activity::Badge::Timer(..))
            }),
            badge_motion: self.animate_controls,
            codex: self.codex.panel,
            edge_notice: self.animation.as_ref().is_some_and(|a| {
                a.crosses_edge() || (draw == View::Notice && self.state.fullscreen)
            }),
            tab: self.tab.current,
            size: self.visual.size,
            reveal: self.visual.reveal,
            tab_motion: Some(&self.tab_motion),
            clock: self.clock,
            batteries: &self.batteries.levels,
            now,
            prior_tab: self.prior_tab,
            clock_motion: self
                .time_swap
                .map(|(previous, start)| (previous, start.elapsed())),
            track_motion: self
                .track_swap
                .as_ref()
                .map(|(previous, start)| (previous, start.elapsed())),
            date_motion: self.date_swap.map(|(date, start)| {
                (
                    date,
                    (start.elapsed().as_secs_f32() / DATE_SWAP.as_secs_f32()).min(1.),
                )
            }),
            page_reveal: self.page_progress(),
            alert: self.alert.as_ref().filter(|_| draw == View::Notice),
            alerts_active: matches!(
                self.alert_status,
                notifications::Status::Events | notifications::Status::Poll
            ),
            music: if draw == View::Notice {
                self.notice_music.as_ref().unwrap_or(&self.music)
            } else {
                &self.music
            },
            compact_bars,
            volume: self.volume,
            mic: self.mic,
            mic_indicator: self.mic_watch.indicator(self.mic),
            media_volume: self.media_volume(),
            liquid: Some(self.liquid),
            dragging: self.dragging,
            media_width: self.liquid[2].emphasis.value(),
            radio_failed: self.radio_failed_until.is_some(),
            output: if self.visual_fixture {
                tr("Alto-falantes")
            } else {
                self.audio.as_ref().map_or("", |audio| &audio.output.name)
            },
            input: if self.visual_fixture {
                tr("Microfone")
            } else {
                self.audio.as_ref().map_or("", |audio| &audio.input.name)
            },
            connections: self.panel_connections(),
            radio_motion: self
                .radio_swap
                .map(|(previous, start)| (previous, start.elapsed())),
            mute_motion: self
                .mute_swap
                .map(|motion| motion.map(|(previous, start)| (previous, start.elapsed()))),
            hover: self.hovered,
            hint: self.hint,
            pressed: self.pressed,
            metrics: Some(&self.metrics),
            submenu: self
                .submenu
                .as_ref()
                .filter(|_| draw == View::Panel)
                .map(|menu| (menu, self.menu_progress())),
            metrics_compact: self.metrics.pinned
                && draw != View::Notice
                && (self.target == View::Compact
                    || self
                        .animation
                        .as_ref()
                        .is_some_and(|a| a.from.size == prefs.capsule.size())
                    || (self.target == View::Panel && self.tab.current == Tab::Performance)),
        };
        let center = self.center();
        let top = self.monitor.rcMonitor.top;
        self.screens
            .paint(&frame, prefs, &self.music, self.badge, self.metrics.pinned);
        if hidden {
            return Ok(());
        }
        let extent = self.renderer.present(self.hwnd, center, top, &frame)?;
        if !self.shown {
            set_visible(self.hwnd, true)?;
            self.shown = true;
        }
        let left = center - extent.cx / 2;
        let scale = self.scale() as f64;
        let mut accessible = crate::accessibility::State {
            active: self.active_panel(),
            pinned_temps: (frame.metrics_compact && draw == View::Compact).then(|| {
                [0, 3].map(|i| {
                    self.metrics.snapshot.temperatures_at(frame.now)[usize::from(i == 3)]
                        .filter(|_| prefs.capsule.temps && prefs.capsule.visible[i])
                })
            }),
            codex_activity: if draw == View::Compact {
                match frame.badge {
                    Some(crate::activity::Badge::Timer(..)) => Some(if self.focusing() {
                        tr("Concentração")
                    } else {
                        tr("Contador")
                    }),
                    Some(crate::activity::Badge::Work(_)) => Some(tr("Codex trabalhando")),
                    Some(crate::activity::Badge::Question(_)) => Some(tr("Codex aguarda você")),
                    Some(crate::activity::Badge::Reaction(kind, _)) => Some(kind.label()),
                    _ => None,
                }
            } else {
                None
            },
            microphone: frame.mic_indicator.map(|s| match s {
                system::mic::Indicator::Muted => tr("Microfone silenciado"),
                system::mic::Indicator::InUse => tr("Microfone em uso"),
            }),
            media_serial: self.session_serial,
            frame: UiaRect {
                left: left as f64,
                top: top as f64,
                width: extent.cx as f64,
                height: extent.cy as f64,
            },
            ..Default::default()
        };
        if let Some(menu) = self
            .submenu
            .as_ref()
            .filter(|menu| !menu.closing && self.menu_progress() > 0.50)
        {
            accessible.menu = self.accessible_menu(menu, accessible.frame, scale);
        }
        if accessible.active && self.submenu.is_none() {
            accessible.menu = self.panel_controls(accessible.frame, scale);
            if self.tab.current == Tab::Performance {
                let pin = render::PIN_BUTTON;
                accessible.performance_pin = Some((
                    self.metrics.pinned,
                    UiaRect {
                        left: left as f64 + pin.left as f64 * scale,
                        top: top as f64 + pin.top as f64 * scale,
                        width: (pin.right - pin.left) as f64 * scale,
                        height: (pin.bottom - pin.top) as f64 * scale,
                    },
                ));
            }
            for (i, action) in [Action::Volume, Action::MicVolume, Action::MediaVolume]
                .into_iter()
                .enumerate()
            {
                if !self.page_ready()
                    || !matches!(self.tab.current, Tab::Home | Tab::System | Tab::Music)
                {
                    break;
                }
                if (self.tab.current == Tab::Music) != (action == Action::MediaVolume) {
                    continue;
                }
                if action == Action::MediaVolume && self.music.session == 0 {
                    continue;
                }
                let area = if action == Action::MediaVolume {
                    render::media_bar(frame.media_width)
                } else {
                    render::volume_bounds(self.tab.current, action)
                };
                accessible.bars[i] = Some((
                    self.current_volume(action),
                    UiaRect {
                        left: left as f64 + area.left as f64 * scale,
                        top: top as f64 + area.top as f64 * scale,
                        width: (area.right - area.left) as f64 * scale,
                        height: (area.bottom - area.top) as f64 * scale,
                    },
                ));
            }
        }
        self.accessible.update(accessible);
        self.watch_progress(true);
        Ok(())
    }

    unsafe fn dirty(&mut self) {
        if (self.shown || self.screens.mirrored()) && !self.repaint_posted {
            self.repaint_posted =
                PostMessageW(Some(self.hwnd), REPAINT, WPARAM(0), LPARAM(0)).is_ok();
        }
    }

    unsafe fn move_visual(&mut self, next: Animation, animate: bool) {
        // A tab redirect must not keep resetting the active resize timer's deadline.
        let resizing = self.prior_tab.is_some() && self.animation.is_some();
        if animate
            && self.animate_controls
            && (resizing || SetTimer(Some(self.hwnd), TIMER_ANIM, self.animation_step(), None) != 0)
        {
            self.animation = Some(next);
        } else {
            self.animation = None;
            self.visual = next.to;
            let _ = KillTimer(Some(self.hwnd), TIMER_ANIM);
        }
    }

    unsafe fn settle_tabs(&mut self) {
        self.tab_motion = TabMotion::new(self.tab.current.slot(self.layout().order));
        self.prior_tab = None;
        if self.tab_motion_tick.take().is_some() {
            let _ = KillTimer(Some(self.hwnd), TIMER_TABS);
        }
    }

    unsafe fn move_tab_marker(&mut self, previous: Tab) {
        if previous == self.tab.current || self.submenu.is_some() {
            return;
        }
        if !matches!(self.hovered, Some(Action::Select(_))) {
            self.set_hover(None);
        }
        if self.target == View::Panel {
            let from = if self.prior_tab.is_some() {
                self.visual
            } else {
                self.animation
                    .as_ref()
                    .map_or(self.visual, Animation::sample)
            };
            let to = Visual::at(View::Panel, self.tab.current);
            if from.size != to.size || from.reveal != to.reveal || self.animation.is_some() {
                self.move_visual(
                    Animation::resize_tab(from, to),
                    from.size != to.size || from.reveal != to.reveal,
                );
            }
        }
        self.refresh_clock();
        self.update_codex(false);
        self.watch_metrics();
        self.dirty();
        if !self.active_panel() || !self.animate_controls {
            self.settle_tabs();
            return;
        }
        if self.prior_tab.is_none() {
            self.tab_motion = TabMotion::new(previous.slot(self.layout().order));
        }
        if self.tab_motion_tick.is_some()
            || SetTimer(Some(self.hwnd), TIMER_TABS, self.animation_step(), None) != 0
        {
            let now = Instant::now();
            let dt = self
                .tab_motion_tick
                .map_or(0., |last| now.duration_since(last).as_secs_f32());
            self.tab_motion.redirect(
                dt,
                self.tab.current,
                self.layout().order,
                self.visual.size.1,
            );
            self.tab_motion_tick = Some(now);
            self.prior_tab = Some(previous);
        } else {
            self.settle_tabs();
        }
    }

    fn watch_metrics(&mut self) {
        self.refresh_profile();
        use crate::performance::Demand;
        let playing = self.game.as_ref().is_some_and(Game::active);
        let panel = self.target == View::Panel && self.tab.current == Tab::Performance;
        if panel {
            let line = self
                .game
                .as_ref()
                .filter(|_| self.settings.extras.game)
                .map(|game| game.line(Instant::now()));
            if self.metrics.game_line != line {
                self.metrics.game_line = line;
                unsafe { self.dirty() }
            }
        } else {
            self.metrics.game_line = None;
        }
        let active = if self.visual_fixture {
            Demand::Off
        } else if panel || self.metrics.pinned {
            let fps = panel
                || self.settings.extras.capsule.visible[2]
                || playing && self.settings.extras.game;
            match (playing, fps) {
                (true, true) => Demand::FullGame,
                (true, false) => Demand::ResourcesGame,
                (false, true) => Demand::Full,
                (false, false) => Demand::Resources,
            }
        } else if playing && self.settings.extras.game {
            Demand::Game
        } else if self.shell && self.settings.extras.heat {
            if playing {
                Demand::GameSensors
            } else {
                Demand::Sensors
            }
        } else {
            Demand::Off
        };
        self.monitor_metrics
            .demand(self.hwnd, active, self.pace == options::Profile::Eco);
    }

    unsafe fn reconcile(&mut self, animate: bool) -> Result<()> {
        self.reconcile_to(animate, None)
    }

    unsafe fn reconcile_to(&mut self, animate: bool, initial_tab: Option<Tab>) -> Result<()> {
        self.sync_listener();
        if self.state.view() != View::Panel && !self.state.notice && !self.listener_paused() {
            if let Some(title) = self.timer_notice.take() {
                self.start_alert(Alert::local(Local::Timer, title, tr("Contagem concluída")));
            }
        }
        let own_notice = self.alert.as_ref().is_some_and(|a| {
            matches!(
                a.item.local,
                Some(Local::Heat | Local::Game | Local::Timer | Local::Battery(_))
            )
        }) && self.state.notice;
        if self.suspended() {
            self.pending.clear();
        } else if self.state.view() != View::Panel && !self.state.notice {
            if let Some(alert) = self.pending.pop(Instant::now()) {
                self.start_alert(alert);
            }
        }
        let target = match self.state.view() {
            View::Notice | View::Hidden if self.metrics.pinned && !own_notice => View::Compact,
            other => other,
        };
        if target != self.target {
            if target != View::Panel {
                self.end_drag();
                self.clear_submenu();
            }
            if target == View::Panel {
                // Retry a failed compact meter on open, never on every frame.
                self.sessions_requested &= self.sessions.connected();
                self.tab
                    .open(self.music.playing && self.layout().contains(Tab::Music));
                if let Some(tab) = initial_tab {
                    self.tab.select(tab);
                } else if self.metrics.pinned {
                    self.tab.select(Tab::Performance);
                }
                self.tab.current = self.layout().fallback(self.tab.current);
            }
            self.settle_tabs();
            // Hidden is a separate rest state from Compact. Never reveal a
            // suppressed notice when quiet mode switches on mid-transition.
            let edge_notice = matches!(
                (self.target, target),
                (View::Hidden, View::Notice) | (View::Notice, View::Hidden)
            ) && !self.suspended();
            let notice_motion = !self.metrics.pinned
                && (edge_notice
                    || matches!(
                        (self.target, target),
                        (View::Compact, View::Notice) | (View::Notice, View::Compact)
                    ));
            let open = matches!(target, View::Panel | View::Notice);
            let mut from = self
                .animation
                .as_ref()
                .map_or(self.visual, Animation::sample);
            if self.target == View::Hidden && !edge_notice {
                from.size.1 = render::COMPACT.1;
            }
            let mut to = Visual::at(target, self.tab.current);
            if target == View::Compact && self.metrics.pinned {
                to.size = self.settings.extras.capsule.size();
            }
            if target == View::Panel
                && self.target != View::Panel
                && (self.target == View::Notice
                    || self
                        .animation
                        .as_ref()
                        .is_some_and(|anim| anim.draw == View::Notice))
            {
                from.reveal = 0.0;
            }
            let duration = match (notice_motion, open) {
                (true, true) if edge_notice => EDGE_NOTICE_OPEN_MS,
                (true, false) if edge_notice => EDGE_NOTICE_CLOSE_MS,
                (true, true) => NOTICE_OPEN_MS,
                (true, false) => NOTICE_CLOSE_MS,
                (false, true) => OPEN_MS,
                (false, false) if self.metrics.pinned => 190,
                (false, false) => CLOSE_MS,
            };
            self.move_visual(
                Animation {
                    from,
                    to,
                    time: Instant::now(),
                    open,
                    draw: if notice_motion {
                        View::Notice
                    } else {
                        View::Panel
                    },
                    duration: Duration::from_millis(duration),
                },
                (animate
                    && (open || self.target == View::Panel)
                    && target != View::Notice
                    && self.target != View::Notice)
                    || notice_motion,
            );
            if target != View::Notice && (!notice_motion || self.animation.is_none()) {
                self.notice_music = None;
                self.alert = None;
            }
            if target == View::Notice {
                self.tracking = false;
                let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_CANCEL | TME_HOVER | TME_LEAVE,
                    hwndTrack: self.hwnd,
                    dwHoverTime: 0,
                });
            }
            self.target = target;
            self.update_codex(false);
            self.watch_metrics();
            self.refresh_clock();
            self.set_hover(None);
            self.pressed = None;
            self.paint()?;
        }
        if !self.shown && self.screens.mirrored() && self.target == View::Hidden {
            self.dirty();
        }
        let need_edge =
            self.target == View::Hidden && self.animation.is_none() && self.state.fullscreen;
        if need_edge && !self.edge_timer {
            self.edge_since = None;
            self.edge_timer = SetTimer(Some(self.hwnd), TIMER_EDGE, EDGE_POLL_MS, None) != 0;
        } else if !need_edge && self.edge_timer {
            let _ = KillTimer(Some(self.hwnd), TIMER_EDGE);
            self.edge_timer = false;
        }
        Ok(())
    }

    unsafe fn refresh_tray(&mut self, recreated: bool) {
        let size = icon::tray_size();
        if size == self.tray_size && !recreated {
            return;
        }
        let mut update = self.tray;
        if size != self.tray_size {
            update.hIcon = icon::load(size).unwrap_or(self.tray.hIcon);
        }
        // Explorer can announce TaskbarCreated on a DPI change with the old entry still present.
        let accepted =
            (recreated && add_tray(&update)) || Shell_NotifyIconW(NIM_MODIFY, &update).as_bool();
        if update.hIcon != self.tray.hIcon {
            if accepted {
                self.tray_size = size;
                std::mem::swap(&mut self.tray.hIcon, &mut update.hIcon);
            }
            let _ = DestroyIcon(update.hIcon);
        }
    }

    unsafe fn refresh_display(&mut self) -> Result<()> {
        if self.shell {
            self.refresh_tray(false);
            self.discover_screens()?;
        }
        self.fullscreen_changed()?;
        self.paint()
    }

    unsafe fn fullscreen_changed(&mut self) -> Result<()> {
        if self.editor.is_some() {
            return Ok(());
        }
        self.watch_foreground_location();
        let repositioned = self.multiple && self.set_home(false)?;
        let fullscreen = foreground_fullscreen(self.home_screen());
        if fullscreen == self.state.fullscreen {
            if repositioned {
                self.paint()?;
            }
            return Ok(());
        }
        self.state.fullscreen = fullscreen;
        self.candidate_pid = None;
        self.state.interaction = false;
        self.state.pinned = false;
        self.edge_armed = true;
        self.leave = None;
        self.end_drag();
        if fullscreen && self.state.quiet {
            self.stop_notice();
        }
        self.reconcile(false)
    }

    fn suspended(&self) -> bool {
        self.metrics.pinned || self.listener_paused()
    }

    fn listener_paused(&self) -> bool {
        self.state.fullscreen && self.state.quiet
    }

    fn sync_listener(&mut self) {
        if self.shell
            && self.settings.alerts.active()
            && (self.listener_paused() != (self.alert_status == notifications::Status::Paused))
        {
            self.listen();
        }
    }

    fn listen(&mut self) {
        self.watch = None;
        self.alert_status = notifications::Status::Off;
        if self.shell && self.settings.alerts.active() {
            if self.listener_paused() {
                self.alert_status = notifications::Status::Paused;
                return;
            }
            self.watch = report(
                tr("Notificações"),
                notifications::Watch::start(
                    self.hwnd,
                    self.settings.alerts,
                    self.settings.rules.clone(),
                    self.metrics.pinned || self.focusing(),
                ),
            );
            self.alert_status = if self.watch.is_some() {
                notifications::Status::Starting
            } else {
                notifications::Status::Failed
            };
        }
    }

    unsafe fn refresh_alert_controls(&mut self) {
        if self.submenu.as_ref().is_some_and(|menu| {
            matches!(
                menu.kind,
                Action::Alerts | Action::AlertApps | Action::AlertHistory
            )
        }) {
            self.rebuild_submenu(false);
        } else if self.target == View::Panel && self.tab.current == Tab::System {
            self.dirty();
        }
    }

    unsafe fn alerts_changed(&mut self) -> Result<()> {
        while let Some(update) = self.watch.as_ref().and_then(|w| w.updates.try_recv().ok()) {
            match update {
                notifications::Update::State(status) => {
                    self.alert_status = status;
                    if !self.shell {
                        println!("Monitor de teste: {}", status.label());
                    }
                    if status == notifications::Status::Denied {
                        self.history.clear();
                        self.pending.keep_local();
                        self.discard_external_alert()?;
                    }
                    self.refresh_alert_controls();
                }
                notifications::Update::Sources(sources) => {
                    self.catalog.discover(sources);
                    self.refresh_alert_controls();
                }
                notifications::Update::New(mut alert) => {
                    let opts = self.settings.alerts;
                    let allowed =
                        opts.enabled && self.settings.rules.allows(opts, alert.source.id());
                    self.catalog.observe(alert.source.clone());
                    if allowed {
                        self.history.record(&alert, Reading::now().0);
                        if self.settings.extras.codex
                            && alert.source == notifications::Source::Codex
                            && matches!(alert.kind, Kind::Attention | Kind::Complete)
                        {
                            self.activities
                                .notification(alert.kind == Kind::Attention, Instant::now());
                            self.refresh_badge();
                        }
                        if !opts.preview {
                            alert.detail.clear();
                        }
                        self.enqueue(alert)?;
                    }
                    self.refresh_alert_controls();
                }
            }
        }
        Ok(())
    }

    unsafe fn start_alert(&mut self, item: Alert) {
        let duration = item.duration();
        if SetTimer(
            Some(self.hwnd),
            TIMER_NOTICE,
            duration.as_millis() as u32,
            None,
        ) == 0
        {
            return;
        }
        self.notice_music = None;
        self.demo = None;
        self.state.notice = true;
        let started = Instant::now();
        self.notice_deadline = Some(started + duration);
        self.alert_press = None;
        self.alert = Some(Showing { item, started });
        if self.animate_controls {
            let _ = SetTimer(
                Some(self.hwnd),
                TIMER_COUNTDOWN,
                self.animation_step(),
                None,
            );
        }
        self.dirty();
    }

    unsafe fn enqueue(&mut self, alert: Alert) -> Result<()> {
        if self.focusing() && !matches!(alert.local, Some(Local::Heat | Local::Timer)) {
            return Ok(());
        }
        if self.suspended() {
            use crate::activity::Reaction;
            if self.metrics.pinned && self.target == View::Compact {
                match (alert.local, alert.kind) {
                    (Some(Local::Download), _) => self.react(Reaction::Download),
                    (None, Kind::Complete) => self.react(Reaction::Complete),
                    (None, _) => self.react(Reaction::Message),
                    _ => {}
                }
            }
            if self.metrics.pinned
                && !(self.state.fullscreen && self.state.quiet)
                && self.state.view() != View::Panel
                && matches!(alert.local, Some(Local::Heat | Local::Game | Local::Timer))
            {
                self.start_alert(alert);
                return self.reconcile(false);
            }
            return Ok(());
        }
        if self.state.notice && self.alert.as_mut().is_some_and(|item| item.group(&alert)) {
            self.dirty();
            return Ok(());
        }
        // A stream of new video titles must not keep restarting the media
        // timer until a real app alert expires in the queue.
        if self.state.notice && self.alert.is_none() && self.demo.is_none() {
            self.stop_notice();
        }
        self.pending.push(Instant::now(), alert);
        self.reconcile(false)
    }

    unsafe fn discard_external_alert(&mut self) -> Result<()> {
        if !self.alert.as_ref().is_some_and(|a| a.item.local.is_none()) {
            return Ok(());
        }
        self.alert = None;
        self.stop_notice();
        if let Some(m) = self.animation.take() {
            self.visual = m.to;
            let _ = KillTimer(Some(self.hwnd), TIMER_ANIM);
        }
        let animate = self.animate_controls;
        self.animate_controls = false;
        let result = self.reconcile(false);
        self.animate_controls = animate;
        result?;
        self.paint()
    }

    unsafe fn stop_notice(&mut self) {
        self.state.notice = false;
        self.notice_deadline = None;
        self.alert_press = None;
        self.demo = None;
        let _ = KillTimer(Some(self.hwnd), TIMER_NOTICE);
        let _ = KillTimer(Some(self.hwnd), TIMER_COUNTDOWN);
    }

    unsafe fn start_notice(&mut self) {
        self.alert = None;
        let _ = KillTimer(Some(self.hwnd), TIMER_COUNTDOWN);
        if SetTimer(Some(self.hwnd), TIMER_NOTICE, NOTICE_MS, None) != 0 {
            self.notice_deadline = Some(Instant::now() + Duration::from_millis(NOTICE_MS as u64));
            self.state.notice = true;
            self.notice_music = Some(self.demo.as_ref().unwrap_or(&self.music).clone());
        }
    }

    unsafe fn music_changed(&mut self) -> Result<()> {
        if self.visual_fixture {
            return Ok(());
        }
        let Some(media) = &self.media else {
            return Ok(());
        };
        let (mut latest, mut cover) = (None, None);
        for update in media.updates.try_iter() {
            match update {
                crate::media::Update::State(state) => {
                    latest = Some(state);
                    cover = None;
                }
                crate::media::Update::Cover(track) => cover = Some(track),
            }
        }
        if let Some(next) = latest {
            self.apply_music(next)?;
        }
        if let Some(track) = cover {
            self.apply_cover(track);
        }
        Ok(())
    }

    unsafe fn apply_cover(&mut self, track: Music) {
        if !self.music.same_track(&track) || track.cover.is_none() {
            return;
        }
        self.music.cover = track.cover;
        if self.state.notice && self.alert.is_none() && self.demo.is_none() {
            if let Some(notice) = self
                .notice_music
                .as_mut()
                .filter(|m| m.same_track(&self.music))
            {
                notice.cover.clone_from(&self.music.cover);
            }
        }
        if self.media_visible() {
            self.dirty();
        }
    }

    fn media_visible(&self) -> bool {
        if self.screens.mirrored()
            && self.settings.extras.capsule.music
            && !self.metrics.pinned
            && self.badge.is_none()
        {
            return true;
        }
        match self.target {
            View::Panel => self.tab.current == Tab::Music && self.submenu.is_none(),
            View::Notice => self.alert.is_none(),
            View::Compact => {
                self.settings.extras.capsule.music && !self.metrics.pinned && self.badge.is_none()
            }
            View::Hidden => false,
        }
    }

    unsafe fn apply_music(&mut self, next: Music) -> Result<()> {
        if !next.same_track(&self.music) && self.pressed == Some(Action::Seek) {
            self.pressed = None;
        }
        let announces = self.music_initialized && next.announces(&self.music);
        if self.state.notice
            && self.alert.is_none()
            && self.demo.is_none()
            && (!next.playing || next.title.is_empty())
        {
            self.stop_notice();
        }
        if self.state.notice && self.alert.is_none() && self.demo.is_none() {
            if let Some(notice) = self.notice_music.as_mut().filter(|m| m.same_track(&next)) {
                if next.cover.is_some() {
                    notice.cover.clone_from(&next.cover);
                }
            }
        }
        let compact_changed = !self.music.same_track(&next)
            || self.music.playing != next.playing
            || self.music.competing_source != next.competing_source
            || self.music.cover.is_some() != next.cover.is_some();
        self.music_initialized = true;
        if self.animate_controls
            && self.target == View::Panel
            && self.tab.current == Tab::Music
            && (!next.same_track(&self.music) || next.playing != self.music.playing)
            && SetTimer(Some(self.hwnd), TIMER_DATE, self.animation_step(), None) != 0
        {
            self.track_swap = Some((self.music.clone(), Instant::now()));
        }
        self.music = next;
        self.refresh_session_target();
        if self.target == View::Panel {
            let busy = self.submenu.is_some()
                || self.dragging.is_some()
                || self.pressed.is_some()
                || self.contains_pointer();
            let previous = self.tab.current;
            self.follow_tab(busy);
            self.move_tab_marker(previous);
        }
        if announces
            && !self.focusing()
            && !(self.state.notice && self.alert.is_some())
            && self.state.view() != View::Panel
            && !(self.state.fullscreen && self.state.quiet)
        {
            self.demo = None;
            self.start_notice();
        }
        self.reconcile(false)?;
        if self.media_visible() && (self.target != View::Compact || compact_changed) {
            self.dirty();
        }
        Ok(())
    }

    unsafe fn track(&mut self) {
        if !self.tracking && matches!(self.target, View::Compact | View::Panel) {
            self.tracking = TrackMouseEvent(&mut TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: if self.target == View::Compact {
                    TME_HOVER | TME_LEAVE
                } else {
                    TME_LEAVE
                },
                hwndTrack: self.hwnd,
                dwHoverTime: HOVER_MS,
            })
            .is_ok();
        }
    }

    unsafe fn close_later(&mut self) -> Result<()> {
        if self.submenu.is_none() {
            let deadline = Instant::now() + Duration::from_millis(LEAVE_MS as u64);
            self.leave =
                (SetTimer(Some(self.hwnd), TIMER_LEAVE, LEAVE_MS, None) != 0).then_some(deadline);
            if self.leave.is_none() && self.dragging.is_none() && !self.contains_pointer() {
                self.state.interaction = false;
                self.reconcile(false)?;
            }
        }
        Ok(())
    }

    unsafe fn timer(&mut self, id: usize) -> Result<()> {
        match id {
            TIMER_HINT if self.hint_deadline.is_some_and(|at| Instant::now() >= at) => {
                let _ = KillTimer(Some(self.hwnd), TIMER_HINT);
                self.hint_deadline = None;
                if self.active_panel() && self.hovered.is_some() && self.dragging.is_none() {
                    self.hint = true;
                    self.dirty();
                }
            }
            TIMER_PLAYBACK_BARS if self.playback_bars_timer => {
                let previous = self.playback_bars.heights;
                if self.compact_playback_bars(View::Compact, Instant::now()) != Some(previous) {
                    self.dirty();
                }
            }
            TIMER_PROGRESS if self.progress_timer => self.dirty(),
            TIMER_LIQUID if self.liquid_tick.is_some() => self.dirty(),
            TIMER_CLOCK => self.refresh_clock(),
            TIMER_DATE
                if self.date_swap.is_some()
                    || self.time_swap.is_some()
                    || self.track_swap.is_some()
                    || self.radio_swap.is_some()
                    || self.tool_motion.is_some()
                    || self.mute_swap.iter().any(Option::is_some) =>
            {
                if self
                    .date_swap
                    .is_some_and(|(_, start)| start.elapsed() >= DATE_SWAP)
                {
                    self.date_swap = None;
                }
                if self
                    .time_swap
                    .is_some_and(|(_, start)| start.elapsed() >= Duration::from_millis(160))
                {
                    self.time_swap = None;
                }
                if self
                    .track_swap
                    .as_ref()
                    .is_some_and(|(_, start)| start.elapsed() >= Duration::from_millis(210))
                    || self.target != View::Panel
                    || self.tab.current != Tab::Music
                {
                    self.track_swap = None;
                }
                if self
                    .radio_swap
                    .is_some_and(|(_, start)| start.elapsed() >= Duration::from_millis(155))
                {
                    self.radio_swap = None;
                }
                if self.tool_motion.is_some_and(|(_, start)| {
                    start.elapsed() >= TOOL_MOTION
                        || self.submenu.is_some()
                        || self.tab.current != Tab::Timers
                        || self.countdown.active()
                        || self.target != View::Panel
                }) {
                    self.tool_motion = None;
                }
                for motion in &mut self.mute_swap {
                    if motion.is_some_and(|(_, start)| start.elapsed() >= render::MUTE_DURATION) {
                        *motion = None;
                    }
                }
                if self.date_swap.is_none()
                    && self.time_swap.is_none()
                    && self.track_swap.is_none()
                    && self.radio_swap.is_none()
                    && self.tool_motion.is_none()
                    && self.mute_swap.iter().all(Option::is_none)
                {
                    let _ = KillTimer(Some(self.hwnd), TIMER_DATE);
                }
                if self.target != View::Hidden {
                    self.dirty();
                }
            }
            TIMER_DATE => {
                // A session or tab switch can cancel the last motion between ticks.
                let _ = KillTimer(Some(self.hwnd), TIMER_DATE);
            }
            TIMER_TABS => {
                // The shell already paints each resize tick, including tab movement.
                if let Some(last) = self.tab_motion_tick {
                    if self.animation.is_none()
                        || self
                            .tab_motion
                            .crosses_milestone(last.elapsed().as_secs_f32())
                    {
                        self.dirty();
                    }
                }
            }
            TIMER_BADGE => self.dirty(),
            TIMER_BT => {
                let _ = KillTimer(Some(self.hwnd), TIMER_BT);
                self.batteries.invalidate();
                self.refresh_batteries();
                if let Some(links) = &mut self.links {
                    for (device, connected) in links.changes() {
                        let mut detail = if connected {
                            tr("Conectado")
                        } else {
                            tr("Desconectado")
                        }
                        .to_owned();
                        if let Some(level) = device.battery.filter(|_| connected) {
                            detail
                                .push_str(&tr_format!("   ·   {level}% de bateria", level = level))
                        }
                        let name = self.aliases.display(device.id, &device.name);
                        self.enqueue(Alert::local(Local::Bluetooth, name, &detail))?;
                    }
                }
                if self
                    .submenu
                    .as_ref()
                    .is_some_and(|m| !m.closing && m.kind == Action::Bluetooth)
                {
                    self.request_bluetooth();
                }
            }
            TIMER_FULLSCREEN => {
                if self.screens.mirrored() && self.target != View::Compact {
                    self.dirty();
                }
                self.poll_update()?;
                // Recover a missed CHANGED message without polling the Windows listener.
                if self.watch.is_some() {
                    self.alerts_changed()?;
                }
                self.fullscreen_changed()?;
                self.tick_countdown(Instant::now())?;
                self.tick_extras()?;
                self.detect_codex();
                self.refresh_batteries();
                self.battery_notice()?;
                if let Some(menu) = self
                    .submenu
                    .as_mut()
                    .filter(|m| m.kind == Action::Traffic && !m.closing)
                {
                    menu.traffic.sample();
                    self.dirty();
                }
            }
            TIMER_DRAG => {
                if self
                    .submenu
                    .as_ref()
                    .is_some_and(|menu| menu.drag.is_some())
                {
                    let mut pointer = POINT::default();
                    if GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0
                        && GetCursorPos(&mut pointer).is_ok()
                        && ScreenToClient(self.hwnd, &mut pointer).as_bool()
                    {
                        self.menu_volume(pointer.x as f32 / self.scale());
                    } else {
                        self.finish_menu_drag();
                    }
                } else if let Some(action) = self.dragging {
                    let mut pointer = POINT::default();
                    if GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0
                        && GetCursorPos(&mut pointer).is_ok()
                        && ScreenToClient(self.hwnd, &mut pointer).as_bool()
                    {
                        self.volume_to(
                            action,
                            render::slider(
                                self.tab.current,
                                action,
                                pointer.x as f32 / self.scale(),
                                pointer.y as f32 / self.scale(),
                            ),
                        );
                    } else {
                        self.end_drag();
                        if self.state.interaction && !self.contains_pointer() {
                            self.close_later()?;
                        }
                    }
                }
            }
            TIMER_MENU_SCROLL => {
                if let Some(menu) = &mut self.submenu {
                    if let Some((from, to, start)) = menu.scroll_motion {
                        let p =
                            start.elapsed().as_secs_f32() / submenu::SCROLL_DURATION.as_secs_f32();
                        menu.scroll = from + (to - from) * submenu::ease(p);
                        if p >= 1.0 {
                            menu.scroll_motion = None;
                            let _ = KillTimer(Some(self.hwnd), TIMER_MENU_SCROLL);
                        }
                        self.dirty();
                    }
                }
            }
            TIMER_RADIO_FAILURE => {
                self.radio_failed_until = None;
                if self
                    .submenu
                    .as_ref()
                    .is_some_and(|menu| matches!(menu.kind, Action::Wifi | Action::Bluetooth))
                {
                    self.rebuild_submenu(false);
                }
                let _ = KillTimer(Some(self.hwnd), TIMER_RADIO_FAILURE);
                self.dirty();
            }
            TIMER_ANIM if self.animation.is_some() => {
                if self
                    .animation
                    .as_ref()
                    .is_none_or(|animation| animation.time.elapsed() >= animation.duration)
                {
                    self.visual = self.animation.take().unwrap().to;
                    self.menu_started = None;
                    if self.submenu.as_ref().is_some_and(|menu| menu.closing) {
                        self.clear_submenu();
                    }
                    if self.target == View::Compact && self.metrics.pinned {
                        self.visual.size = self.settings.extras.capsule.size();
                    }
                    let _ = KillTimer(Some(self.hwnd), TIMER_ANIM);
                    if self.target != View::Notice {
                        self.notice_music = None;
                        self.alert = None;
                    }
                    if self.target != View::Panel {
                        self.refresh_clock();
                    }
                    if self.target == View::Panel && !self.state.pinned {
                        if self.contains_pointer() {
                            self.track();
                        } else if self.leave.is_none() {
                            self.close_later()?;
                        }
                    }
                }
                self.paint()?;
                if self.target == View::Compact
                    && self.animation.is_none()
                    && self.contains_pointer()
                {
                    self.track();
                }
                self.reconcile(false)?;
            }
            TIMER_METRICS => {
                if !self.metrics.moving(Instant::now())
                    || self.target != View::Panel
                    || self.tab.current != Tab::Performance
                {
                    let _ = KillTimer(Some(self.hwnd), TIMER_METRICS);
                }
                if self.target == View::Panel && self.tab.current == Tab::Performance {
                    self.dirty();
                }
            }
            TIMER_EDGE if self.edge_timer => {
                let mut pointer = POINT::default();
                let top = self.monitor.rcMonitor.top;
                let at_edge = GetCursorPos(&mut pointer).is_ok()
                    && pointer.y >= top
                    && pointer.y <= top + (4.0 * self.scale()).ceil() as i32
                    && (pointer.x - self.center()).abs()
                        <= (EDGE_REVEAL_HALF_WIDTH * self.scale()) as i32;
                if !at_edge {
                    self.edge_since = None;
                    self.edge_armed = true;
                } else if self.edge_armed {
                    let started = self.edge_since.get_or_insert_with(Instant::now);
                    if started.elapsed() >= Duration::from_millis(EDGE_DWELL_MS) {
                        self.edge_armed = false;
                        self.state.interaction = true;
                        self.reconcile(true)?;
                        self.track();
                    }
                }
            }
            TIMER_LEAVE => {
                let _ = KillTimer(Some(self.hwnd), TIMER_LEAVE);
                let Some(at) = self.leave else {
                    return Ok(());
                };
                if let Some(remaining) = at.checked_duration_since(Instant::now()) {
                    // A queued tick may belong to the previous leave.
                    let ms = remaining.as_millis() as u32 + 1;
                    if SetTimer(Some(self.hwnd), TIMER_LEAVE, ms, None) != 0 {
                        return Ok(());
                    }
                }
                self.leave = None;
                if self.submenu.is_none() && !self.contains_pointer() {
                    if self.dragging.is_some() && GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 {
                        self.close_later()?;
                    } else {
                        self.end_drag();
                        self.state.interaction = false;
                        self.reconcile(true)?;
                    }
                }
            }
            TIMER_COUNTDOWN
                if self.state.notice
                    && self.alert.is_some()
                    && self.animation.is_none()
                    && self.animate_controls =>
            {
                if self.alert.as_ref().is_some_and(|a| {
                    matches!(a.item.local, Some(Local::Volume(..)))
                        && a.started.elapsed() >= Duration::from_millis(290)
                }) {
                    let _ = KillTimer(Some(self.hwnd), TIMER_COUNTDOWN);
                }
                self.dirty()
            }
            TIMER_NOTICE => {
                // WM_TIMER may arrive slightly early, or belong to the previous
                // notice. Waiting for the next full period can double its duration.
                if let Some(left) = self
                    .notice_deadline
                    .and_then(|at| at.checked_duration_since(Instant::now()))
                    .filter(|left| !left.is_zero())
                {
                    let ms = left.as_millis() as u32 + 1;
                    if SetTimer(Some(self.hwnd), TIMER_NOTICE, ms, None) != 0 {
                        return Ok(());
                    }
                }
                self.stop_notice();
                self.reconcile(false)?;
                if self.target == View::Compact
                    && self.animation.is_none()
                    && self.contains_pointer()
                {
                    self.track();
                }
            }
            _ => {}
        }
        Ok(())
    }

    unsafe fn contains_pointer(&self) -> bool {
        let mut pointer = POINT::default();
        if !self.shown || GetCursorPos(&mut pointer).is_err() {
            return false;
        }
        let left = self.center() - (self.visual.size.0 * self.scale()).ceil() as i32 / 2;
        let x = (pointer.x - left) as f32 / self.scale();
        let y = (pointer.y - self.monitor.rcMonitor.top) as f32 / self.scale();
        self.renderer.contains(x, y)
    }

    unsafe fn toggle(&mut self) -> Result<()> {
        self.end_drag();
        self.stop_notice();
        self.state.toggle();
        self.reconcile(true)
    }

    fn refresh_session_target(&mut self) {
        self.session_index = self
            .sessions
            .for_source(&self.music.source, self.music.competing_source);
        let target = self
            .session_index
            .map(|i| (self.music.session, self.sessions.entries[i].id.clone()));
        let changed = self.media_target != target;
        if changed {
            self.session_serial = (self.session_serial + 1) & (usize::MAX >> 2);
            self.media_target = target;
        }
        self.session_volume = self
            .session_index
            .map_or(Volume::default(), |i| self.sessions.entries[i].state);
        if changed {
            self.liquid[2] = Liquid::at(self.session_volume.level);
            self.mute_swap[2] = None;
        }
    }

    fn current_volume(&self, action: Action) -> Volume {
        match action {
            Action::MicVolume | Action::MicMute => self.mic,
            Action::MediaVolume | Action::MediaMute => self.session_volume,
            _ => self.volume,
        }
    }

    fn media_volume(&self) -> Volume {
        if self.visual_fixture {
            MEDIA_FIXTURE_VOLUME
        } else {
            self.session_volume
        }
    }

    unsafe fn volume_to(&mut self, action: Action, level: f32) {
        let current = self.current_volume(action);
        if (self.visual_fixture && action == Action::MediaVolume) || !current.available {
            return;
        }
        let index = match action {
            Action::MicVolume => 1,
            Action::MediaVolume => 2,
            _ => 0,
        };
        if !needs_volume_write(current.level, level) {
            if self.liquid[index].level() != current.level {
                self.liquid[index].set_level(current.level);
                self.dirty();
            }
            return;
        }
        if action == Action::MediaVolume {
            // Recheck identity before writing. A route/session change cannot retarget an in-flight drag.
            self.refresh_session_target();
            if let Some(session) = self
                .session_index
                .and_then(|index| self.sessions.entries.get_mut(index))
            {
                if self.drag_media.as_ref().is_none_or(|id| *id == session.id) {
                    session.level(level);
                }
            }
            self.refresh_session_target();
        } else if let Some(audio) = &self.audio {
            let (endpoint, state) = if action == Action::MicVolume {
                (&audio.input, &mut self.mic)
            } else {
                (&audio.output, &mut self.volume)
            };
            report(tr("Ajuste de volume"), endpoint.level(level));
            *state = endpoint.read();
        } else if self.visual_fixture {
            // In the isolated test, only an in-memory endpoint exists.
            if action == Action::MicVolume {
                self.mic.level = level;
            } else {
                self.volume.level = level;
            }
        }
        self.liquid[index].set_level(self.current_volume(action).level);
        self.dirty();
    }

    fn active_panel(&self) -> bool {
        self.target == View::Panel
            && self.animation.as_ref().is_none_or(|motion| {
                motion.from.size.0 == motion.to.size.0 && motion.from.reveal == 1.0
            })
    }

    fn page_ready(&self) -> bool {
        self.prior_tab.is_none()
            || (self.page_progress() >= crate::tab_motion::INTERACTIVE
                && self.layout().order[self.tab_motion.page().slot.index()] == self.tab.current)
    }

    fn hit_tab(&self, x: f32, y: f32) -> Option<Action> {
        let layout = self.layout();
        let Action::Select(slot) = render::tab_hit(x - layout.offset(), y)? else {
            return None;
        };
        layout.tabs().get(slot.index()).copied().map(Action::Select)
    }
    fn panel_hit(&self, x: f32, y: f32) -> Option<Action> {
        if y >= self.visual.size.1 || !self.renderer.contains(x, y) {
            return None;
        }
        let tab_target = self.hit_tab(x, y);
        tab_target
            .or_else(|| {
                if y >= 40. && !self.page_ready() {
                    return None;
                }
                if self.tab.current == Tab::Home
                    && !self.batteries.levels.is_empty()
                    && render::within(render::BATTERIES, x, y)
                {
                    return Some(Action::Batteries);
                }
                if self.tab.current == Tab::Home
                    && self.weather.forecast().is_some()
                    && self.layout().contains(Tab::Weather)
                    && render::within(render::SETTINGS_BUTTON, x, y)
                {
                    return Some(Action::Select(Tab::Weather));
                }
                if self.tab.current == Tab::Timers {
                    return self
                        .timer_panel()
                        .controls()
                        .iter()
                        .find_map(|&(action, area)| render::within(area, x, y).then_some(action));
                }
                if self.tab.current == Tab::Weather {
                    return render::within(
                        render::city_button(self.settings.city.is_empty()),
                        x,
                        y,
                    )
                    .then_some(Action::Weather);
                }
                render::hit(self.tab.current, x, y)
                    .filter(|action| {
                        !(self.metrics.charts && matches!(action, Action::MetricInfo(_)))
                    })
                    .filter(|action| !matches!(action, Action::Select(_)))
            })
            .filter(|action| {
                *action != Action::Seek
                    || (self.music.seek
                        && self.music.progress.is_some_and(|p| !p.duration.is_zero()))
            })
            .filter(|action| {
                self.tab.current != Tab::Music
                    || self.music.session != 0
                    || matches!(action, Action::Select(_))
            })
    }

    fn page_progress(&self) -> f32 {
        if self.prior_tab.is_some() {
            self.tab_motion.progress()
        } else {
            self.visual.reveal
        }
    }

    unsafe fn end_drag(&mut self) {
        if self.dragging.take().is_none() {
            return;
        }
        self.drag_media = None;
        let _ = KillTimer(Some(self.hwnd), TIMER_DRAG);
        self.dirty();
        if GetCapture() == self.hwnd {
            let _ = ReleaseCapture();
        }
        let mut pointer = POINT::default();
        if self.tab.current == Tab::Music
            && GetCursorPos(&mut pointer).is_ok()
            && ScreenToClient(self.hwnd, &mut pointer).as_bool()
        {
            self.set_hover(self.panel_hit(
                pointer.x as f32 / self.scale(),
                pointer.y as f32 / self.scale(),
            ));
        }
    }

    unsafe fn perform(&mut self, action: Action) {
        match action {
            Action::Select(tab) => {
                if !self.layout().contains(tab) {
                    return;
                }
                self.end_drag();
                let previous = self.tab.current;
                self.tab.select(tab);
                self.move_tab_marker(previous);
                self.dirty();
            }
            Action::Mute | Action::MicMute => {
                let current = self.current_volume(action);
                if let Some(audio) = self.audio.as_ref().filter(|_| current.available) {
                    let (endpoint, state) = if action == Action::MicMute {
                        (&audio.input, &mut self.mic)
                    } else {
                        (&audio.output, &mut self.volume)
                    };
                    report(tr("Ajuste de mudo"), endpoint.mute(!current.muted));
                    *state = endpoint.read();
                    let next = *state;
                    self.animate_mute(usize::from(action == Action::MicMute), current, next);
                    self.dirty();
                }
            }
            Action::MediaMute => {
                self.refresh_session_target();
                let previous = self.session_volume;
                if let Some(index) = self.session_index {
                    self.sessions.entries[index].mute();
                    self.refresh_session_target();
                    self.animate_mute(2, previous, self.session_volume);
                    self.dirty();
                }
            }
            Action::Wifi | Action::Bluetooth => {
                let result = self
                    .radios
                    .as_mut()
                    .ok_or_else(|| Error::from_hresult(E_FAIL))
                    .and_then(|watch| watch.toggle(action == Action::Wifi, self.hwnd));
                if report(tr("Alteração de rádio"), result).is_none() {
                    self.radio_failure();
                }
            }
            Action::Alerts => self.open_submenu(Action::AlertHistory),
            Action::Stopwatch | Action::ToggleTimer | Action::ResetTimer => {
                let id = match action {
                    Action::Stopwatch => 300,
                    Action::ToggleTimer => 302,
                    _ => 303,
                };
                report(tr("Tempo"), self.timer_command(id, Instant::now()));
                self.set_hover(None);
                self.dirty();
            }
            Action::Weather
            | Action::Batteries
            | Action::Calendar
            | Action::DurationPicker
            | Action::FocusPicker
            | Action::Output
            | Action::Input
            | Action::Mixer
            | Action::Settings => self.open_submenu(action),
            Action::RefreshCodex => self.update_codex(true),
            Action::Charts => {
                self.metrics.charts = !self.metrics.charts;
                self.dirty();
            }
            Action::PinPerformance => {
                self.metrics
                    .toggle_pin(Instant::now(), self.animate_controls);
                if self.shell {
                    self.settings.pinned = self.metrics.pinned;
                    report(tr("Fixação das métricas"), self.settings.save());
                }
                self.update_filters();
                if self.metrics.pinned {
                    self.pending.clear();
                }
                self.watch_metrics();
                if self.animate_controls {
                    let _ = SetTimer(Some(self.hwnd), TIMER_METRICS, self.meter_step(), None);
                }
                self.dirty();
            }
            Action::Previous | Action::Toggle | Action::Next => {
                if let Some(media) = &self.media {
                    media.action(action, self.music.session);
                }
            }
            _ => {}
        }
    }

    fn open_settings(&mut self, action: Action) {
        if self.shell && !self.visual_fixture && self.request.is_none() {
            self.request = settings_uri(action).map(release::Request::Settings);
        }
    }

    unsafe fn radio_failure(&mut self) {
        self.radio_failed_until = Some(Instant::now() + Duration::from_secs(3));
        if SetTimer(Some(self.hwnd), TIMER_RADIO_FAILURE, 3000, None) == 0 {
            self.radio_failed_until = None;
        }
        self.dirty();
    }

    fn tool_emphasis(&self, now: Instant) -> [f32; 3] {
        let target = render::TimerPanel::emphasis(self.hovered);
        let Some((from, start)) = self.tool_motion else {
            return target;
        };
        render::TimerPanel::blend(
            from,
            target,
            now.saturating_duration_since(start).as_secs_f32() / TOOL_MOTION.as_secs_f32(),
        )
    }

    unsafe fn set_hover(&mut self, hit: Option<Action>) {
        if self.animate_controls
            && self.tab.current == Tab::Timers
            && self.active_panel()
            && !self.countdown.active()
            && self.submenu.is_none()
            && render::TimerPanel::emphasis(hit) != render::TimerPanel::emphasis(self.hovered)
        {
            let now = Instant::now();
            let from = self.tool_emphasis(now);
            self.tool_motion = (SetTimer(Some(self.hwnd), TIMER_DATE, self.animation_step(), None)
                != 0)
                .then_some((from, now));
        }
        self.hovered = hit;
        self.hint = false;
        self.hint_deadline = None;
        let _ = KillTimer(Some(self.hwnd), TIMER_HINT);
        if matches!(
            hit,
            Some(
                Action::Select(_)
                    | Action::Wifi
                    | Action::Bluetooth
                    | Action::Input
                    | Action::Output
                    | Action::TrackInfo(_)
            )
        ) && SetTimer(Some(self.hwnd), TIMER_HINT, HINT_MS, None) != 0
        {
            self.hint_deadline = Some(Instant::now() + Duration::from_millis(HINT_MS.into()));
        }
    }

    unsafe fn pointer(&mut self, msg: u32, lp: LPARAM) -> Result<()> {
        let x = lp.0 as i16 as f32 / self.scale();
        let y = (lp.0 >> 16) as i16 as f32 / self.scale();
        if self.submenu.is_some() {
            self.menu_pointer(msg, x, y);
            return Ok(());
        }
        if self.target == View::Notice && self.state.notice {
            if let Some(current) = self.alert.as_ref().filter(|a| a.item.local.is_none()) {
                match msg {
                    WM_LBUTTONDOWN => self.alert_press = Some(current.started),
                    WM_LBUTTONUP if self.alert_press.take() == Some(current.started) => {
                        return self.open_alert_apps(Some(current.item.source.clone()));
                    }
                    WM_MOUSELEAVE | WM_CAPTURECHANGED => self.alert_press = None,
                    _ => {}
                }
            }
            return Ok(());
        }
        match msg {
            WM_MOUSEMOVE => {
                self.track();
                self.leave = None;
                if let Some(action) = self.dragging {
                    if GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 {
                        self.volume_to(action, render::slider(self.tab.current, action, x, y));
                    } else {
                        self.end_drag();
                    }
                }
                if self.active_panel() {
                    let hit = self.panel_hit(x, y);
                    if self.hovered != hit {
                        self.set_hover(hit);
                        self.dirty();
                    }
                }
            }
            WM_MOUSEHOVER if self.target == View::Compact && self.contains_pointer() => {
                self.state.interaction = true;
                self.reconcile(true)?;
            }
            WM_MOUSELEAVE => {
                self.tracking = false;
                self.set_hover(None);
                self.pressed = None;
                if self.active_panel() && self.dragging.is_none() {
                    let previous = self.tab.current;
                    self.follow_tab(false);
                    self.move_tab_marker(previous);
                }
                self.dirty();
                if self.state.interaction {
                    self.close_later()?;
                }
            }
            WM_LBUTTONDOWN if self.target == View::Compact => {
                self.state.interaction = true;
                self.reconcile(true)?;
            }
            WM_LBUTTONDOWN
                if self.target == View::Panel
                    && !self.active_panel()
                    && self.visual.reveal >= 0.45 =>
            {
                let offset = (self.visual.size.0 - render::PANEL.0) * 0.5;
                if let Some(action) = self.hit_tab(x - offset, y) {
                    self.perform(action);
                }
            }
            WM_LBUTTONDOWN if self.active_panel() => {
                self.pressed = self.panel_hit(x, y);
                match self.pressed {
                    Some(action @ (Action::Volume | Action::MicVolume | Action::MediaVolume)) => {
                        if self.current_volume(action).available {
                            self.drag_media = (action == Action::MediaVolume)
                                .then(|| {
                                    self.session_index
                                        .map(|i| self.sessions.entries[i].id.clone())
                                })
                                .flatten();
                            self.dragging = Some(action);
                            SetCapture(self.hwnd);
                            // A window that does not activate can lose mouse messages outside its own bounds.
                            let _ = SetTimer(Some(self.hwnd), TIMER_DRAG, FRAME_MS, None);
                            self.volume_to(action, render::slider(self.tab.current, action, x, y));
                        }
                    }
                    Some(Action::Wifi | Action::Bluetooth | Action::Seek) => {}
                    Some(action) => self.perform(action),
                    None => {}
                }
                self.dirty();
            }
            WM_RBUTTONUP if self.active_panel() => match self.panel_hit(x, y) {
                Some(Action::Volume | Action::Mute) => self.open_submenu(Action::Mixer),
                Some(Action::MicVolume | Action::MicMute) => self.perform(Action::MicMute),
                Some(Action::MediaVolume) => self.perform(Action::MediaMute),
                Some(action @ (Action::Wifi | Action::Bluetooth)) => self.open_submenu(action),
                _ => {}
            },
            WM_LBUTTONUP | WM_CAPTURECHANGED => {
                if let Some(action) = self.pressed.take() {
                    if msg == WM_LBUTTONUP
                        && self.active_panel()
                        && self.panel_hit(x, y) == Some(action)
                    {
                        match action {
                            Action::Wifi | Action::Bluetooth => self.perform(action),
                            Action::Seek => {
                                if let Some(media) = &self.media {
                                    media.seek(&self.music, render::seek_fraction(x));
                                }
                            }
                            _ => {}
                        }
                    }
                    self.dirty();
                }
                if self.dragging.is_some()
                    && (msg == WM_LBUTTONUP || GetAsyncKeyState(VK_LBUTTON.0 as i32) >= 0)
                {
                    self.end_drag();
                    if !self.contains_pointer() {
                        self.close_later()?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    unsafe fn menu_command(&mut self, command: u32) -> Result<()> {
        match command {
            420..=423 | 430 => self.change_option(command)?,
            431..=434 => self.update_action(command)?,
            410..=414 if self.shell && !self.visual_fixture => self.open_guide(command)?,
            400..=406 => self.cycle_tab((command - 400) as usize)?,
            300..=309 | 314..=317 => self.timer_command(command, Instant::now())?,
            320..=322 => self.weather_command(command)?,
            startup::COMMAND if self.shell => {
                startup::set(!startup::enabled()?)?;
            }
            195 | 196 => {
                self.clear_submenu();
                self.stop_notice();
                self.state.pinned = true;
                self.reconcile_to(false, Some(Tab::System))?;
                self.perform(Action::Select(Tab::System));
                self.open_submenu(if command == 195 {
                    Action::Activities
                } else {
                    Action::Settings
                });
            }
            100..=extras::RESET_TABS | 198..=199 | 210..=extras::RESET_METRICS => {
                self.extra_command(command)?
            }
            1 => self.toggle()?,
            2 => {
                self.settings.quiet = !self.settings.quiet;
                self.state.quiet = self.settings.quiet;
                if self.state.fullscreen && self.state.quiet {
                    self.stop_notice();
                }
                self.reconcile(false)?;
            }
            40..=44 | 48 => {
                if matches!(command, 40 | 43 | 44) {
                    self.pending.clear();
                }
                self.discard_external_alert()?;
                let was_active = self.settings.alerts.active();
                let opts = &mut self.settings.alerts;
                match command {
                    40 => opts.enabled = !opts.enabled,
                    41 => opts.whatsapp = !opts.whatsapp,
                    42 => opts.codex = !opts.codex,
                    43 => opts.preview = !opts.preview,
                    48 => opts.new_apps = !opts.new_apps,
                    _ => {}
                }
                self.history.filter(*opts, &self.settings.rules);
                if self.shell
                    && self.settings.alerts.active()
                    && !self.listener_paused()
                    && (!was_active || command == 44)
                {
                    self.watch = None;
                    self.alert_status = notifications::Status::Starting;
                    if notifications::request(self.hwnd).is_err() {
                        self.alert_status = notifications::Status::Failed;
                    }
                } else if command != 40 && self.watch.is_some() && self.settings.alerts.active() {
                    self.update_filters();
                } else {
                    self.listen();
                }
                self.refresh_alert_controls();
            }
            49 => self.open_alert_apps(None)?,
            45..=47 => {
                if self.suspended() {
                    return Ok(());
                }
                self.stop_notice();
                self.state.interaction = false;
                self.state.pinned = false;
                let mut alert = Alert::demo(match command {
                    45 => Kind::Message,
                    46 => Kind::Complete,
                    _ => Kind::Attention,
                });
                alert.icon = notifications::installed_icon(&alert.source);
                self.start_alert(alert);
                self.reconcile(false)?;
            }
            4 => {
                self.demo = Some(diagnostics::sample_music());
                self.state.pinned = false;
                self.state.interaction = false;
                self.start_notice();
                self.reconcile(false)?;
                self.dirty();
            }
            10..=12 => {
                let index = (command - 10) as usize;
                if self.set_hotkey(index) {
                    self.settings.hotkey = index;
                } else {
                    self.hotkey_warning();
                    return Ok(());
                }
            }
            20 => self.perform(Action::Previous),
            21 => self.perform(Action::Toggle),
            22 => self.perform(Action::Next),
            23 => self.perform(Action::Mute),
            24 => self.volume_to(Action::Volume, (self.volume.level - 0.05).max(0.0)),
            25 => self.volume_to(Action::Volume, (self.volume.level + 0.05).min(1.0)),
            26 => self.open_settings(Action::Wifi),
            29 => self.open_settings(Action::Bluetooth),
            30 => self.open_settings(Action::Output),
            27 | 28 | 31..=35 => {
                if self.submenu.is_some() {
                    self.clear_submenu();
                    self.animation = None;
                    let _ = KillTimer(Some(self.hwnd), TIMER_ANIM);
                    self.visual = Visual::at(View::Panel, self.tab.current);
                }
                self.stop_notice();
                self.state.pinned = true;
                self.reconcile(true)?;
                self.perform(Action::Select(match command {
                    27 => Tab::Music,
                    28 => Tab::System,
                    31 => Tab::Home,
                    33 => Tab::Codex,
                    34 => Tab::Timers,
                    35 => Tab::Weather,
                    _ => Tab::Performance,
                }));
            }
            _ => {}
        }
        if self.shell
            && matches!(command, 2 | 10..=12 | 40..=43 | 48 | 100..=extras::RESET_TABS | 210..=extras::RESET_METRICS)
        {
            report(tr("Gravação das preferências"), self.settings.save());
        }
        Ok(())
    }

    unsafe fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Result<bool> {
        match msg {
            displays::PROMOTE => self.promote(HWND(wp.0 as *mut _))?,
            battery_names::FINISH => {
                if self
                    .editor
                    .as_ref()
                    .is_some_and(|e| e.hwnd.0 as isize == lp.0)
                {
                    self.finish_name(wp.0 == 1);
                }
            }
            FOREGROUND => {
                FOREGROUND_POSTED.set(false);
                self.fullscreen_changed()?;
                if self.shell && (self.game.is_some() || self.state.fullscreen) {
                    self.tick_extras()?
                }
            }
            WM_SETTINGCHANGE => {
                self.renderer.refresh_material();
                self.animate_controls = client_animation_enabled();
                if !self.animate_controls {
                    self.settle_tabs();
                    let _ = KillTimer(Some(self.hwnd), TIMER_COUNTDOWN);
                    self.stop_date_swap();
                    self.metrics.settle();
                    let _ = KillTimer(Some(self.hwnd), TIMER_METRICS);
                    if let Some(animation) = self.animation.take() {
                        self.visual = animation.to;
                        self.menu_started = None;
                        if self.submenu.as_ref().is_some_and(|menu| menu.closing) {
                            self.clear_submenu();
                        }
                        let _ = KillTimer(Some(self.hwnd), TIMER_ANIM);
                        if self.target != View::Notice {
                            self.notice_music = None;
                            self.alert = None;
                        }
                    }
                    if let Some(menu) = &mut self.submenu {
                        if let Some((_, goal, _)) = menu.scroll_motion.take() {
                            menu.scroll = goal;
                            let _ = KillTimer(Some(self.hwnd), TIMER_MENU_SCROLL);
                        }
                    }
                }
                if self.animate_controls && self.state.notice && self.alert.is_some() {
                    let _ = SetTimer(
                        Some(self.hwnd),
                        TIMER_COUNTDOWN,
                        self.animation_step(),
                        None,
                    );
                }
                self.refresh_clock();
                self.refresh_display()?;
                self.reconcile(false)?;
                self.dirty();
            }
            WM_TIMECHANGE => self.refresh_clock(),
            WM_POWERBROADCAST if wp.0 as u32 == PBT_APMPOWERSTATUSCHANGE => self.power_changed(),
            WM_POWERBROADCAST if wp.0 as u32 == PBT_APMRESUMEAUTOMATIC => {
                self.power_changed();
                self.batteries.resume();
                self.refresh_clock();
            }
            WM_DEVICECHANGE if wp.0 as u32 == DBT_DEVNODES_CHANGED => {
                self.batteries.invalidate();
            }
            system::peripherals::READY => {
                self.refresh_batteries();
                self.battery_notice()?;
            }
            WM_DISPLAYCHANGE => {
                self.cancel_name();
                self.power_changed();
                self.refresh_display()?;
            }
            WM_DPICHANGED => {
                self.cancel_name();
                let dpi = (wp.0 & 0xffff) as u32;
                if dpi >= 96 && dpi != self.dpi {
                    if self.shell {
                        self.refresh_display()?;
                    } else {
                        self.renderer = Renderer::for_monitor(dpi, self.fit)?;
                        self.dpi = dpi;
                        self.paint()?;
                    }
                }
            }
            WM_TIMER if !self.shell && wp.0 == TIMER_DIAGNOSTIC => PostQuitMessage(0),
            WM_TIMER => self.timer(wp.0)?,
            WM_HOTKEY if self.hotkey.is_some_and(|i| HOTKEY_IDS[i] as usize == wp.0) => {
                self.toggle()?
            }
            WM_MOUSEMOVE | WM_MOUSELEAVE | WM_MOUSEHOVER | WM_LBUTTONDOWN | WM_LBUTTONUP
            | WM_RBUTTONUP | WM_CAPTURECHANGED => self.pointer(msg, lp)?,
            WM_MOUSEWHEEL if self.active_panel() => {
                let mut point = POINT {
                    x: lp.0 as i16 as i32,
                    y: (lp.0 >> 16) as i16 as i32,
                };
                if ScreenToClient(self.hwnd, &mut point).as_bool() {
                    if self.submenu.is_some() {
                        self.menu_scroll(
                            point.x as f32 / self.scale(),
                            point.y as f32 / self.scale(),
                            (wp.0 >> 16) as i16,
                        );
                        return Ok(true);
                    }
                    if let Some(
                        action @ (Action::Volume
                        | Action::Mute
                        | Action::MicVolume
                        | Action::MicMute
                        | Action::MediaVolume),
                    ) =
                        self.panel_hit(point.x as f32 / self.scale(), point.y as f32 / self.scale())
                    {
                        let action = match action {
                            Action::Mute => Action::Volume,
                            Action::MicMute => Action::MicVolume,
                            _ => action,
                        };
                        if self.hovered != Some(action) {
                            self.set_hover(Some(action));
                            self.dirty();
                        }
                        let steps = ((wp.0 >> 16) as i16) as f32 / 120.0;
                        self.volume_to(
                            action,
                            (self.current_volume(action).level + steps * 0.02).clamp(0.0, 1.0),
                        );
                    }
                }
            }
            crate::updates::READY => self.poll_update()?,
            APPS_READY => {
                if let Some(apps) = self.apps_loading.take().and_then(|r| r.try_recv().ok()) {
                    self.catalog.add(apps);
                    self.catalog.loaded = true;
                    self.refresh_alert_controls();
                }
            }
            notifications::CHANGED => self.alerts_changed()?,
            notifications::PERMISSION if self.shell && self.settings.alerts.active() => {
                self.listen();
                self.refresh_alert_controls();
            }
            MUSIC_CHANGED => self.music_changed()?,
            crate::performance::PERFORMANCE_CHANGED => {
                if let Some(snapshot) = self.monitor_metrics.take() {
                    self.collect_game(&snapshot)?;
                    if !(self.metrics.pinned
                        || self.target == View::Panel && self.tab.current == Tab::Performance)
                    {
                        if self.game.as_ref().is_some_and(Game::active) && self.settings.extras.game
                        {
                            self.metrics.record(&snapshot, Instant::now());
                        }
                        return Ok(true);
                    }
                    crate::performance::fps_trace(format_args!(
                        "etapa=interface vista={:?} aba={:?} fixada={} pid={:?} leitura={:?}",
                        self.target,
                        self.tab.current,
                        self.metrics.pinned,
                        snapshot.target.as_ref().map(|t| t.pid),
                        snapshot.fps,
                    ));
                    let panel = self.target == View::Panel && self.tab.current == Tab::Performance;
                    let charts = panel && self.metrics.charts;
                    let animate = panel && !charts && self.animate_controls;
                    let now = Instant::now();
                    let last_point = self.metrics.history.back().map(|p| p.0);
                    let previous = self.metrics.update(snapshot, now, animate);
                    let before = self.metrics_checked.replace(now).unwrap_or(now);
                    if animate && self.metrics.moving(now) {
                        let _ = SetTimer(Some(self.hwnd), TIMER_METRICS, self.meter_step(), None);
                    }
                    let repaint = if charts {
                        last_point != self.metrics.history.back().map(|p| p.0)
                    } else {
                        (panel || (self.target == View::Compact && self.metrics.pinned))
                            && self.metrics.needs_repaint(
                                &previous,
                                before,
                                now,
                                (!panel).then_some(self.settings.extras.capsule),
                            )
                    };
                    if repaint {
                        self.dirty();
                    }
                }
            }
            codex_panel::READY => self.update_codex(false),
            crate::activity::SIGNAL => {
                let opts = self.settings.extras;
                let codex =
                    (crate::activity::START..=crate::activity::END).contains(&wp.0) && lp.0 != 0;
                if (codex && opts.codex) || (wp.0 >= 100 && opts.downloads) {
                    self.codex.panel.received |= codex;
                    if matches!(wp.0, crate::activity::START | crate::activity::RESUME) {
                        self.clear_codex_reaction();
                    }
                    let ending = wp.0 == crate::activity::END
                        && matches!(
                            self.activities.codex_state(Instant::now()),
                            crate::activity::CodexState::Work(_)
                                | crate::activity::CodexState::Waiting
                        );
                    let completed = self.activities.receive(wp.0, lp.0 as u64, Instant::now());
                    if ending
                        && self.activities.codex_state(Instant::now())
                            == crate::activity::CodexState::Finished
                    {
                        self.react(crate::activity::Reaction::Ended);
                    }
                    self.refresh_badge();
                    if let Some(origin) = completed {
                        self.enqueue(Alert::local(
                            Local::Download,
                            origin,
                            tr("Download concluído"),
                        ))?;
                    }
                }
            }
            system::bt::BT_CHANGE => {
                let _ = SetTimer(Some(self.hwnd), TIMER_BT, 400, None);
            }
            crate::weather::READY => {
                self.refresh_weather();
                if self
                    .submenu
                    .as_ref()
                    .is_some_and(|m| m.kind == Action::Weather)
                {
                    self.rebuild_submenu(false);
                }
            }
            system::mic::CHANGED => {
                if self.mic_watch.refresh() && matches!(self.target, View::Compact | View::Panel) {
                    self.dirty();
                }
            }
            system::DEVICE_CHANGED | system::VOLUME_CHANGED => {
                if msg == system::DEVICE_CHANGED {
                    self.end_drag();
                }
                let previous = [self.volume, self.mic, self.session_volume];
                if let Some(audio) = &mut self.audio {
                    if msg == system::DEVICE_CHANGED {
                        audio.reconnect();
                        if self.shell {
                            self.mic_watch.connect(audio, self.hwnd);
                        }
                        if self.sessions_requested {
                            self.sessions.connect(audio, self.hwnd);
                        }
                    }
                    self.volume = audio.output.read();
                    self.mic = audio.input.read();
                    if msg == system::DEVICE_CHANGED {
                        self.liquid[0] = Liquid::at(self.volume.level);
                        self.liquid[1] = Liquid::at(self.mic.level);
                    }
                    self.refresh_session_target();
                    if msg == system::DEVICE_CHANGED {
                        self.mute_swap = [None; 3];
                    } else {
                        for (i, now) in [self.volume, self.mic, self.session_volume]
                            .into_iter()
                            .enumerate()
                        {
                            self.animate_mute(i, previous[i], now);
                        }
                    }
                    if msg == system::DEVICE_CHANGED {
                        self.rebuild_submenu(true);
                    }
                    if self.target == View::Panel
                        && self.submenu.is_none()
                        && (matches!(self.tab.current, Tab::Home | Tab::System)
                            && (previous[..2] != [self.volume, self.mic]
                                || msg == system::DEVICE_CHANGED)
                            || self.tab.current == Tab::Music && msg == system::DEVICE_CHANGED)
                    {
                        self.dirty();
                    }
                }
                if self.target == View::Compact
                    && (msg == system::DEVICE_CHANGED
                        || previous[1].muted != self.mic.muted
                        || previous[1].available != self.mic.available)
                {
                    self.dirty();
                }
                if msg == system::VOLUME_CHANGED {
                    self.volume_notice(previous[0])?;
                }
            }
            system::NETWORK_CHANGED => {
                let previous = self.panel_connections();
                self.wifi_connected = system::wifi_connected();
                self.animate_radio(previous);
                if self
                    .submenu
                    .as_ref()
                    .is_some_and(|menu| menu.kind == Action::Wifi)
                {
                    self.rebuild_submenu(true);
                }
                if self.target == View::Panel
                    && self.tab.current == Tab::System
                    && self.submenu.is_none()
                    && previous != self.panel_connections()
                {
                    self.dirty();
                }
            }
            system::RADIOS_CHANGED => {
                let previous = self.panel_connections();
                if let Some(radios) = &mut self.radios {
                    let failed = radios.update(self.hwnd).is_some();
                    self.connections = radios.states();
                    if failed {
                        self.radio_failure();
                    }
                }
                self.animate_radio(previous);
                if previous.bluetooth != self.connections.bluetooth {
                    self.batteries.invalidate();
                }
                if let Some(kind @ (Action::Bluetooth | Action::Wifi)) =
                    self.submenu.as_ref().map(|menu| menu.kind)
                {
                    if kind == Action::Bluetooth && previous.bluetooth != self.connections.bluetooth
                    {
                        self.request_bluetooth();
                    }
                    self.rebuild_submenu(true);
                }
                if self.target == View::Panel
                    && self.tab.current == Tab::System
                    && self.submenu.is_none()
                    && previous != self.panel_connections()
                {
                    self.dirty();
                }
            }
            system::BLUETOOTH_LIST => self.bluetooth_ready(),
            CONNECT_SESSIONS if self.sessions_requested && !self.sessions.connected() => {
                // Demand can disappear and return before the next paint.
                self.sessions_requested = self.needs_sessions();
                if self.sessions_requested {
                    self.connect_sessions();
                    self.dirty();
                }
            }
            system::SESSIONS_CHANGED if self.target == View::Compact && self.sessions_requested => {
                self.sessions.refresh(self.hwnd);
                self.refresh_session_target();
            }
            system::SESSION_LEVEL_CHANGED
                if self.target == View::Compact && self.sessions_requested =>
            {
                self.sessions.levels();
                self.refresh_session_target();
            }
            system::SESSIONS_CHANGED | system::SESSION_LEVEL_CHANGED
                if self.target == View::Panel && self.sessions_requested =>
            {
                let previous = self.session_volume;
                let serial = self.session_serial;
                if msg == system::SESSIONS_CHANGED {
                    self.sessions.refresh(self.hwnd);
                } else {
                    self.sessions.levels();
                }
                self.refresh_session_target();
                if self.session_serial == serial {
                    self.animate_mute(2, previous, self.session_volume);
                }
                if self
                    .submenu
                    .as_ref()
                    .is_some_and(|menu| menu.kind == Action::Mixer)
                {
                    self.rebuild_submenu(true);
                } else if self.tab.current == Tab::Music
                    && (previous != self.session_volume || msg == system::SESSIONS_CHANGED)
                {
                    self.dirty();
                }
            }
            REPAINT => {
                self.repaint_posted = false;
                self.paint()?;
            }
            crate::accessibility::MENU_COMMAND => {
                if let Some((control, command)) = self.accessible.menu_request(wp.0, lp.0) {
                    self.accessible_menu_action(control, command);
                }
            }
            crate::accessibility::TOGGLE_PERFORMANCE
                if self.submenu.is_none()
                    && self.active_panel()
                    && self.tab.current == Tab::Performance =>
            {
                self.perform(Action::PinPerformance);
            }
            crate::accessibility::SET_VOLUME
                if self.submenu.is_none() && self.active_panel() && self.page_ready() =>
            {
                if let Some(action) = crate::accessibility::action(wp.0 & 3) {
                    let media = action == Action::MediaVolume;
                    if matches!(self.tab.current, Tab::Home | Tab::System | Tab::Music)
                        && media == (self.tab.current == Tab::Music)
                        && (!media || wp.0 >> 2 == self.session_serial)
                    {
                        self.volume_to(action, (lp.0 as f32 / 100_000.0).clamp(0.0, 1.0));
                    }
                }
            }
            TRAY if matches!(lp.0 as u32 & 0xffff, NIN_SELECT | NIN_KEYSELECT)
                || lp.0 as u32 == WM_LBUTTONUP =>
            {
                self.toggle()?
            }
            msg if self.shell && msg == self.taskbar_created => {
                self.refresh_tray(true);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.editor.take();
        self.accessible
            .update(crate::accessibility::State::default());
        unsafe {
            EVENT_WINDOW.set(HWND::default());
            for hook in self.hooks {
                if !hook.is_invalid() {
                    let _ = UnhookWinEvent(hook);
                }
            }
            for timer in [
                TIMER_EDGE,
                TIMER_ANIM,
                TIMER_LEAVE,
                TIMER_NOTICE,
                TIMER_PROGRESS,
                TIMER_DIAGNOSTIC,
                TIMER_RADIO_FAILURE,
                TIMER_FULLSCREEN,
                TIMER_DRAG,
                TIMER_LIQUID,
                TIMER_TABS,
                TIMER_CLOCK,
                TIMER_DATE,
                TIMER_METRICS,
                TIMER_MENU_SCROLL,
                TIMER_PLAYBACK_BARS,
                TIMER_HINT,
                TIMER_COUNTDOWN,
                TIMER_BADGE,
                TIMER_BT,
            ] {
                let _ = KillTimer(Some(self.hwnd), timer);
            }
            if let Some(hotkey) = self.hotkey {
                let _ = UnregisterHotKey(Some(self.hwnd), HOTKEY_IDS[hotkey]);
            }
            if self.shell {
                let _ = Shell_NotifyIconW(NIM_DELETE, &self.tray);
            }
            let _ = DestroyIcon(self.tray.hIcon);
        }
    }
}

unsafe fn with_tray_menu<T>(use_menu: impl FnOnce(HMENU) -> Result<T>) -> Result<T> {
    let (settings, hotkey, previous, toggle, next, volume, alert_status, visible) = APP
        .with_borrow(|app| {
            app.as_ref().map(|app| {
                (
                    app.settings.clone(),
                    app.hotkey,
                    app.music.previous,
                    app.music.toggle,
                    app.music.next,
                    app.volume,
                    app.alert_status,
                    Tab::ALL.map(|t| app.layout().contains(t)),
                )
            })
        })
        .unwrap_or_default();
    let menu = CreatePopupMenu()?;
    let command = (|| {
        let check = |enabled| if enabled { MF_CHECKED } else { MF_UNCHECKED };
        let enabled = |condition| if condition { MF_ENABLED } else { MF_GRAYED };
        AppendMenuW(
            menu,
            MF_STRING,
            1,
            &HSTRING::from(tr("Abrir/recolher ilha")),
        )?;
        AppendMenuW(
            menu,
            MF_STRING | check(settings.quiet),
            2,
            &HSTRING::from(tr("Silenciar avisos em tela cheia")),
        )?;
        AppendMenuW(
            menu,
            MF_STRING,
            4,
            &HSTRING::from(tr("Testar aviso de música")),
        )?;
        let alerts = CreatePopupMenu()?;
        let title = HSTRING::from(if settings.alerts.active() {
            tr("Notificações")
        } else {
            tr("Notificações (desativadas)")
        });
        if let Err(error) = AppendMenuW(menu, MF_POPUP, alerts.0 as usize, &title) {
            let _ = DestroyMenu(alerts);
            return Err(error);
        }
        let opts = settings.alerts;
        let status = HSTRING::from(alert_status.label());
        AppendMenuW(alerts, MF_STRING | MF_GRAYED, 0, &status)?;
        AppendMenuW(
            alerts,
            MF_STRING | check(opts.enabled),
            40,
            &HSTRING::from(tr("Receber notificações do Windows")),
        )?;
        if matches!(
            alert_status,
            notifications::Status::Denied | notifications::Status::Failed
        ) {
            AppendMenuW(
                alerts,
                MF_STRING,
                44,
                &HSTRING::from(tr("Solicitar acesso novamente")),
            )?;
        }
        AppendMenuW(alerts, MF_SEPARATOR, 0, PCWSTR::null())?;
        AppendMenuW(
            alerts,
            MF_STRING,
            49,
            &HSTRING::from(tr("Escolher aplicativos…")),
        )?;
        AppendMenuW(
            alerts,
            MF_STRING | check(opts.new_apps),
            48,
            &HSTRING::from(tr("Receber de novos aplicativos")),
        )?;
        AppendMenuW(alerts, MF_STRING | check(opts.whatsapp), 41, w!("WhatsApp"))?;
        AppendMenuW(
            alerts,
            MF_STRING | check(opts.codex),
            42,
            w!("Codex (ChatGPT)"),
        )?;
        AppendMenuW(
            alerts,
            MF_STRING | check(opts.preview),
            43,
            &HSTRING::from(tr("Mostrar prévias de mensagens")),
        )?;
        AppendMenuW(alerts, MF_SEPARATOR, 0, PCWSTR::null())?;
        AppendMenuW(alerts, MF_STRING, 45, &HSTRING::from(tr("Testar WhatsApp")))?;
        AppendMenuW(
            alerts,
            MF_STRING,
            46,
            &HSTRING::from(tr("Testar tarefa concluída")),
        )?;
        AppendMenuW(
            alerts,
            MF_STRING,
            47,
            &HSTRING::from(tr("Testar pedido de atenção")),
        )?;
        AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())?;
        extras::Preferences::menu(menu)?;
        if visible[Tab::Home.index()] {
            AppendMenuW(
                menu,
                MF_STRING,
                31,
                &HSTRING::from(tr("Abrir aba Principal")),
            )?;
        }
        if visible[Tab::Music.index()] {
            AppendMenuW(menu, MF_STRING, 27, &HSTRING::from(tr("Abrir aba Música")))?;
        }
        if visible[Tab::System.index()] {
            AppendMenuW(menu, MF_STRING, 28, &HSTRING::from(tr("Abrir aba Sistema")))?;
        }
        if visible[Tab::Performance.index()] {
            AppendMenuW(
                menu,
                MF_STRING,
                32,
                &HSTRING::from(tr("Abrir aba Desempenho")),
            )?;
        }
        if visible[Tab::Codex.index()] {
            AppendMenuW(menu, MF_STRING, 33, &HSTRING::from(tr("Abrir aba Codex")))?;
        }
        if visible[Tab::Timers.index()] {
            AppendMenuW(menu, MF_STRING, 34, &HSTRING::from(tr("Abrir aba Tempo")))?;
        }
        if visible[Tab::Weather.index()] {
            AppendMenuW(menu, MF_STRING, 35, &HSTRING::from(tr("Abrir aba Clima")))?;
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())?;
        for (id, label, available) in [
            (20, &HSTRING::from(tr("Faixa anterior")), previous),
            (21, &HSTRING::from(tr("Tocar ou pausar")), toggle),
            (22, &HSTRING::from(tr("Próxima faixa")), next),
            (23, &HSTRING::from(tr("Alternar mudo")), volume.available),
            (24, &HSTRING::from(tr("Diminuir volume")), volume.available),
            (25, &HSTRING::from(tr("Aumentar volume")), volume.available),
            (26, &HSTRING::from(tr("Configurações de rede")), true),
        ] {
            AppendMenuW(menu, MF_STRING | enabled(available), id, label)?;
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())?;
        if hotkey.is_none() {
            AppendMenuW(
                menu,
                MF_STRING | MF_GRAYED,
                0,
                &HSTRING::from(tr("Sem atalho disponível")),
            )?;
        }
        for (index, (_, label)) in HOTKEYS.iter().enumerate() {
            AppendMenuW(
                menu,
                MF_STRING | check(hotkey == Some(index)),
                10 + index,
                *label,
            )?;
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())?;
        AppendMenuW(menu, MF_STRING, 99, &HSTRING::from(tr("Encerrar")))?;
        use_menu(menu)
    })();
    let _ = DestroyMenu(menu);
    command
}

unsafe fn popup(hwnd: HWND, anchor: WPARAM, modern: bool) -> Result<u32> {
    with_tray_menu(|menu| {
        let mut point = POINT {
            x: anchor.0 as i16 as i32,
            y: (anchor.0 >> 16) as i16 as i32,
        };
        if !modern || point == (POINT { x: -1, y: -1 }) {
            GetCursorPos(&mut point)?;
        }
        // A bandeja abre um menu nativo por ação explícita do usuário.
        let _ = SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            None,
            hwnd,
            None,
        )
        .0 as u32;
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        Ok(choice)
    })
}

unsafe fn drain_codex(app: &mut App) {
    while let Some((wp, lp)) = PENDING_CODEX.with_borrow_mut(|queue| queue.pop_front()) {
        report("Sinal Codex", app.handle(crate::activity::SIGNAL, wp, lp));
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_GETOBJECT if lp.0 as i32 == UiaRootObjectId => {
            let bridge = APP.with(|app| {
                app.try_borrow()
                    .ok()
                    .and_then(|app| app.as_ref().map(|app| app.accessible.clone()))
            });
            if let Some(bridge) = bridge {
                return bridge.provider(hwnd, wp, lp);
            }
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_CLOSE => {
            let Ok(old) = APP.with(|slot| slot.try_borrow_mut().map(|mut g| g.take())) else {
                // A nested close runs before the outer dispatch has released App.
                PostQuitMessage(0);
                return LRESULT(0);
            };
            drop(old);
            let _ = DestroyWindow(hwnd);
            return LRESULT(0);
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        TRAY if lp.0 as u32 & 0xffff == WM_CONTEXTMENU || lp.0 as u32 == WM_RBUTTONUP => {
            if APP.with(|slot| slot.try_borrow().is_err()) {
                return LRESULT(0);
            }
            let command = report(
                tr("Menu da bandeja"),
                popup(hwnd, wp, lp.0 as u32 & 0xffff == WM_CONTEXTMENU),
            )
            .unwrap_or(0);
            if command == 99 {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            } else {
                APP.with_borrow_mut(|app| {
                    if let Some(app) = app {
                        report(tr("Opção da bandeja"), app.menu_command(command));
                    }
                });
            }
            return LRESULT(0);
        }
        _ => {}
    }
    // Native calls can pump events before initialization finishes or while APP is borrowed.
    if msg == crate::activity::SIGNAL
        && (crate::activity::START..=crate::activity::END).contains(&wp.0)
    {
        PENDING_CODEX.with_borrow_mut(|queue| {
            if queue.len() == 64 {
                queue.pop_front();
            }
            queue.push_back((wp, lp));
        });
        APP.with(|slot| {
            if let Ok(mut guard) = slot.try_borrow_mut() {
                if let Some(app) = guard.as_mut() {
                    drain_codex(app);
                }
            }
        });
        return LRESULT(0);
    }
    let handled = APP.with(|slot| {
        let Ok(mut guard) = slot.try_borrow_mut() else {
            return false;
        };
        guard
            .as_mut()
            .is_some_and(|app| report(tr("Janela"), app.handle(msg, wp, lp)).unwrap_or(true))
    });
    if handled {
        LRESULT(0)
    } else {
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

pub unsafe fn create_window() -> Result<HWND> {
    let instance = GetModuleHandleW(None)?;
    let class = w!("IlhaPessoal");
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: instance.into(),
        hIcon: LoadIconW(Some(instance.into()), icon::ONYX)?,
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        lpszClassName: class,
        ..Default::default()
    });
    CreateWindowExW(
        WINDOW_STYLE,
        class,
        w!("Ilha pessoal"),
        WS_POPUP,
        0,
        0,
        render::COMPACT.0 as i32,
        render::COMPACT.1 as i32,
        None,
        None,
        Some(instance.into()),
        None,
    )
}

unsafe fn run_app(pinned: bool) -> Result<()> {
    let mutex = CreateMutexW(None, false, w!("Local\\IlhaPessoal-v1"))?;
    let result = if GetLastError() == ERROR_ALREADY_EXISTS {
        Ok(())
    } else {
        run_window(None, false, pinned)
    };
    let _ = CloseHandle(mutex);
    result
}

pub(crate) unsafe fn run_window(
    diagnostic_view: Option<View>,
    visual_fixture: bool,
    performance_fixture: bool,
) -> Result<()> {
    let hwnd = create_window()?;
    let result = (|| {
        let mut app = App::new(hwnd, diagnostic_view.is_none())?;
        if diagnostic_view == Some(View::Notice) {
            app.watch = Some(notifications::Watch::start(
                hwnd,
                notifications::Options::default(),
                Default::default(),
                false,
            )?);
            if visual_fixture {
                for kind in [Kind::Message, Kind::Complete, Kind::Attention] {
                    let mut item = Alert::demo(kind);
                    item.icon = notifications::installed_icon(&item.source);
                    app.pending.push(Instant::now(), item);
                }
            }
        }
        if visual_fixture {
            app.visual_fixture = true;
            app.media = None;
            app.music = diagnostics::sample_music();
            #[cfg(feature = "prova-sessoes")]
            if let Ok(source) = std::env::var("ILHA_FONTE_TESTE") {
                app.visual_fixture = false;
                app.music.source = source;
            }
        }
        if let Some(view) = diagnostic_view {
            app.state.fullscreen = view == View::Hidden;
            app.state.quiet = true;
            app.state.pinned = view == View::Panel;
            if SetTimer(Some(hwnd), TIMER_DIAGNOSTIC, 12000, None) == 0 {
                return Err(Error::from_thread());
            }
        }
        let pin = (performance_fixture && matches!(diagnostic_view, None | Some(View::Compact)))
            || (app.shell && !visual_fixture && app.settings.pinned);
        if pin {
            app.metrics.toggle_pin(Instant::now(), false);
            if app.shell && performance_fixture && !app.settings.pinned {
                app.settings.pinned = true;
                report(tr("Fixação das métricas"), app.settings.save());
            }
            app.update_filters();
        }
        app.reconcile(false)?;
        if performance_fixture && !pin {
            app.perform(Action::Select(Tab::Performance));
        }
        drain_codex(&mut app);
        APP.with_borrow_mut(|slot| *slot = Some(app));
        let mut msg = MSG::default();
        loop {
            let status = GetMessageW(&mut msg, None, 0, 0).0;
            if status == -1 {
                return Err(Error::from_thread());
            }
            if status == 0 {
                return Ok(());
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
            report(tr("Preferências"), release::dispatch(hwnd));
            if !PENDING_CODEX.with_borrow(|queue| queue.is_empty()) {
                APP.with_borrow_mut(|slot| {
                    if let Some(app) = slot {
                        drain_codex(app);
                    }
                });
            }
        }
    })();
    drop(APP.with_borrow_mut(Option::take));
    if IsWindow(Some(hwnd)).as_bool() {
        let _ = DestroyWindow(hwnd);
    }
    result
}

unsafe fn verify_integration() -> Result<()> {
    let hwnd = create_window()?;
    let result = (|| {
        let mut app = App::new(hwnd, false)?;
        let foreground = GetForegroundWindow();
        macro_rules! check {
            ($ok:expr $(,)?) => {
                let passed = $ok;
                if !passed {
                    return Err(Error::new(
                        E_FAIL,
                        concat!("Estado de janela inesperado na linha ", line!(), "."),
                    ));
                }
            };
        }
        with_tray_menu(|menu| {
            let alerts = GetSubMenu(menu, 3);
            let mut name = [0u16; 64];
            let len = GetMenuStringW(menu, 3, Some(&mut name), MF_BYPOSITION);
            check!(
                len > 0
                    && String::from_utf16_lossy(&name[..len as usize]).starts_with("Notificações")
            );
            check!(!alerts.is_invalid());
            for id in [40, 41, 42, 43, 45, 46, 47, 48, 49] {
                check!(GetMenuState(alerts, id, MF_BYCOMMAND) != u32::MAX);
            }
            Ok(())
        })?;
        app.state.pinned = true;
        app.reconcile(false)?;
        check!(
            IsWindowVisible(hwnd).as_bool()
                && !app.state.fullscreen
                && app.tab.current == Tab::Home,
        );
        check!(app.clock.is_some());
        check!(!app.sessions_requested && !app.sessions.connected());
        app.handle(CONNECT_SESSIONS, WPARAM(0), LPARAM(0))?;
        check!(!app.sessions.connected());
        app.close_later()?;
        let deadline = app.leave;
        app.timer(TIMER_LEAVE)?;
        check!(app.leave.is_some() && app.leave == deadline);
        app.pointer(WM_MOUSEMOVE, LPARAM(0))?;
        app.timer(TIMER_LEAVE)?;
        check!(app.leave.is_none() && app.target == View::Panel);
        let original = (app.settings.profile, app.pace, app.on_battery);
        app.pace = options::Profile::Eco;
        app.settings.profile = options::Profile::Auto;
        app.on_battery = false;
        check!(app.animation_step() == USER_TIMER_MINIMUM);
        app.on_battery = true;
        check!(app.animation_step() > USER_TIMER_MINIMUM);
        app.on_battery = false;
        app.settings.profile = options::Profile::Eco;
        check!(app.animation_step() > USER_TIMER_MINIMUM);
        (app.settings.profile, app.pace, app.on_battery) = original;
        let speaker = app.current_volume(Action::Volume);
        let microphone = app.current_volume(Action::MicVolume);
        app.accessible.verify_system(speaker, microphone)?;
        for tab in Tab::ALL {
            let (x, y) = render::tab_center(tab);
            let point = LPARAM(((y * app.scale()) as isize) << 16 | (x * app.scale()) as isize);
            app.pointer(WM_MOUSEMOVE, point)?;
            app.timer(TIMER_HINT)?;
            check!(!app.hint && app.hovered == Some(Action::Select(tab)));
            app.hint_deadline = Some(Instant::now());
            app.timer(TIMER_HINT)?;
            check!(app.hint && app.hint_deadline.is_none());
        }
        app.set_hover(None);
        check!(!app.hint);
        app.tab.select(Tab::Timers);
        app.animate_controls = true;
        for at in [0.3, 0.7] {
            app.set_hover(Some(Action::Stopwatch));
            check!(app.tool_motion.is_some());
            app.tool_motion.as_mut().unwrap().1 -= TOOL_MOTION.mul_f32(at);
            let before = app.tool_emphasis(Instant::now());
            app.set_hover(Some(Action::FocusPicker));
            let (from, _) = app.tool_motion.unwrap();
            check!(from[0] >= before[0] && from[0] > 0. && from[2] == 0.);
            app.tool_motion.as_mut().unwrap().1 -= TOOL_MOTION;
            app.timer(TIMER_DATE)?;
            check!(app.tool_motion.is_none() && app.timer_panel().emphasis == [0., 0., 1.]);
            app.animate_controls = false;
            app.set_hover(None);
            check!(app.tool_motion.is_none() && app.timer_panel().emphasis == [0.; 3]);
            app.animate_controls = true;
        }
        app.tab.select(Tab::Home);
        app.volume = Volume {
            level: 0.52,
            muted: false,
            available: true,
        };
        app.liquid[0] = Liquid::at(0.0);
        app.paint()?;
        if app.liquid_tick.is_none() || app.liquid[0].level() >= app.volume.level {
            return Err(Error::new(
                E_FAIL,
                "A animação da barra de saída não iniciou.",
            ));
        }
        for _ in 0..60 {
            let Some(last) = &mut app.liquid_tick else {
                break;
            };
            *last -= Duration::from_millis(16);
            app.paint()?;
        }
        if app.liquid_tick.is_some() || app.liquid[0].level() != app.volume.level {
            return Err(Error::new(
                E_FAIL,
                "A barra não estabilizou no volume de destino.",
            ));
        }
        app.liquid[0] = Liquid::at(0.13);
        app.volume_to(Action::Volume, app.volume.level);
        check!(app.liquid[0].level() == app.volume.level);
        app.animate_controls = false;
        app.volume = speaker;
        app.paint()?;
        if app.liquid_tick.is_some() || app.liquid[0].level() != speaker.level {
            return Err(Error::new(
                E_FAIL,
                "A barra animou com o movimento desativado.",
            ));
        }
        app.animate_controls = client_animation_enabled();
        app.perform(Action::Select(Tab::Music));
        app.state.pinned = false;
        app.state.notice = true;
        app.reconcile(false)?;
        check!(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0);
        app.state.notice = false;
        app.state.fullscreen = true;
        app.reconcile(false)?;
        if let Some(anim) = &mut app.animation {
            anim.time -= anim.duration;
            app.timer(TIMER_ANIM)?;
        }
        check!(!IsWindowVisible(hwnd).as_bool());
        app.state.fullscreen = false;
        app.reconcile(false)?;
        check!(IsWindowVisible(hwnd).as_bool() && GetForegroundWindow() == foreground);
        let mut track = diagnostics::sample_music();
        let art = track.cover.take();
        app.music_initialized = true;
        app.apply_music(track.clone())?;
        let deadline = app.notice_deadline;
        check!(deadline.is_some() && app.notice_music.as_ref().unwrap().cover.is_none());
        track.cover = art;
        app.apply_cover(Music {
            title: "Anterior".into(),
            ..track.clone()
        });
        app.apply_cover(Music {
            session: track.session + 1,
            ..track.clone()
        });
        check!(app.music.cover.is_none() && app.notice_music.as_ref().unwrap().cover.is_none());
        app.apply_cover(track);
        check!(
            app.notice_deadline == deadline && app.notice_music.as_ref().unwrap().cover.is_some()
        );
        app.stop_notice();
        app.animate_controls = false;
        app.music = Music::default();
        app.reconcile(false)?;
        app.animate_controls = true;
        app.demo = Some(diagnostics::sample_music());
        app.start_notice();
        app.reconcile(false)?;
        check!(app.target == View::Notice);
        let transparent = || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0;
        check!(transparent() && GetForegroundWindow() == foreground);
        if let Some(animation) = &mut app.animation {
            check!(animation.draw == View::Notice && animation.from.size == render::COMPACT);
            animation.time -= animation.duration / 2;
            app.timer(TIMER_ANIM)?;
            check!(transparent() && app.visual.size.1 > render::COMPACT.1);
            if let Some(animation) = &mut app.animation {
                animation.time -= animation.duration;
            }
            app.timer(TIMER_ANIM)?;
        }
        if app.visual.size != render::NOTICE || app.notice_music.is_none() {
            return Err(Error::new(
                E_FAIL,
                "O aviso não chegou ao tamanho esperado.",
            ));
        }
        app.stop_notice();
        app.reconcile(false)?;
        if let Some(animation) = &mut app.animation {
            check!(animation.draw == View::Notice && app.notice_music.is_some());
            check!(transparent());
            animation.time -= animation.duration;
            app.timer(TIMER_ANIM)?;
        }
        check!(app.visual.size == render::COMPACT && !transparent() && app.notice_music.is_none());
        check!(GetForegroundWindow() == foreground);
        app.state.pinned = true;
        app.reconcile(false)?;
        let other = if app.tab.current == Tab::Music {
            Tab::System
        } else {
            Tab::Music
        };
        let first = app.tab.current;
        app.animate_controls = true;
        let other_x = render::tab_center(other).0;
        let point =
            LPARAM(((24.0 * app.scale()) as isize) << 16 | ((other_x * app.scale()) as isize));
        app.pointer(WM_MOUSEMOVE, point)?;
        app.pointer(WM_LBUTTONDOWN, point)?;
        check!(app.active_panel() && app.tab.current == other);
        check!(
            !app.page_ready()
                && app.panel_hit(80., 66.).is_none()
                && app.hit_tab(other_x, 22.) == Some(Action::Select(other))
        );
        if other == Tab::System {
            check!(app.panel_hit(435., 22.) == Some(Action::Settings));
        }
        let tall = render::size(View::Panel, first);
        let short = render::size(View::Panel, other);
        let between = short.1.min(tall.1)..short.1.max(tall.1);
        check!(app.visual.size == tall && tall.1 != short.1);
        let resize = app
            .animation
            .as_mut()
            .ok_or_else(|| Error::from_hresult(E_FAIL))?;
        check!(resize.from.size == tall && resize.to.size == short && resize.at(0.0).size == tall);
        resize.time -= resize.duration / 2;
        check!(app.tab_motion.moving() && app.tab_motion_tick.is_some());
        check!(app.pressed == Some(Action::Select(other)));
        app.paint()?;
        check!(between.contains(&app.visual.size.1));
        app.pointer(WM_LBUTTONUP, point)?;
        for _ in 0..14 {
            app.tab_motion.advance(0.02);
        }
        app.paint()?;
        app.perform(Action::Select(first));
        check!(app.tab.current == first && app.tab_motion.moving());
        let resize = app
            .animation
            .as_mut()
            .ok_or_else(|| Error::from_hresult(E_FAIL))?;
        check!(between.contains(&resize.from.size.1) && resize.to.size == tall);
        resize.time -= resize.duration;
        app.tab_motion.advance(resize.duration.as_secs_f32());
        app.timer(TIMER_ANIM)?;
        check!(app.visual.size == tall && app.animation.is_none());
        for _ in 0..90 {
            let Some(last) = &mut app.tab_motion_tick else {
                break;
            };
            *last -= Duration::from_millis(20);
            app.timer(TIMER_TABS)?;
            app.paint()?;
        }
        check!(app.tab_motion_tick.is_none() && !app.tab_motion.moving() && app.page_ready());
        check!(app.visual.size == tall);
        // Deliver the shell's completion before the first tab tick of a long shrink.
        app.animate_controls = false;
        app.perform(Action::Select(Tab::Performance));
        app.animate_controls = true;
        app.perform(Action::Select(Tab::System));
        let shrink = app
            .animation
            .as_mut()
            .ok_or_else(|| Error::from_hresult(E_FAIL))?;
        shrink.time -= shrink.duration;
        app.timer(TIMER_ANIM)?;
        let body = app.settings.extras.order[app.tab_motion.page().slot.index()];
        if body == Tab::Performance {
            check!(app.visual.size.1 >= 184.);
        }
        app.tab_motion.advance(0.10);
        app.paint()?;
        check!(app.page_ready() && app.visual.size == render::size(View::Panel, Tab::System));
        app.tab_motion.advance(0.1);
        app.paint()?;
        check!(
            app.tab_motion_tick.is_none()
                && app.visual.size == render::size(View::Panel, Tab::System)
        );
        app.animate_controls = false;
        app.perform(Action::Select(other));
        check!(
            app.tab_motion_tick.is_none()
                && app.tab.current == other
                && app.visual.size == short
                && app.animation.is_none(),
        );
        app.perform(Action::Select(Tab::System));
        app.paint()?;
        app.accessible.verify_panel(Tab::ALL.len() + 9)?;
        let (cx, cy) = render::tab_center(Tab::Codex);
        let hit = LPARAM(((cy * app.scale()) as isize) << 16 | (cx * app.scale()) as isize);
        app.pointer(WM_LBUTTONDOWN, hit)?;
        app.pointer(WM_LBUTTONUP, hit)?;
        app.paint()?;
        check!(app.codex_open() && app.panel_hit(434., 22.) == Some(Action::RefreshCodex));
        check!(app.panel_hit(55., 75.).is_none() && app.panel_hit(450., 115.).is_none());
        app.accessible.verify_panel(Tab::ALL.len() + 1)?;
        app.animate_controls = true;
        use crate::activity::{self, CodexState};
        for (code, expected) in [
            (activity::START, CodexState::Work(0)),
            (activity::ASK, CodexState::Waiting),
            (activity::RESUME, CodexState::Work(0)),
            (activity::END, CodexState::Finished),
        ] {
            app.handle(crate::activity::SIGNAL, WPARAM(code), LPARAM(42))?;
            app.paint()?;
            check!(
                app.badge_timer
                    && std::mem::discriminant(&app.codex.panel.state)
                        == std::mem::discriminant(&expected)
            );
        }
        app.animate_controls = false;
        app.paint()?;
        check!(!app.badge_timer);
        app.activities.clear_codex();
        app.refresh_badge();
        app.perform(Action::Select(Tab::System));
        app.paint()?;
        check!(!app.badge_timer && !app.codex_open());
        println!("Codex · quinta aba, acessibilidade, áreas de clique, estados por mensagens, movimento reduzido e saída passaram.");
        check!(app.clock.is_some());
        app.accessible.verify_system(speaker, microphone)?;
        app.perform(Action::Select(Tab::Home));
        app.paint()?;
        app.accessible.verify_system(speaker, microphone)?;
        check!(app.panel_hit(230.0, 77.0).is_none() && app.clock.is_some());
        for tab in [Tab::System, Tab::Home] {
            app.perform(Action::Select(tab));
            app.paint()?;
            for action in [Action::Volume, Action::MicVolume] {
                let area = render::volume_bounds(app.tab.current, action);
                for fraction in [0.0, 0.05, 0.10, 0.15, 0.20, 0.25, 0.52, 0.96, 1.0] {
                    let y = (area.top + (area.bottom - area.top) * 0.5) * app.scale();
                    let x = (area.left + (area.right - area.left) * fraction) * app.scale();
                    let point = LPARAM((y.round() as isize) << 16 | x.round() as isize);
                    let original = app.current_volume(action);
                    let volume = match action {
                        Action::MicVolume => &mut app.mic,
                        _ => &mut app.volume,
                    };
                    volume.available = true;
                    let audio = app.audio.take();
                    app.visual_fixture = true;
                    app.pointer(WM_LBUTTONDOWN, point)?;
                    check!(app.pressed == Some(action) && app.dragging == Some(action));
                    check!((app.current_volume(action).level - fraction).abs() < 0.005);
                    app.pointer(WM_LBUTTONUP, point)?;
                    check!(app.dragging.is_none());
                    let mut screen = POINT {
                        x: x.round() as i32,
                        y: y.round() as i32,
                    };
                    check!(ClientToScreen(hwnd, &mut screen).as_bool());
                    let wheel_point = LPARAM((screen.y as isize) << 16 | screen.x as u16 as isize);
                    for delta in [120_i16, -120] {
                        let before = app.current_volume(action);
                        app.handle(
                            WM_MOUSEWHEEL,
                            WPARAM((delta as u16 as usize) << 16),
                            wheel_point,
                        )?;
                        let expected = (before.level + f32::from(delta) / 6000.0).clamp(0.0, 1.0);
                        check!((app.current_volume(action).level - expected).abs() < 0.0001);
                        check!(app.current_volume(action).muted == original.muted);
                        check!(
                            app.liquid[usize::from(action == Action::MicVolume)].level()
                                == app.current_volume(action).level
                        );
                    }
                    app.visual_fixture = false;
                    app.audio = audio;
                    match action {
                        Action::MicVolume => app.mic = original,
                        _ => app.volume = original,
                    }
                }
            }
        }
        app.paint()?;
        app.repaint_posted = false;
        check!(SetTimer(Some(hwnd), TIMER_DATE, USER_TIMER_MINIMUM, None) != 0);
        for id in [TIMER_ANIM, TIMER_DATE, TIMER_TABS, TIMER_LIQUID] {
            app.timer(id)?;
        }
        check!(KillTimer(Some(hwnd), TIMER_DATE).is_err());
        check!(
            !app.repaint_posted
                && app.animation.is_none()
                && app.tab_motion_tick.is_none()
                && app.date_swap.is_none()
                && app.liquid_tick.is_none(),
        );
        app.animate_controls = true;
        app.state.pinned = false;
        app.reconcile(true)?;
        check!(app.clock.is_some() && app.target == View::Compact);
        let closing = app
            .animation
            .as_mut()
            .ok_or_else(|| Error::from_hresult(E_FAIL))?;
        closing.time -= closing.duration;
        app.timer(TIMER_ANIM)?;
        check!(app.clock.is_none() && app.visual.size == render::COMPACT);
        app.music.playing = false;
        app.state.pinned = true;
        app.reconcile(true)?;
        check!(app.clock.is_some() && app.target == View::Panel);
        let opening = app
            .animation
            .as_mut()
            .ok_or_else(|| Error::from_hresult(E_FAIL))?;
        opening.time -= opening.duration;
        app.timer(TIMER_ANIM)?;
        check!(app.visual.size == render::size(View::Panel, Tab::Home) && app.clock.is_some());
        // Exercise clock message routing with a stale reading, without changing Windows.
        for (message, param) in [
            (WM_TIMECHANGE, 0),
            (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC),
        ] {
            let mut stale = Reading::now().0;
            stale.hour = (stale.hour + 12) % 24;
            app.clock = Some(stale);
            app.handle(message, WPARAM(param as usize), LPARAM(0))?;
            check!(app.clock.is_some_and(|clock| clock.hour != stale.hour));
        }
        app.animate_controls = false;
        app.music = diagnostics::sample_music();
        app.perform(Action::Select(Tab::Music));
        app.paint()?;
        check!(app.sessions_requested == app.audio.is_some() && !app.sessions.connected());
        app.music.competing_source = true;
        app.handle(CONNECT_SESSIONS, WPARAM(0), LPARAM(0))?;
        check!(!app.sessions_requested && !app.sessions.connected());
        app.music.competing_source = false;
        app.paint()?;
        check!(app.sessions_requested == app.audio.is_some());
        if app.audio.is_some() {
            app.animate_controls = true;
            app.state.pinned = false;
            app.state.interaction = false;
            app.reconcile(false)?;
            check!(app.target == View::Compact && app.sessions_requested);
            let mut msg = MSG::default();
            let pending = |msg: &mut MSG| {
                PeekMessageW(
                    msg,
                    Some(hwnd),
                    CONNECT_SESSIONS,
                    CONNECT_SESSIONS,
                    PM_REMOVE,
                )
                .as_bool()
            };
            // Simulate a failed enumeration by consuming the request without a manager.
            while pending(&mut msg) {}
            app.paint()?;
            check!(!pending(&mut msg));
            app.state.pinned = true;
            app.reconcile(false)?;
            check!(app.tab.current == Tab::Music && pending(&mut msg));
            app.animate_controls = false;
        }
        app.accessible.verify_panel(Tab::ALL.len() + 3)?;
        check!(app.panel_hit(300.0, 99.0) == Some(Action::Seek));
        app.music.seek = false;
        check!(app.panel_hit(300.0, 99.0).is_none());
        app.music = Music::default();
        app.perform(Action::Select(Tab::Music));
        check!(app.panel_hit(289.0, 125.0).is_none() && app.panel_hit(448.0, 85.0).is_none());
        let (x, y) = render::tab_center(Tab::System);
        check!(app.panel_hit(x, y) == Some(Action::Select(Tab::System)));
        // No live listener, messages or sound changes in this desktop.
        app.state.pinned = true;
        app.state.interaction = false;
        app.music = diagnostics::sample_music();
        app.enqueue(Alert::demo(Kind::Message))?;
        check!(app.target == View::Panel && !app.state.notice);
        app.state.pinned = false;
        app.reconcile(false)?;
        check!(app.target == View::Notice && !transparent());
        let until = app.notice_deadline;
        for _ in 0..4 {
            app.enqueue(Alert::demo(Kind::Message))?;
        }
        app.timer(TIMER_NOTICE)?; // A stale tick must not dismiss the new alert.
        check!(app.alert.as_ref().unwrap().item.count == 5 && app.notice_deadline == until);
        app.enqueue(Alert::demo(Kind::Complete))?;
        app.enqueue(Alert::demo(Kind::Attention))?;
        let mut song = diagnostics::sample_music();
        song.title = "Outra faixa".into();
        app.apply_music(song)?;
        check!(app.alert.as_ref().unwrap().item.kind == Kind::Message);
        for kind in [Kind::Attention, Kind::Complete] {
            app.notice_deadline = Some(Instant::now());
            app.timer(TIMER_NOTICE)?;
            app.paint()?;
            check!(app.alert.as_ref().unwrap().item.kind == kind && !transparent());
        }
        app.notice_deadline = Some(Instant::now());
        app.timer(TIMER_NOTICE)?;
        check!(
            !transparent()
                && app.target == View::Compact
                && app.music.title == "Outra faixa"
                && app.alert.is_none()
        );
        // A windowed browser may update its title several times during playback.
        app.state.quiet = true;
        app.music_initialized = true;
        for kind in [Kind::Message, Kind::Complete, Kind::Attention] {
            let mut video = diagnostics::sample_music();
            video.source = "msedge.exe".into();
            video.title = "Vídeo de teste".into();
            video.session = 7;
            app.apply_music(video.clone())?;
            check!(!app.state.fullscreen && app.target == View::Notice && app.alert.is_none());
            app.enqueue(Alert::demo(kind))?;
            let deadline = app.notice_deadline;
            check!(app.alert.as_ref().is_some_and(|a| a.item.kind == kind));
            for n in 1..=6 {
                video.title = format!("Capítulo {n}");
                app.apply_music(video.clone())?;
                app.paint()?;
                check!(
                    app.alert.as_ref().is_some_and(|a| a.item.kind == kind)
                        && app.notice_deadline == deadline
                        && !transparent()
                );
            }
            app.notice_deadline = Some(Instant::now());
            app.timer(TIMER_NOTICE)?;
            check!(
                app.target == View::Compact && app.music.playing && app.music.title == "Capítulo 6"
            );
        }
        println!("Menu nativo construído com nove opções de notificação. Vídeo em janela simulado com seis mudanças de título por aviso. WhatsApp, conclusão e atenção mantiveram prioridade e prazo, com retorno ao vídeo.");
        app.metrics.toggle_pin(Instant::now(), false);
        app.enqueue(Alert::demo(Kind::Attention))?;
        check!(app.suspended() && !app.state.notice && app.pending.pop(Instant::now()).is_none());
        app.metrics.toggle_pin(Instant::now(), false);
        app.state.fullscreen = true;
        app.state.quiet = true;
        app.reconcile(false)?;
        app.enqueue(Alert::demo(Kind::Message))?;
        check!(app.target == View::Hidden && app.pending.pop(Instant::now()).is_none());
        app.state.quiet = false;
        app.animate_controls = true;
        app.enqueue(Alert::demo(Kind::Message))?;
        check!(app.animation.as_ref().is_some_and(|m| m.open
            && m.draw == View::Notice
            && m.from.size == render::size(View::Hidden, Tab::System)));
        check!(app.shown && !transparent() && !app.edge_timer);
        app.animation.as_mut().unwrap().time -= Duration::from_millis(EDGE_NOTICE_OPEN_MS);
        app.timer(TIMER_ANIM)?;
        check!(app.visual.size == render::NOTICE && app.animation.is_none());
        app.notice_deadline = Some(Instant::now());
        app.timer(TIMER_NOTICE)?;
        check!(app.target == View::Hidden && app.shown && transparent() && app.alert.is_some());
        app.animation.as_mut().unwrap().time -= Duration::from_millis(EDGE_NOTICE_CLOSE_MS / 2);
        app.timer(TIMER_ANIM)?;
        let width = app.visual.size.0;
        check!(width < render::NOTICE.0 && width > render::COMPACT.0 && !app.edge_timer);
        app.enqueue(Alert::demo(Kind::Complete))?;
        check!(app.animation.as_ref().is_some_and(|m| m.open
            && m.from.size.0 <= width
            && m.from.size.0 > render::COMPACT.0));
        check!(!transparent() && app.alert.as_ref().unwrap().item.kind == Kind::Complete);
        app.state.quiet = true;
        app.stop_notice();
        app.reconcile(false)?;
        check!(!app.shown && app.edge_timer && app.animation.is_none());
        app.state.quiet = false;
        app.animate_controls = false;
        app.enqueue(Alert::demo(Kind::Message))?;
        check!(app.animation.is_none() && app.shown && app.visual.size == render::NOTICE);
        app.stop_notice();
        app.reconcile(false)?;
        check!(
            !app.shown
                && app.animation.is_none()
                && app.edge_timer
                && GetForegroundWindow() == foreground
        );
        println!("Tela cheia induzida: abertura, clique, saída transparente, reversão, silêncio, movimento reduzido e retorno à borda passaram.");
        app.state.fullscreen = false;
        app.reconcile(false)?;
        app.animate_controls = true;
        for command in [45, 46, 47] {
            app.menu_command(command)?;
            app.paint()?;
            check!(app.target == View::Notice && !transparent());
            if let Some(anim) = &mut app.animation {
                anim.time -= anim.duration;
            }
            app.timer(TIMER_ANIM)?;
            app.paint()?;
            check!(app.visual.size == render::NOTICE && app.alert.is_some());
            app.notice_deadline = Some(Instant::now());
            app.timer(TIMER_NOTICE)?;
            if let Some(anim) = &mut app.animation {
                anim.time -= anim.duration;
            }
            app.timer(TIMER_ANIM)?;
            app.paint()?;
            check!(
                !transparent()
                    && app.alert.is_none()
                    && app.target == View::Compact
                    && GetForegroundWindow() == foreground
            );
        }
        app.animate_controls = true;
        app.enqueue(Alert::demo(Kind::Message))?;
        app.discard_external_alert()?;
        check!(app.alert.is_none() && app.target == View::Compact && app.animation.is_none());
        app.enqueue(Alert::demo(Kind::Message))?;
        app.stop_notice();
        app.reconcile(false)?;
        check!(app.animation.is_some());
        app.discard_external_alert()?;
        check!(
            app.alert.is_none() && app.animation.is_none() && app.visual.size == render::COMPACT
        );
        println!("Avisos simulados: fila, agrupamento, atenção prioritária, retorno à música, silêncio em tela cheia, animação, clique em aviso e foco passaram.");
        println!(
            "Painel, abas acionáveis, aviso de música com passagem de clique, tela cheia induzida e retorno sem ativação."
        );
        println!("Barras de áudio com valores simulados: animação, repouso e modo sem movimento.");
        println!("Indicador de abas: transição, reversão em andamento e troca sem animação.");
        println!("Principal padrão, barras compartilhadas via UI Automation e atualização por mensagens de relógio e retomada simuladas.");
        println!("Altura das abas, reversão e modo sem movimento, clique, roda e início/fim de arraste de 0% a 100% em saída e microfone, sem redesenho de animação em repouso.");
        Ok(())
    })();
    let _ = DestroyWindow(hwnd);
    result
}

unsafe fn verify_countdown(from_edge: bool) -> Result<()> {
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    unsafe fn cpu() -> Result<u64> {
        let (mut start, mut end, mut kernel, mut user) = Default::default();
        GetProcessTimes(
            GetCurrentProcess(),
            &mut start,
            &mut end,
            &mut kernel,
            &mut user,
        )?;
        let ticks = |t: windows::Win32::Foundation::FILETIME| {
            ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64
        };
        Ok(ticks(kernel) + ticks(user))
    }
    let hwnd = create_window()?;
    let result = (|| {
        let mut app = App::new(hwnd, false)?;
        app.visual_fixture = true;
        app.media = None;
        app.animate_controls = true;
        app.state.fullscreen = from_edge;
        app.state.quiet = false;
        app.reconcile(false)?;
        let foreground = GetForegroundWindow();
        app.start_alert(Alert::demo(Kind::Message));
        app.reconcile(false)?;
        let start = Instant::now();
        let baseline = cpu()?;
        APP.with_borrow_mut(|slot| *slot = Some(app));
        let mut stamps = Vec::new();
        let mut edge_steps = [0, 0];
        let mut cost = Duration::ZERO;
        let mut message = MSG::default();
        let watchdog = SetTimer(Some(hwnd), 999, 5000, None);
        if watchdog == 0 {
            return Err(Error::from_thread());
        }
        while GetMessageW(&mut message, Some(hwnd), 0, 0).0 > 0 {
            let t = Instant::now();
            DispatchMessageW(&message);
            if message.message == REPAINT && start.elapsed() > Duration::from_millis(300) {
                cost += t.elapsed();
                stamps.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            let done = APP.with_borrow(|slot| -> Result<bool> {
                let app = slot.as_ref().unwrap();
                if !from_edge {
                    return Ok(!app.state.notice);
                }
                if GetForegroundWindow() != foreground {
                    return Err(Error::new(E_FAIL, "O foco mudou."));
                }
                if message.message == WM_TIMER && message.wParam.0 == TIMER_ANIM && app.shown {
                    let mut bounds = RECT::default();
                    GetWindowRect(hwnd, &mut bounds)?;
                    if bounds.top != app.monitor.rcMonitor.top
                        || (bounds.left + bounds.right - 2 * app.center()).abs() > 1
                    {
                        return Err(Error::new(
                            E_FAIL,
                            "O aviso saiu do centro ou da borda superior.",
                        ));
                    }
                    if let Some(anim) = &app.animation {
                        edge_steps[usize::from(!anim.open)] += 1;
                    }
                }
                Ok(!app.state.notice && !app.shown && app.edge_timer && app.animation.is_none())
            })?;
            if done || start.elapsed() > Duration::from_secs(4) {
                break;
            }
        }
        let _ = KillTimer(Some(hwnd), watchdog);
        let elapsed = start.elapsed().as_secs_f64();
        let cpu_ms = (cpu()? - baseline) as f64 / 10000.;
        if from_edge {
            if edge_steps.iter().any(|&n| n < 2)
                || !(3.15..3.75).contains(&elapsed)
                || IsWindowVisible(hwnd).as_bool()
            {
                return Err(Error::new(
                    E_FAIL,
                    format!("Falha na animação da borda {edge_steps:?} em {elapsed:.3} s"),
                ));
            }
            println!("Tela cheia induzida em janela isolada, aviso simulado. {} etapas intermediárias de entrada, {} de saída. Ciclo de {elapsed:.3} s. Centro, topo, foco e ocultação confirmados.",edge_steps[0],edge_steps[1]);
            return Ok(());
        }
        if stamps.len() < 3 || !(2.95..3.5).contains(&elapsed) {
            return Err(Error::new(
                E_FAIL,
                format!(
                    "Contagem incompleta em {elapsed:.3} s, {} pinturas",
                    stamps.len()
                ),
            ));
        }
        let mut gaps: Vec<_> = stamps.windows(2).map(|p| p[1] - p[0]).collect();
        gaps.sort_by(f64::total_cmp);
        let n = stamps.len();
        let hz = 1000.0 * gaps.len() as f64 / (stamps[n - 1] - stamps[0]);
        let median = gaps[gaps.len() / 2];
        let p95 = gaps[gaps.len() * 95 / 100];
        let max = gaps[gaps.len() - 1];
        let avg = cost.as_secs_f64() * 1000.0 / n as f64;
        println!("Aviso simulado de {elapsed:.3} s, CPU do processo {cpu_ms:.1} ms. Após 300 ms, {n} pinturas, {hz:.1} Hz, mediana {median:.2} ms, p95 {p95:.2} ms, máximo {max:.2} ms, despacho médio {avg:.3} ms.");
        Ok(())
    })();
    drop(APP.with_borrow_mut(Option::take));
    let _ = DestroyWindow(hwnd);
    result
}

unsafe fn verify_playback_bars() -> Result<()> {
    let hwnd = create_window()?;
    let result = (|| {
        let mut app = App::new(hwnd, false)?;
        app.visual_fixture = true;
        app.animate_controls = true;
        app.music = diagnostics::sample_music();
        app.reconcile(false)?;
        let check = |ok, message| {
            if ok {
                Ok(())
            } else {
                Err(Error::new(E_FAIL, message))
            }
        };
        let start = Instant::now() + Duration::from_secs(1);
        let a = app.compact_playback_bars(View::Compact, start);
        let b = app.compact_playback_bars(View::Compact, start + Duration::from_millis(198));
        check(a != b && app.playback_bars_timer, "A cápsula não animou.")?;

        app.music.playing = false;
        let paused = start + Duration::from_millis(200);
        check(
            app.compact_playback_bars(View::Compact, paused) == b,
            "A pausa saltou de altura.",
        )?;
        check(
            app.compact_playback_bars(View::Compact, paused + Duration::from_millis(160))
                == Some(DOTS)
                && !app.playback_bars_timer,
            "A pausa não chegou aos pontos ou deixou o timer ativo.",
        )?;
        app.music.playing = true;
        let resumed = paused + Duration::from_millis(200);
        check(
            app.compact_playback_bars(View::Compact, resumed) == Some(DOTS),
            "A retomada saltou de altura.",
        )?;

        app.state.interaction = true;
        app.reconcile(false)?;
        check(
            !app.playback_bars_timer,
            "A aba aberta deixou o timer ativo.",
        )?;
        app.state.interaction = false;
        app.state.fullscreen = true;
        app.reconcile(false)?;
        check(
            !app.playback_bars_timer,
            "A Ilha oculta deixou o timer ativo.",
        )?;
        app.state.fullscreen = false;
        app.reconcile(false)?;
        check(
            app.playback_bars_timer,
            "A cápsula visível não retomou o timer.",
        )?;
        app.metrics.toggle_pin(Instant::now(), false);
        app.paint()?;
        check(
            !app.playback_bars_timer,
            "As métricas fixadas deixaram o timer ativo.",
        )?;
        app.metrics.toggle_pin(Instant::now(), false);
        app.animate_controls = false;
        check(
            app.compact_playback_bars(View::Compact, Instant::now()) == Some(REST)
                && !app.playback_bars_timer,
            "Movimento reduzido não manteve o indicador estático.",
        )?;
        app.animate_controls = true;
        app.paint()?;
        let started = Instant::now();
        let mut updates = 0;
        let mut paint_time = Duration::ZERO;
        let mut message = MSG::default();
        while started.elapsed() < Duration::from_secs(2) {
            if PeekMessageW(&mut message, Some(hwnd), WM_TIMER, WM_TIMER, PM_REMOVE).as_bool()
                && message.wParam.0 == TIMER_PLAYBACK_BARS
            {
                let previous = app.playback_bars.heights;
                let frame_start = Instant::now();
                app.timer(TIMER_PLAYBACK_BARS)?;
                if !app.repaint_posted {
                    continue;
                }
                let _ = PeekMessageW(&mut message, Some(hwnd), REPAINT, REPAINT, PM_REMOVE);
                app.repaint_posted = false;
                app.paint()?;
                if app.playback_bars.heights != previous {
                    paint_time += frame_start.elapsed();
                    updates += 1;
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        println!(
            "Cápsula sintética: {updates} atualizações em {:.2} s, apresentação média de {:.3} ms.",
            started.elapsed().as_secs_f64(),
            paint_time.as_secs_f64() * 1000.0 / f64::from(updates.max(1)),
        );
        check(
            (45..=70).contains(&updates),
            "A cadência ficou fora do intervalo esperado.",
        )?;
        println!("Indicador: pausa, retomada, painel, ocultação, fixação e movimento reduzido verificados em HWND isolado.");
        Ok(())
    })();
    let _ = DestroyWindow(hwnd);
    result
}

unsafe fn verify_performance_pin(probe_pid: Option<u32>) -> Result<()> {
    use crate::performance::Reading;
    let hwnd = create_window()?;
    let result = (|| {
        let mut app = App::new(hwnd, false)?;
        if let Some(pid) = probe_pid {
            app.monitor_metrics.set_probe_pid(pid);
        }
        app.animate_controls = false;
        let check = |ok, message| {
            if ok {
                Ok(())
            } else {
                Err(Error::new(E_FAIL, message))
            }
        };
        let foreground = GetForegroundWindow();
        let collect = |app: &App, after: Option<Instant>| {
            let deadline = Instant::now() + Duration::from_secs(6);
            while Instant::now() < deadline {
                if let Some(snapshot) = app.monitor_metrics.take() {
                    if matches!(snapshot.ram, Reading::Available { at, .. } if after.is_none_or(|old| at > old))
                        && snapshot.cpu.value(Instant::now()).is_some()
                        && probe_pid.is_none_or(|pid| {
                            snapshot
                                .target
                                .as_ref()
                                .is_some_and(|target| target.pid == pid)
                                && snapshot.fps.value(Instant::now()).is_some()
                        })
                    {
                        return Ok(snapshot);
                    }
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(Error::new(
                E_FAIL,
                "O coletor não publicou RAM e CPU no prazo.",
            ))
        };
        app.state.interaction = true;
        app.reconcile(false)?;
        app.perform(Action::Select(Tab::Performance));
        app.paint()?;
        let snapshot = collect(&app, None)?;
        app.metrics.update(snapshot, Instant::now(), false);
        check(
            app.active_panel() && app.tab.current == Tab::Performance && !app.metrics.pinned,
            "Desempenho deve abrir com fixação desligada.",
        )?;
        app.accessible.verify_pin(false)?;
        let chart_point =
            LPARAM(((22. * app.scale()) as isize) << 16 | (52. * app.scale()) as isize);
        for charts in [true, false] {
            app.pointer(WM_LBUTTONDOWN, chart_point)?;
            app.pointer(WM_LBUTTONUP, chart_point)?;
            app.paint()?;
            check(
                app.metrics.charts == charts
                    && !app.metrics.pinned
                    && !app.metrics.history.is_empty(),
                "Troca da vista de 60 s falhou.",
            )?;
            app.accessible.verify_panel(Tab::ALL.len() + 1)?;
        }
        println!("Histórico de 60 s · clique, acessibilidade, amostra real e retorno passaram.");
        let pin = render::PIN_BUTTON;
        let px = ((pin.left + pin.right) * 0.5 * app.scale()).round() as isize;
        let py = ((pin.top + pin.bottom) * 0.5 * app.scale()).round() as isize;
        let point = LPARAM(py << 16 | px);
        app.pointer(WM_LBUTTONDOWN, point)?;
        app.pointer(WM_LBUTTONUP, point)?;
        app.paint()?;
        check(
            app.metrics.pinned && app.active_panel(),
            "Fixar fechou o painel ou perdeu o estado.",
        )?;
        app.accessible.verify_pin(true)?;
        app.state.interaction = false;
        app.reconcile(true)?;
        check(
            app.target == View::Compact && app.visual.size == render::PINNED,
            "A cápsula fixada não apareceu.",
        )?;
        let Reading::Available { at, .. } = app.metrics.snapshot.ram else {
            return Err(Error::new(E_FAIL, "RAM não disponível."));
        };
        let newer = collect(&app, Some(at))?;
        if probe_pid.is_some() {
            println!(
                "FPS exibidos atualizados no painel e na cápsula fixada: {:.2}.",
                newer.fps.value(Instant::now()).unwrap_or(0.0)
            );
        }
        app.metrics.update(newer, Instant::now(), false);
        app.music = diagnostics::sample_music();
        app.start_notice();
        app.reconcile(false)?;
        check(
            app.target == View::Compact && app.visual.size == render::PINNED && app.state.notice,
            "O aviso da faixa cobriu a cápsula fixada.",
        )?;
        app.stop_notice();
        app.state.fullscreen = true;
        app.reconcile(false)?;
        check(
            app.target == View::Compact && IsWindowVisible(hwnd).as_bool(),
            "A cápsula fixada sumiu em tela cheia induzida.",
        )?;
        app.state.interaction = true;
        app.reconcile(true)?;
        check(
            app.tab.current == Tab::Performance,
            "Cápsula fixada abriu a aba errada.",
        )?;
        app.perform(Action::Select(Tab::System));
        app.paint()?;
        check(
            app.tab.current == Tab::System && app.metrics.pinned,
            "A escolha manual foi perdida.",
        )?;
        app.state.interaction = false;
        app.reconcile(false)?;
        app.state.interaction = true;
        app.reconcile(false)?;
        check(
            app.tab.current == Tab::Performance && app.metrics.pinned,
            "Desempenho não voltou na reabertura.",
        )?;
        app.pointer(WM_LBUTTONDOWN, point)?;
        app.pointer(WM_LBUTTONUP, point)?;
        check(
            !app.metrics.pinned && app.active_panel(),
            "Desafixar mudou a aba ou a deixou travada.",
        )?;
        app.state.interaction = false;
        app.reconcile(true)?;
        check(
            app.target == View::Hidden,
            "A regra de tela cheia não foi restaurada.",
        )?;
        app.state.fullscreen = false;
        app.reconcile(false)?;
        check(
            app.target == View::Compact && app.visual.size == render::COMPACT,
            "A cápsula normal não foi restaurada.",
        )?;
        check(
            GetForegroundWindow() == foreground,
            "A Ilha alterou o foco.",
        )?;
        std::thread::sleep(Duration::from_millis(1200));
        check(
            app.monitor_metrics.take().is_none(),
            "O coletor continuou ativo sem consumidor.",
        )?;
        println!("Fixação Win32 isolada: cliques, acessibilidade, CPU/RAM ao vivo na cápsula, aviso suprimido, retorno após mudar de aba, tela cheia induzida, foco e suspensão do coletor.");
        Ok(())
    })();
    let _ = DestroyWindow(hwnd);
    result
}

unsafe fn verify_tab_audio() -> Result<()> {
    let hwnd = create_window()?;
    let result = (|| {
        let mut app = App::new(hwnd, false)?;
        app.animate_controls = false;
        app.state.pinned = true;
        app.reconcile(false)?;
        let verify = |app: &App| app.accessible.verify_system(app.volume, app.mic);
        for (action, label, source, destination) in [
            (Action::Volume, "Saída", Tab::Home, Tab::System),
            (Action::MicVolume, "Microfone", Tab::System, Tab::Home),
        ] {
            let original = app.current_volume(action);
            if !original.available {
                println!("{label}: indisponível, teste de escrita não executado.");
                continue;
            }
            let target = if original.level > 0.10 {
                original.level - 0.04
            } else {
                original.level + 0.04
            };
            app.perform(Action::Select(source));
            let trial: Result<()> = (|| {
                app.volume_to(action, target);
                let changed = app.current_volume(action);
                if !changed.available
                    || (changed.level - target).abs() > 0.02
                    || changed.muted != original.muted
                {
                    return Err(Error::new(
                        E_FAIL,
                        "O dispositivo não confirmou o nível solicitado.",
                    ));
                }
                app.paint()?;
                verify(&app)?;
                app.perform(Action::Select(destination));
                app.paint()?;
                verify(&app)?;
                Ok(())
            })();
            let audio = app
                .audio
                .as_ref()
                .ok_or_else(|| Error::from_hresult(E_FAIL))?;
            let endpoint = if action == Action::Volume {
                &audio.output
            } else {
                &audio.input
            };
            endpoint.level(original.level)?;
            let restored = endpoint.read();
            if !restored.available
                || (restored.level - original.level).abs() > 0.005
                || restored.muted != original.muted
            {
                return Err(Error::new(
                    E_FAIL,
                    "O dispositivo não confirmou a restauração do volume.",
                ));
            }
            app.handle(system::VOLUME_CHANGED, WPARAM(0), LPARAM(0))?;
            trial?;
            app.paint()?;
            verify(&app)?;
            app.perform(Action::Select(source));
            app.paint()?;
            verify(&app)?;
            println!("{label}: nível real alterado em {source:?}, confirmado em {destination:?} e restaurado nos dois.");
        }
        Ok(())
    })();
    let _ = DestroyWindow(hwnd);
    result
}

pub fn run() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        RoInitialize(RO_INIT_MULTITHREADED)?;
        let mut args = std::env::args_os().skip(1);
        if args.len() == 0 {
            crate::i18n::Language::Windows.activate();
        }
        let result = match args.next().as_deref().and_then(|arg| arg.to_str()) {
            Some("--diagnostico-custo-extra") => {
                let mode = args.next().unwrap_or_default();
                diagnostics::isolated(move || extras::cost(mode.to_str().unwrap_or_default()))
            }
            Some(mode @ ("--previews-portabilidade" | "--previews-portabilidade-en")) => {
                if mode.ends_with("-en") {
                    crate::i18n::Language::English.activate();
                }
                let dir = args
                    .next()
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| "previews-portabilidade".into());
                diagnostics::portable_previews(&dir)?;
                diagnostics::isolated(move || menus::portable_previews(&dir))
            }
            Some("--diagnostico-atividades") => diagnostics::isolated(|| extras::verify()),
            Some("--diagnostico-baterias") => {
                let start = Instant::now();
                let levels = system::peripherals::read(true);
                println!(
                    "{} periféricos · {} com carga informada | leitura em {} ms",
                    levels.len(),
                    levels.iter().filter(|b| b.percent.is_some()).count(),
                    start.elapsed().as_millis()
                );
                if let Some(dir) = args.next() {
                    diagnostics::battery_previews(std::path::Path::new(&dir), Some(&levels))?;
                }
                Ok(())
            }
            Some("--previews-baterias") => {
                let dir = args
                    .next()
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| "previews-baterias".into());
                diagnostics::battery_previews(&dir, None)?;
                diagnostics::isolated(move || menus::battery_previews(&dir))
            }
            Some("--diagnostico-steam") => {
                crate::steam::probe();
                Ok(())
            }
            Some("--diagnostico-links") => {
                let mut w = system::bt::Watch::start(HWND::default());
                std::thread::sleep(Duration::from_secs(2));
                println!(
                    "Observadores Bluetooth ativos {} · avisos iniciais {}",
                    w.count(),
                    w.changes().len()
                );
                Ok(())
            }
            Some("--diagnostico-temperaturas") => {
                crate::performance::game::probe();
                Ok(())
            }
            Some("--diagnostico-contagem") => diagnostics::isolated(|| verify_countdown(false)),
            Some("--diagnostico-borda") => diagnostics::isolated(|| verify_countdown(true)),
            Some("--diagnostico-custo-avisos") => notifications::measure(),
            Some("--diagnostico-notificacoes") => crate::notifications::probe(),
            Some("--diagnostico") => diagnostics::probe(),
            Some("--diagnostico-desempenho") => {
                let input = args.next();
                let pid = input
                    .as_ref()
                    .and_then(|arg| arg.to_str()?.parse::<u32>().ok());
                if input.is_some() && pid.is_none_or(|id| id == 0) {
                    Err(Error::new(
                        windows::core::HRESULT(0x80070057u32 as i32),
                        "Informe um PID válido.",
                    ))
                } else {
                    crate::performance::probe(pid);
                    Ok(())
                }
            }
            Some("--diagnostico-fps") => (|| {
                let target = args.next();
                let pid =
                    match target.as_deref().and_then(|arg| arg.to_str()) {
                        None | Some("foco") => None,
                        Some(pid) => {
                            Some(pid.parse::<u32>().ok().filter(|&pid| pid != 0).ok_or_else(
                                || Error::new(E_INVALIDARG, "Use um PID válido ou foco."),
                            )?)
                        }
                    };
                let seconds = if let Some(raw) = args.next() {
                    raw.to_str()
                        .and_then(|raw| raw.parse::<u64>().ok())
                        .filter(|n| (1..=120).contains(n))
                        .ok_or_else(|| {
                            Error::new(E_INVALIDARG, "Duração entre 1 e 120 segundos.")
                        })?
                } else {
                    12
                };
                crate::performance::fps_probe(pid, seconds);
                Ok(())
            })(),
            Some("--diagnostico-fps-csv") => {
                let file = args.next().map(std::path::PathBuf::from);
                let pid = args
                    .next()
                    .and_then(|arg| arg.to_str()?.parse::<u32>().ok());
                match file.zip(pid) {
                    Some((file, pid)) => crate::performance::replay(&file, pid),
                    None => Err(Error::new(E_FAIL, "Informe arquivo de teste e PID.")),
                }
            }
            Some("--diagnostico-janela") => diagnostics::window(),
            Some("--diagnostico-integrado") => diagnostics::isolated(|| verify_integration()),
            Some("--diagnostico-barrinhas") => diagnostics::isolated(|| verify_playback_bars()),
            Some("--test-displays") => diagnostics::isolated(|| displays::verify()),
            Some("--diagnostico-menus") => diagnostics::isolated(|| menus::verify()),
            Some("--diagnostico-bluetooth") => diagnostics::bluetooth_probe(),
            Some("--diagnostico-rede") => system::traffic::probe(),
            Some("--diagnostico-clima") => crate::weather::probe(),
            Some("--diagnostico-microfone") => diagnostics::isolated(|| {
                let hwnd = create_window()?;
                let result = system::mic::probe(hwnd);
                let _ = DestroyWindow(hwnd);
                result
            }),
            Some("--diagnostico-fixar") => {
                let pid = args
                    .next()
                    .map(|raw| {
                        raw.to_str()
                            .and_then(|p| p.parse::<u32>().ok())
                            .filter(|&pid| pid != 0)
                            .ok_or_else(|| Error::new(E_INVALIDARG, "Informe um PID válido."))
                    })
                    .transpose()?;
                diagnostics::isolated(move || verify_performance_pin(pid))
            }
            Some("--diagnostico-audio-abas") => {
                if args.next().is_some_and(|v| v == "--alterar-niveis-reais") {
                    diagnostics::isolated(|| verify_tab_audio())
                } else {
                    Err(Error::new(E_FAIL,"Teste de escrita global desativado. Use --diagnostico-atividades para níveis simulados."))
                }
            }
            Some("--diagnostico-dispositivos") => diagnostics::device_probe(),
            Some("--diagnostico-sessoes") => diagnostics::session_probe(),
            #[cfg(feature = "prova-sessoes")]
            Some("--diagnostico-controle-sessao") => diagnostics::session_control_probe(),
            #[cfg(feature = "prova-sessoes")]
            Some("--diagnostico-pico-sessao") => diagnostics::peak_probe(),
            Some("--diagnostico-visual") => run_window(None, true, false),
            Some("--diagnostico-capsula-avisos") => {
                diagnostics::isolated(|| run_window(Some(View::Notice), true, false))
            }
            Some("--diagnostico-repouso") => {
                let mode = args.next();
                match mode.as_deref().and_then(|value| value.to_str()) {
                    Some("compacta") => diagnostics::idle(View::Compact, false),
                    Some("escuta") => diagnostics::idle(View::Notice, false),
                    Some("painel") => diagnostics::idle(View::Panel, false),
                    Some("oculta") => diagnostics::idle(View::Hidden, false),
                    Some("desempenho") => diagnostics::idle(View::Panel, true),
                    Some("fixada") => diagnostics::idle(View::Compact, true),
                    _ => Err(Error::new(
                        windows::core::HRESULT(0x80070057u32 as i32),
                        "Use compacta, escuta, painel, oculta, desempenho ou fixada.",
                    )),
                }
            }
            Some("--diagnostico-codex") => codex_panel::verify(),
            Some("--previews-codex") => diagnostics::codex_previews(
                &args
                    .next()
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| "previews-codex".into()),
            ),
            Some("--previews-atividades") => {
                let dir = args
                    .next()
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| "previews-atividades".into());
                diagnostics::activity_previews(&dir)?;
                diagnostics::isolated(move || menus::tool_previews(&dir))
            }
            Some("--previews-borda") => {
                let dir = args
                    .next()
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| "previews-borda".into());
                diagnostics::edge_previews(&dir)
            }
            Some("--previews") => {
                let dir = args
                    .next()
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| "previews".into());
                diagnostics::previews(&dir)
            }
            Some("--fixada") => run_app(true),
            Some("--iniciar-com-windows") => startup::set(true),
            Some("--desativar-inicio") => startup::set(false),
            Some("--verificar-inicio") => {
                startup::enabled().map(|yes| println!("Inicialização registrada = {yes}"))
            }
            Some("--login") => run_app(false),
            None => run_app(false),
            Some(_) => Err(Error::new(
                windows::core::HRESULT(0x80070057u32 as i32),
                tr("Argumento desconhecido."),
            )),
        };
        RoUninitialize();
        if let Err(error) = &result {
            if std::env::args_os().nth(1).is_none() {
                let title = w!("Obsidiana");
                let text = HSTRING::from(format!("{}\n{error}", tr("A Ilha não pôde iniciar.")));
                MessageBoxW(None, &text, title, MB_OK | MB_ICONERROR);
            }
        }
        result
    }
}

fn settings_uri(action: Action) -> Option<&'static str> {
    Some(match action {
        Action::Wifi => "ms-settings:network-wifi",
        Action::Bluetooth => "ms-settings:bluetooth",
        Action::Output | Action::Input => "ms-settings:sound",
        Action::Mixer => "ms-settings:apps-volume",
        _ => return None,
    })
}

fn client_animation_enabled() -> bool {
    let mut enabled = BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut enabled as *mut BOOL).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    enabled.as_bool()
}

fn needs_volume_write(current: f32, target: f32) -> bool {
    current != target && (matches!(target, 0.0 | 1.0) || (current - target).abs() >= 0.004)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn near_endpoints_still_requests_exact_volume() {
        assert!(needs_volume_write(0.997, 1.0));
        assert!(needs_volume_write(0.003, 0.0));
        assert!(!needs_volume_write(0.0, 0.0));
        assert!(!needs_volume_write(0.52, 0.522));
    }

    #[test]
    fn system_controls_route_to_their_windows_settings_pages() {
        for (action, path) in [
            (Action::Wifi, "ms-settings:network-wifi"),
            (Action::Bluetooth, "ms-settings:bluetooth"),
            (Action::Output, "ms-settings:sound"),
            (Action::Input, "ms-settings:sound"),
        ] {
            assert_eq!(settings_uri(action), Some(path));
        }
    }
    #[test]
    fn hidden_alert_has_a_continuous_symmetric_shell() {
        assert_eq!(
            edge_notice_pose(true, 0.).0,
            render::size(View::Hidden, Tab::Home)
        );
        assert_eq!(edge_notice_pose(true, 1.), (render::NOTICE, 1.));
        let mut prev = (0., 0.);
        for tick in 0..=100 {
            let p = tick as f32 / 100.;
            let (size, reveal) = edge_notice_pose(true, p);
            let (back, _) = edge_notice_pose(false, 1. - p);
            assert!(size.0 >= prev.0 && size.1 >= prev.1);
            assert!((back.0 - size.0).abs() < 0.001 && (back.1 - size.1).abs() < 0.001);
            assert!((0.0..=1.0).contains(&reveal));
            prev = size;
        }
    }

    #[test]
    fn reversing_expansion_keeps_current_shape_and_content() {
        let opening = Animation {
            from: Visual::at(View::Compact, Tab::System),
            to: Visual::at(View::Panel, Tab::System),
            time: Instant::now(),
            duration: Duration::from_millis(OPEN_MS),
            open: true,
            draw: View::Panel,
        };
        let midway = opening.at(0.44);
        let closing = Animation {
            from: midway,
            to: Visual::at(View::Compact, Tab::System),
            open: false,
            ..opening
        };
        assert_eq!(closing.at(0.0).size, midway.size);
        assert_eq!(closing.at(0.0).reveal, midway.reveal);
        let reversed = Animation {
            from: closing.at(0.13),
            to: Visual::at(View::Panel, Tab::System),
            open: true,
            ..closing
        };
        assert_eq!(reversed.at(0.0).size, reversed.from.size);
        assert_eq!(reversed.at(0.0).reveal, reversed.from.reveal);
        assert_eq!(
            reversed.at(1.0).size,
            render::size(View::Panel, Tab::System)
        );
        assert_eq!(reversed.at(1.0).reveal, 1.0);
    }
}
