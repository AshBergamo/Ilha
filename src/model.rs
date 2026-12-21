use crate::i18n::tr;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

pub const HOVER_MS: u32 = 150;
pub const LEAVE_MS: u32 = 220;
pub const EDGE_POLL_MS: u32 = 120;
pub const EDGE_DWELL_MS: u64 = 240;
pub const NOTICE_MS: u32 = 3000;
pub const OPEN_MS: u64 = 230;
pub const CLOSE_MS: u64 = 170;
pub const FRAME_MS: u32 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Hidden,
    Compact,
    Panel,
    Notice,
}

#[derive(Default)]
pub struct Visibility {
    pub fullscreen: bool,
    pub interaction: bool,
    pub pinned: bool,
    pub notice: bool,
    pub quiet: bool,
}

impl Visibility {
    pub fn view(&self) -> View {
        if self.interaction || self.pinned {
            View::Panel
        } else if self.notice && !(self.fullscreen && self.quiet) {
            View::Notice
        } else if self.fullscreen {
            View::Hidden
        } else {
            View::Compact
        }
    }

    pub fn toggle(&mut self) {
        let open = self.view() == View::Panel;
        self.interaction = false;
        self.notice = false;
        self.pinned = !open;
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Bounds {
    fn matches(self, other: Self, tolerance: i32) -> bool {
        (self.left - other.left).abs() <= tolerance
            && (self.top - other.top).abs() <= tolerance
            && (self.right - other.right).abs() <= tolerance
            && (self.bottom - other.bottom).abs() <= tolerance
    }
}

pub fn fullscreen(frame: Bounds, monitor: Bounds, work: Bounds, maximized_framed: bool) -> bool {
    // shortcut: a framed app matching the work area is treated as maximized, add app-specific evidence if its fullscreen retains the same style and bounds.
    if maximized_framed && frame.matches(work, 2) {
        return false;
    }
    frame.matches(monitor, 2)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Select(Tab),
    Previous,
    Toggle,
    Next,
    Mute,
    Volume,
    MicVolume,
    MicMute,
    MediaVolume,
    MediaMute,
    Wifi,
    Traffic,
    Stopwatch,
    ToggleTimer,
    ResetTimer,
    DurationPicker,
    FocusPicker,
    Calendar,
    Batteries,
    RenameBattery,
    Weather,
    Bluetooth,
    Output,
    Input,
    Mixer,
    Alerts,
    AlertHistory,
    AlertApps,
    Settings,
    RefreshCodex,
    Activities,
    AudioStyle,
    Palette,
    ClockStyle,
    TabOrder,
    TabVisibility,
    Options,
    Updates,
    Support,
    Integrations,
    TabSlot(usize),
    Capsule,
    MetricOrder,
    MetricSlot(usize),
    PinPerformance,
    Charts,
    MetricInfo(usize),
    TrackInfo(bool),
    Seek,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Home,
    Music,
    System,
    Performance,
    Codex,
    Timers,
    Weather,
}

impl Tab {
    pub const ALL: [Self; 7] = [
        Self::Home,
        Self::Music,
        Self::System,
        Self::Performance,
        Self::Codex,
        Self::Timers,
        Self::Weather,
    ];

    pub fn slot(self, order: [Tab; Self::ALL.len()]) -> Tab {
        Self::ALL[order
            .iter()
            .position(|t| *t == self)
            .unwrap_or(self.index())]
    }
    pub fn label(self) -> &'static str {
        [
            tr("Principal"),
            tr("Música"),
            tr("Sistema"),
            tr("Desempenho"),
            "Codex",
            tr("Tempo"),
            tr("Clima"),
        ][self.index()]
    }
    pub const fn index(self) -> usize {
        self as usize
    }
}

#[derive(Default)]
pub struct PanelTab {
    pub current: Tab,
    manual: bool,
    opened: bool,
}

impl PanelTab {
    pub fn open(&mut self, playing: bool) {
        self.manual = false;
        if self.opened {
            self.follow(playing, false);
        }
        self.opened = true;
    }

    pub fn select(&mut self, tab: Tab) {
        self.current = tab;
        self.manual = true;
    }

