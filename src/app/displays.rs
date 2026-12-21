//! Placement and routing for one interactive island and optional compact mirrors.
//! They all use the same snapshot. An alert lives only in the interactive window.
use super::*;

pub(super) const PROMOTE: u32 = WM_APP + 60;
const MIRROR: PCWSTR = w!("Obsidiana.Mirror");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Mode {
    #[default]
    Primary,
    Fixed(u64),
    Follow,
    All,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Destination {
    #[default]
    Smart,
    Island,
    Active,
    Primary,
}
impl Destination {
    pub(super) fn next(self) -> Self {
        match self {
            Self::Smart => Self::Island,
            Self::Island => Self::Active,
            Self::Active => Self::Primary,
            Self::Primary => Self::Smart,
        }
    }
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Smart => tr("Inteligente"),
            Self::Island => tr("Na Ilha"),
            Self::Active => tr("Janela ativa"),
            Self::Primary => tr("Tela principal"),
        }
    }
}
#[derive(Clone, Copy, Default)]
struct Screen {
    handle: HMONITOR,
    info: MONITORINFO,
    key: u64,
    dpi: u32,
}
impl Screen {
    fn center(self) -> i32 {
        let r = self.info.rcMonitor;
        r.left + (r.right - r.left) / 2
    }
    fn fit(self) -> f32 {
        let r = self.info.rcMonitor;
        render::fit_to_monitor(r.right - r.left, r.bottom - r.top, self.dpi)
    }
}