    pub fn follow(&mut self, playing: bool, busy: bool) {
        if !self.manual && !busy {
            self.current = if playing { Tab::Music } else { Tab::Home };
        }
    }
}

#[derive(Clone, Copy)]
pub struct Progress {
    pub position: Duration,
    pub duration: Duration,
    pub observed: Instant,
}

impl Progress {
    pub fn position(self, playing: bool, now: Instant) -> Duration {
        let advanced = if playing {
            now.saturating_duration_since(self.observed)
        } else {
            Duration::ZERO
        };
        self.position.saturating_add(advanced).min(self.duration)
    }
}

#[derive(Clone, Default)]
pub struct Music {
    pub session: u64,
    pub source: String,
    pub competing_source: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    pub previous: bool,
    pub toggle: bool,
    pub next: bool,
    pub seek: bool,
    pub cover: Option<Arc<Cover>>,
    pub progress: Option<Progress>,
}

impl Music {
    pub fn display_title(&self) -> &str {
        if self.title.trim().is_empty() {
            tr("Mídia do Windows")
        } else {
            &self.title
        }
    }

    pub fn same_track(&self, prior: &Self) -> bool {
        self.session == prior.session
            && self.title == prior.title
            && self.artist == prior.artist
            && self.album == prior.album
    }

    pub fn announces(&self, prior: &Self) -> bool {
        self.playing && !self.title.is_empty() && (!prior.playing || !self.same_track(prior))
    }
}

pub struct Cover {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Volume {
    pub level: f32,
    pub muted: bool,
    pub available: bool,
}

// Cubic Hermite with a bounded incoming tangent and zero speed on arrival.
#[derive(Clone, Copy)]
pub struct Glide {
    pub from: f32,
    pub target: f32,
    tangent: f32,
    elapsed: f32,
    duration: f32,
}

impl Glide {
    pub fn at(value: f32) -> Self {
        Self {
            from: value,
            target: value,
            tangent: 0.,
            elapsed: 1.,
            duration: 1.,
        }
    }

    pub fn progress(self) -> f32 {
        let t = self.elapsed / self.duration;
        t * t * (3. - 2. * t) + self.tangent * t * (1. - t).powi(2)
    }

    pub fn value(self) -> f32 {
        if self.elapsed >= self.duration {
            self.target
        } else {
            self.from + (self.target - self.from) * self.progress()
        }
    }

    pub fn speed(self) -> f32 {
        let t = self.elapsed / self.duration;
        let rate = (1. - t) * (6. * t + self.tangent * (1. - 3. * t));
        (self.target - self.from) * rate / self.duration
    }

    pub fn redirect(&mut self, target: f32, duration: f32) {
        let from = self.value();
        let distance = target - from;
        let velocity = self.speed();
        // m in [0,3] keeps the derivative nonnegative. Discard inertia on reversal.
        let tangent = if distance != 0. {
            (velocity * duration / distance).clamp(0., 3.)
        } else {
            0.
        };
        *self = Self {
            from,
            target,
            tangent,
            elapsed: 0.,
            duration,
        };
    }

    pub fn follow(&mut self, target: f32, duration: f32, dt: f32) -> bool {
        if self.target != target {
            self.redirect(target, duration);
        }
        if self.from == self.target {
            return false;
        }
        self.advance(dt)
    }

    pub fn advance(&mut self, dt: f32) -> bool {
        self.elapsed = (self.elapsed + dt).min(self.duration);
        self.elapsed < self.duration
    }
}

#[derive(Clone, Copy)]
pub struct Liquid {
    motion: Glide,
    pub emphasis: Glide,
    pub press: Glide,
}

impl Liquid {
    pub fn at(level: f32) -> Self {
        Self {
            motion: Glide::at(level),
            emphasis: Glide::at(0.),
            press: Glide::at(0.),
        }
    }

    pub fn set_level(&mut self, level: f32) {
        self.motion = Glide::at(level);
    }

    pub fn level(self) -> f32 {
        self.motion.value()
    }

    pub fn interact(&mut self, active: bool, pressed: bool, dt: f32) -> bool {
        let zoom = self
            .emphasis
            .follow(f32::from(active), if active { 0.09 } else { 0.11 }, dt);
        self.press
            .follow(f32::from(pressed), if pressed { 0.065 } else { 0.10 }, dt)
            || zoom
    }

    pub fn advance(&mut self, target: f32, dt: f32) -> bool {
        self.motion.follow(target, 0.110, dt)
    }
}

#[cfg(test)]
#[test]
fn hover_resumes_without_affecting_drag_or_level() {
    let mut bar = Liquid::at(0.3);
    assert!(bar.interact(true, false, 0.045));
    let middle = bar.emphasis.value();
    assert!((middle - 0.5).abs() < 0.001);
    bar.set_level(0.94);
    assert!(bar.interact(false, true, 0.));
    assert_eq!(bar.emphasis.value(), middle);
    assert!(!bar.interact(false, true, 0.120));
    assert_eq!(
        (bar.level(), bar.press.value(), bar.emphasis.value()),
        (0.94, 1., 0.)
    );
}

#[cfg(test)]
#[test]
fn audio_is_monotonic_on_updates_and_exact_on_capture() {
    for start in [0., 1.] {
        for t in [0.30, 0.50, 0.70] {
            let mut bar = Liquid::at(start);
            assert!(!bar.advance(start, 0.));
            assert!(bar.advance(0.52, t * 0.110));
            let mid = bar.level();
            assert!(mid > start.min(0.52) && mid < start.max(0.52));
            bar.advance(start, 0.);
            assert_eq!(mid, bar.level());
            for _ in 0..7 {
                let x = bar.level();
                bar.advance(start, 1. / 60.);
                assert!((x.min(start)..=x.max(start)).contains(&bar.level()));
            }
            assert_eq!(bar.level(), start);
            assert!(!bar.advance(start, 0.));
            bar.advance(1. - start, 0.04);
            bar.set_level(0.17);
            assert!(!bar.advance(0.17, 0.01));
            assert_eq!(bar.level(), 0.17);
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Network {
    #[default]
    Unavailable,
    Disconnected,
    Wifi(bool),
    Ethernet(bool),
    Other(bool),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RadioStatus {
    #[default]
    Unknown,
    Off,
    Disabled,
    On,
    Connected,
}

impl RadioStatus {
    pub fn enabled(self) -> bool {
        matches!(self, Self::On | Self::Connected)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => tr("estado indisponível"),
            Self::Off => tr("desativado"),
            Self::Disabled => tr("bloqueado pelo Windows"),
            Self::On => tr("ativado"),
            Self::Connected => tr("conectado"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Connections {
    pub wifi: RadioStatus,
    pub bluetooth: RadioStatus,
}

impl Network {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unavailable => tr("Rede"),
            Self::Disconnected => tr("Sem rede"),
            Self::Wifi(true) => "Wi-Fi",
            Self::Wifi(false) => tr("Wi-Fi local"),
            Self::Ethernet(true) => "Ethernet",
            Self::Ethernet(false) => tr("Cabo local"),
            Self::Other(true) => tr("Conectado"),
            Self::Other(false) => tr("Rede local"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_expires_into_current_context() {
        let mut state = Visibility {
            notice: true,
            ..Default::default()
        };
        assert_eq!(state.view(), View::Notice);
        state.fullscreen = true;
        state.quiet = true;
        assert_eq!(state.view(), View::Hidden);
        state.toggle();
        state.notice = false;
        assert_eq!(state.view(), View::Panel);
        state.toggle();
        assert_eq!(state.view(), View::Hidden);
        state.fullscreen = false;
        assert_eq!(state.view(), View::Compact);
    }

    #[test]
    fn maximized_and_borderless_use_distinct_geometry() {
        let monitor = Bounds {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let work = Bounds {
            bottom: 1032,
            ..monitor
        };
        assert!(!fullscreen(work, monitor, work, true));
        assert!(!fullscreen(monitor, monitor, monitor, true));
        assert!(fullscreen(monitor, monitor, monitor, false));
        assert!(!fullscreen(
            Bounds {
                left: 1920,
                right: 3840,
                ..monitor
            },
            monitor,
            work,
            false
        ));
    }

    #[test]
    fn music_changes_announce_only_while_playing() {
        let start = Music {
            session: 1,
            title: "Faixa".into(),
            playing: true,
            ..Default::default()
        };
        assert!(start.announces(&Music::default()));
        assert!(!start.clone().announces(&start));
        let mut next = Music {
            title: "Faixa 2".into(),
            ..start.clone()
        };
        assert!(next.announces(&start));
        next.playing = false;
        assert!(!next.announces(&start));
        assert!(start.announces(&next));
    }
    #[test]
    fn default_tab_follows_playback_without_overriding_interaction() {
        let mut tabs = PanelTab::default();
        tabs.open(true);
        assert_eq!(tabs.current, Tab::Home);
        tabs.follow(true, true);
        assert_eq!(tabs.current, Tab::Home);
        tabs.follow(true, false);
        assert_eq!(tabs.current, Tab::Music);
        tabs.select(Tab::System);
        tabs.follow(true, false);
        assert_eq!(tabs.current, Tab::System);
        tabs.open(true);
        assert_eq!(tabs.current, Tab::Music);
        tabs.follow(false, false);
        assert_eq!(tabs.current, Tab::Home);
    }

    #[test]
    fn progress_moves_only_while_playing_and_stops_at_duration() {
        let observed = Instant::now();
        let progress = Progress {
            position: Duration::from_secs(4),
            duration: Duration::from_secs(10),
            observed,
        };
        let now = observed + Duration::from_secs(8);
        assert_eq!(progress.position(false, now).as_secs(), 4);
        assert_eq!(progress.position(true, now).as_secs(), 10);
    }
}