#[derive(Default)]
pub(super) struct Screens {
    entries: Vec<Screen>,
    mirrors: Vec<Mirror>,
    failed: Vec<usize>,
    current: usize,
    home: usize,
    notice: Option<usize>,
    occupied: Option<usize>,
}
impl Screens {
    fn fixed(&self, key: u64) -> Option<usize> {
        self.entries.iter().position(|e| e.key == key)
    }
    pub(super) fn next(&self, mode: Mode) -> Mode {
        let next = match mode {
            Mode::Primary => 0,
            Mode::Fixed(key) => self.fixed(key).map_or(self.entries.len(), |n| n + 1),
            Mode::Follow => return Mode::All,
            Mode::All => return Mode::Primary,
        };
        self.entries
            .get(next)
            .map_or(Mode::Follow, |s| Mode::Fixed(s.key))
    }
    pub(super) fn label(&self, mode: Mode) -> String {
        match mode {
            Mode::Primary => tr("Tela principal").into(),
            Mode::Follow => tr("Seguir janela ativa").into(),
            Mode::All => tr("Todas as telas").into(),
            Mode::Fixed(key) => self.fixed(key).map_or_else(
                || tr("Ausente · usando a principal").into(),
                |i| {
                    let r = self.entries[i].info.rcMonitor;
                    format!(
                        "{} {} · {}×{}",
                        tr("Tela fixa"),
                        i + 1,
                        r.right - r.left,
                        r.bottom - r.top
                    )
                },
            ),
        }
    }
    fn home_for(&self, mode: Mode, active: usize) -> usize {
        match mode {
            Mode::Primary => 0,
            Mode::Fixed(key) => self.fixed(key).unwrap_or(0),
            Mode::Follow => active,
            Mode::All => self.home,
        }
    }
    fn route(&self, dest: Destination, active: usize) -> usize {
        match dest {
            Destination::Primary => 0,
            Destination::Island => self.home,
            Destination::Active => active,
            Destination::Smart if self.occupied == Some(active) => {
                if self.home != active {
                    self.home
                } else {
                    (0..self.entries.len())
                        .find(|&i| i != active)
                        .unwrap_or(active)
                }
            }
            Destination::Smart => active,
        }
    }
    unsafe fn foreground(&self) -> usize {
        if self.entries.len() < 2 {
            return 0;
        }
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() || IsIconic(hwnd).as_bool() {
            return self.home;
        }
        let handle = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
        self.entries
            .iter()
            .position(|s| s.handle == handle)
            .unwrap_or(self.home)
    }
    // GetDpiForWindow is per-monitor aware. Query a hidden plain window only on topology changes.
    unsafe fn enumerate() -> Self {
        unsafe extern "system" fn visit(
            handle: HMONITOR,
            _: HDC,
            _: *mut RECT,
            ctx: LPARAM,
        ) -> BOOL {
            let list = &mut *(ctx.0 as *mut Vec<Screen>);
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if !GetMonitorInfoW(handle, &mut info.monitorInfo).as_bool() {
                return BOOL(1);
            }
            let r = info.monitorInfo.rcMonitor;
            if r.left >= r.right || r.top >= r.bottom || list.iter().any(|e| e.info.rcMonitor == r)
            {
                return BOOL(1);
            }
            let mut device = DISPLAY_DEVICEW {
                cb: size_of::<DISPLAY_DEVICEW>() as u32,
                ..Default::default()
            };
            let _ = EnumDisplayDevicesW(
                PCWSTR(info.szDevice.as_ptr()),
                0,
                &mut device,
                EDD_GET_DEVICE_INTERFACE_NAME,
            );
            let units = if device.DeviceID[0] != 0 {
                &device.DeviceID[..]
            } else {
                &info.szDevice[..]
            };
            let name = String::from_utf16_lossy(
                &units[..units.iter().position(|&c| c == 0).unwrap_or(units.len())],
            );
            let key = system::peripherals::device_key(&name);
            let dpi = match CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                None,
                WS_POPUP,
                r.left,
                r.top,
                1,
                1,
                None,
                None,
                None,
                None,
            ) {
                Ok(probe) => {
                    let d = GetDpiForWindow(probe);
                    let _ = DestroyWindow(probe);
                    d
                }
                Err(_) => GetDpiForSystem(),
            }
            .clamp(96, 768);
            list.push(Screen {
                handle,
                info: info.monitorInfo,
                key,
                dpi,
            });
            BOOL(1)
        }
        let mut entries = Vec::<Screen>::new();
        if !EnumDisplayMonitors(
            None,
            None,
            Some(visit),
            LPARAM(&mut entries as *mut _ as isize),
        )
        .as_bool()
            || entries.is_empty()
        {
            entries = vec![Screen {
                info: monitor(),
                dpi: GetDpiForSystem().clamp(96, 768),
                ..Default::default()
            }]
        }
        entries.sort_by_key(|e| {
            (
                e.info.dwFlags & MONITORINFOF_PRIMARY == 0,
                e.info.rcMonitor.left,
                e.info.rcMonitor.top,
            )
        });
        Self {
            entries,
            ..Default::default()
        }
    }
    pub(super) fn count(&self) -> usize {
        self.entries.len().max(1)
    }
    pub(super) fn mirrored(&self) -> bool {
        !self.mirrors.is_empty()
    }

    unsafe fn align(&mut self, owner: HWND, mode: Mode) {
        if mode != Mode::All || self.entries.len() < 2 {
            self.mirrors.clear();
            self.failed.clear();
            return;
        }
        self.mirrors.retain(|m| m.index != self.current);
        for (i, screen) in self.entries.iter().copied().enumerate() {
            if i != self.current
                && !self.failed.contains(&i)
                && !self.mirrors.iter().any(|m| m.index == i)
            {
                match Mirror::new(owner, i, screen) {
                    Ok(m) => self.mirrors.push(m),
                    Err(_) => self.failed.push(i),
                }
            }
        }
    }
}

unsafe extern "system" fn mirror_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE | WM_LBUTTONDOWN => {
            let owner = HWND(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut _);
            if !owner.is_invalid() {
                let _ = PostMessageW(Some(owner), PROMOTE, WPARAM(hwnd.0 as usize), LPARAM(0));
            }
            LRESULT(0)
        }
        WM_CLOSE => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
struct Mirror {
    hwnd: HWND,
    index: usize,
    renderer: Renderer,
    visible: bool,
    refreshed: Option<Instant>,
}
impl Drop for Mirror {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
impl Mirror {
    unsafe fn new(owner: HWND, index: usize, screen: Screen) -> Result<Self> {
        let instance = GetModuleHandleW(None)?;
        let renderer = Renderer::for_monitor(screen.dpi, screen.fit())?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(mirror_proc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: MIRROR,
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            WINDOW_STYLE,
            MIRROR,
            None,
            WS_POPUP,
            screen.center(),
            screen.info.rcMonitor.top,
            1,
            1,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, owner.0 as isize);
        Ok(Self {
            hwnd,
            index,
            renderer,
            visible: false,
            refreshed: None,
        })
    }
}

impl Screens {
    pub(super) unsafe fn paint(
        &mut self,
        frame: &Frame<'_>,
        prefs: extras::Preferences,
        music: &Music,
        badge: Option<crate::activity::Badge>,
        pinned: bool,
    ) {
        // A failed secondary surface must never block the primary window.
        self.mirrors.retain_mut(|m| {
            if !IsWindow(Some(m.hwnd)).as_bool() {
                self.failed.push(m.index);
                return false;
            }
            if self.occupied == Some(m.index) && !pinned {
                if m.visible {
                    let _ = set_visible(m.hwnd, false);
                    m.visible = false;
                }
                return true;
            }
            // A menu animation or notice countdown does not animate the other monitors.
            if m.visible
                && frame.view != View::Compact
                && m.refreshed.is_some_and(|t| {
                    frame.now.saturating_duration_since(t) < Duration::from_secs(1)
                })
            {
                return true;
            }
            let compact = Frame {
                view: View::Compact,
                size: if pinned {
                    frame.capsule.size()
                } else {
                    render::COMPACT
                },
                edge_notice: false,
                alert: None,
                reveal: 0.,
                submenu: None,
                tab_motion: None,
                prior_tab: None,
                pressed: None,
                hover: None,
                hint: false,
                music,
                badge,
                metrics_compact: pinned,
                ..*frame
            };
            let screen = self.entries[m.index];
            m.renderer
                .personalize(prefs.bars, prefs.accent, prefs.clock, prefs.order);
            if m.renderer
                .present(m.hwnd, screen.center(), screen.info.rcMonitor.top, &compact)
                .is_err()
                || (!m.visible && set_visible(m.hwnd, true).is_err())
            {
                self.failed.push(m.index);
                return false;
            }
            m.visible = true;
            m.refreshed = Some(frame.now);
            true
        });
    }
}

impl App {
    unsafe fn place(&mut self, index: usize) -> Result<bool> {
        let Some(&screen) = self.screens.entries.get(index) else {
            return Ok(false);
        };
        let fit = screen.fit();
        let resized = self.dpi != screen.dpi || self.fit != fit;
        let moved = self.monitor.rcMonitor != screen.info.rcMonitor || resized;
        if resized {
            self.renderer = Renderer::for_monitor(screen.dpi, fit)?;
            self.dpi = screen.dpi;
            self.fit = fit;
        }
        self.monitor = screen.info;
        if moved {
            self.tracking = false;
            self.edge_since = None;
        }
        self.screens.current = index;
        self.screens.align(self.hwnd, self.settings.display);
        Ok(moved)
    }

    pub(super) unsafe fn discover_screens(&mut self) -> Result<()> {
        let old_key = self.screens.entries.get(self.screens.home).map(|e| e.key);
        let mut screens = Screens::enumerate();
        screens.home = old_key.and_then(|k| screens.fixed(k)).unwrap_or_default();
        self.screens = screens;
        self.set_home(true)?;
        Ok(())
    }

    // Never move the active controls under a pending click or rename.
    pub(super) unsafe fn set_home(&mut self, force: bool) -> Result<bool> {
        if self.screens.entries.is_empty() {
            return Ok(false);
        }
        let active = self.screens.foreground();
        let before = self.screens.occupied;
        self.screens.occupied =
            foreground_fullscreen(self.screens.entries[active].info).then_some(active);
        let locked = self.editor.is_some()
            || self.dragging.is_some()
            || self.pressed.is_some()
            || self.submenu.is_some()
            || self.state.interaction
            || self.state.notice
            || self.animation.is_some()
            || self.screens.notice.is_some();
        if force || !locked {
            let home = self.screens.home_for(self.settings.display, active);
            self.screens.home = home;
            return Ok(
                self.place(home)? || self.screens.mirrored() && before != self.screens.occupied
            );
        }
        Ok(self.screens.mirrored() && before != self.screens.occupied)
    }

    pub(super) unsafe fn route_notice(&mut self, showing: bool) -> Result<()> {
        if self.screens.entries.len() < 2 || self.screens.notice.is_some() == showing {
            return Ok(());
        }
        if showing {
            let active = self.screens.foreground();
            self.screens.occupied =
                foreground_fullscreen(self.screens.entries[active].info).then_some(active);
            let to = self.screens.route(self.settings.destination, active);
            self.place(to)?;
            self.screens.notice = Some(to);
        } else {
            self.place(self.screens.home)?;
            self.screens.notice = None;
        }
        Ok(())
    }
    pub(super) fn home_screen(&self) -> MONITORINFO {
        self.screens
            .entries
            .get(self.screens.home)
            .map_or(self.monitor, |s| s.info)
    }
    pub(super) unsafe fn promote(&mut self, hwnd: HWND) -> Result<()> {
        let Some(m) = self
            .screens
            .mirrors
            .iter()
            .find(|m| m.hwnd == hwnd && m.visible)
        else {
            return Ok(());
        };
        if self.editor.is_some()
            || self.dragging.is_some()
            || self.submenu.is_some()
            || self.state.notice
            || self.pressed.is_some()
            || self.screens.notice.is_some()
        {
            return Ok(());
        }
        let mut point = POINT::default();
        if GetCursorPos(&mut point).is_err() || WindowFromPoint(point) != hwnd {
            return Ok(());
        }
        let index = m.index;
        self.screens.home = index;
        self.place(index)?;
        self.state.fullscreen = foreground_fullscreen(self.monitor);
        self.state.interaction = true;
        self.leave = None;
        self.reconcile(true)?;
        self.paint()?;
        self.track();
        Ok(())
    }
}

pub(super) unsafe fn verify() -> Result<()> {
    let hwnd = create_window()?;
    let result = (|| {
        let mut app = App::new(hwnd, false)?;
        app.visual_fixture = true;
        app.animate_controls = false;
        let foreground = GetForegroundWindow();
        let real = Screens::enumerate();
        if real.entries.is_empty() || real.entries[0].dpi < 96 {
            return Err(Error::new(E_FAIL, "Display enumeration failed"));
        }
        println!(
            "Windows enumerated {} display(s). Testing isolated windows on synthetic geometry.",
            real.entries.len()
        );
        let rect = |x, y, width, height| RECT {
            left: x,
            top: y,
            right: x + width,
            bottom: y + height,
        };
        for (key, area, dpi) in [
            (4, rect(0, 0, 1280, 720), 96),
            (5, rect(-1000, -140, 1000, 1400), 144),
        ] {
            app.screens.entries.push(Screen {
                key,
                dpi,
                info: MONITORINFO {
                    rcMonitor: area,
                    rcWork: area,
                    ..Default::default()
                },
                ..Default::default()
            });
        }
        app.settings.display = Mode::All;
        app.screens.home = 1;
        app.place(1)?;
        app.reconcile(false)?;
        let check = |hwnd: HWND, center: i32, top: i32, width: i32| -> Result<()> {
            let mut r = RECT::default();
            GetWindowRect(hwnd, &mut r)?;
            if !IsWindowVisible(hwnd).as_bool()
                || r.top != top
                || (r.left + r.right - center * 2).abs() > 1
                || (r.right - r.left - width).abs() > 1
            {
                return Err(Error::new(
                    E_FAIL,
                    format!(
                        "Unexpected test window bounds {r:?} (expected {center} {top} {width})"
                    ),
                ));
            }
            if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE.0 == 0
                || GetForegroundWindow() != foreground
            {
                return Err(Error::new(
                    E_FAIL,
                    "Focus changed during isolated multi-display test",
                ));
            }
            Ok(())
        };
        check(hwnd, -500, -140, 201)?;
        check(app.screens.mirrors[0].hwnd, 640, 0, 134)?;
        app.state.interaction = true;
        app.reconcile(false)?;
        check(hwnd, -500, -140, 750)?;
        app.settings.display = Mode::Follow;
        app.set_home(false)?;
        if app.screens.current != 1 {
            return Err(Error::new(E_FAIL, "Moved active controls"));
        }
        app.settings.display = Mode::All;
        app.state.interaction = false;
        app.settings.destination = Destination::Primary;
        app.start_alert(Alert::local(Local::Timer, "Test", "Test"));
        app.reconcile(false)?;
        check(hwnd, 640, 0, render::NOTICE.0 as i32)?;
        check(app.screens.mirrors[0].hwnd, -500, -140, 201)?;
        if app.screens.mirrors.len() != 1
            || app.screens.notice != Some(0)
            || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 == 0
        {
            return Err(Error::new(E_FAIL, "Duplicate or interactive notice"));
        }
        app.stop_notice();
        app.reconcile(false)?;
        check(hwnd, -500, -140, 201)?;
        let mirror = app.screens.mirrors[0].hwnd;
        DestroyWindow(mirror)?;
        app.paint()?;
        app.place(1)?;
        if app.screens.mirrored() {
            return Err(Error::new(
                E_FAIL,
                "Retried failed mirror before reconfiguration",
            ));
        }
        check(hwnd, -500, -140, 201)?;
        app.settings.display = Mode::Primary;
        app.set_home(true)?;
        app.paint()?;
        check(hwnd, 640, 0, 134)?;
        if IsWindow(Some(mirror)).as_bool() {
            return Err(Error::new(E_FAIL, "Leaked mirror"));
        }
        app.settings.display = Mode::Fixed(5);
        app.set_home(true)?;
        app.state.fullscreen = true;
        app.state.quiet = false;
        app.start_alert(Alert::local(Local::Timer, "Test", "Test"));
        app.reconcile(false)?;
        check(hwnd, 640, 0, render::NOTICE.0 as i32)?;
        app.stop_notice();
        app.reconcile(false)?;
        if app.shown
            || app.screens.notice.is_some()
            || app.screens.current != 1
            || app.center() != -500
        {
            return Err(Error::new(
                E_FAIL,
                "Edge reveal stayed on the alert display",
            ));
        }
        app.settings.display = Mode::All;
        app.set_home(true)?;
        app.screens.occupied = Some(1);
        app.paint()?;
        check(app.screens.mirrors[0].hwnd, 640, 0, 134)?;
        println!(
            "Failed mirror, hidden startup, single-display alert routing and edge recovery passed."
        );
        println!("Two Win32 HWNDs, focus, mixed scale, anchored bounds, protected controls, one alert, restore and teardown passed.");
        Ok(())
    })();
    let _ = DestroyWindow(hwnd);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Screens {
        let mut screens = Screens::default();
        for (key, x, y, w, h, dpi) in [
            (4, 0, 0, 1920, 1080, 96),
            (9, -1200, -300, 1200, 1920, 144),
            (17, 1920, 0, 3440, 1440, 192),
        ] {
            let rect = RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            };
            screens.entries.push(Screen {
                key,
                dpi,
                info: MONITORINFO {
                    rcMonitor: rect,
                    rcWork: rect,
                    ..Default::default()
                },
                ..Default::default()
            });
        }
        screens
    }
    #[test]
    fn display_order_fixed_reconnect_and_mixed_scale() {
        let mut s = sample();
        assert_eq!(s.entries[1].center(), -600);
        assert_eq!(s.entries[1].info.rcMonitor.top, -300);
        assert_eq!(s.entries[2].center(), 3640);
        assert!(s.entries.iter().all(|e| e.fit() > 0.0 && e.fit() <= 1.0));
        let saved = Mode::Fixed(9);
        assert_eq!(s.home_for(saved, 2), 1);
        let device = s.entries.remove(1);
        assert_eq!(s.home_for(saved, 1), 0);
        s.entries.push(device);
        assert_eq!(s.home_for(saved, 1), 2);
        assert_eq!(s.home_for(Mode::Follow, 1), 1);
        let mut mode = Mode::Primary;
        for expected in [
            Mode::Fixed(4),
            Mode::Fixed(17),
            Mode::Fixed(9),
            Mode::Follow,
            Mode::All,
            Mode::Primary,
        ] {
            mode = s.next(mode);
            assert_eq!(mode, expected);
        }
    }
    #[test]
    fn a_notification_has_only_one_destination_and_avoids_fullscreen() {
        let mut s = sample();
        s.home = 1;
        assert_eq!(s.route(Destination::Smart, 2), 2);
        s.occupied = Some(2);
        assert_eq!(s.route(Destination::Smart, 2), 1);
        assert_eq!(s.route(Destination::Primary, 2), 0);
        assert_eq!(s.route(Destination::Island, 2), 1);
        assert_eq!(s.route(Destination::Active, 2), 2);
        s.home = 2;
        assert_eq!(s.route(Destination::Smart, 2), 0);
        s.entries.truncate(1);
        s.home = 0;
        s.occupied = Some(0);
        assert_eq!(s.route(Destination::Smart, 0), 0);
    }
}
