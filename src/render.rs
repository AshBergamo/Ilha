use crate::i18n::tr;
use crate::{
    clock::{Date, Reading},
    model::{Action, Connections, Liquid, Music, RadioStatus, Tab, View, Volume},
    performance::Display,
    playback_bars::REST,
    tab_motion::{TabMotion, CENTERS},
};
use std::{
    cell::{OnceCell, RefCell},
    mem::ManuallyDrop,
    sync::Arc,
    time::{Duration, Instant},
};
use windows::{
    core::{w, IUnknown, Interface, Result},
    Win32::{
        Foundation::{HWND, POINT, SIZE},
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::*,
            Imaging::*,
        },
        System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
        UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        UI::WindowsAndMessaging::{
            SystemParametersInfoW, UpdateLayeredWindow, SPI_GETHIGHCONTRAST,
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, ULW_ALPHA,
        },
    },
};
use windows_numerics::{Matrix3x2, Vector2};
mod audio_icons;
mod calendar;
mod codex;
mod performance;
mod submenu;
mod symbols;
mod timers;
mod weather;
pub use timers::TimerPanel;

pub const CITY_BUTTON: D2D_RECT_F = rect(167., 122., 166., 36.);
pub fn city_button(empty: bool) -> D2D_RECT_F {
    if empty {
        CITY_BUTTON
    } else {
        SETTINGS_BUTTON
    }
}

pub const COMPACT: (f32, f32) = (134.0, 32.0);
pub const PANEL: (f32, f32) = (500.0, 182.0);
const HOME_PANEL: (f32, f32) = (PANEL.0, 174.0);
const SYSTEM_PANEL: (f32, f32) = (PANEL.0, 160.0);
pub const PERFORMANCE_PANEL: (f32, f32) = (PANEL.0, 203.0);
pub const PINNED: (f32, f32) = (456.0, 48.0);
pub const PIN_BUTTON: D2D_RECT_F = rect(395.0, 5.0, 86.0, 34.0);
pub const CHART_BUTTON: D2D_RECT_F = rect(16.0, 5.0, 91.0, 34.0);
pub const SETTINGS_BUTTON: D2D_RECT_F = rect(387.0, 5.0, 94.0, 34.0);
pub const NOTICE: (f32, f32) = (320.0, 58.0);
const PANEL_OPACITY: f32 = 0.75;
const COMPACT_OPACITY: f32 = 0.80;
const NOTICE_OPACITY: f32 = 0.82;
const TAB_BAR: D2D_RECT_F = rect(115.0, 6.0, 270.0, 32.0);
const CLOCK_BOX: D2D_RECT_F = rect(223.0, 29.0, 262.0, 74.0);
pub const CALENDAR_AREA: D2D_RECT_F = rect(223., 99., 262., 65.);
const DAY_WIDTH: f32 = 150.;
const NEIGHBOR_WIDTH: f32 = 50.;
const HOME_BARS: [D2D_RECT_F; 2] = [rect(20.0, 55.0, 177.0, 29.0), rect(20.0, 96.0, 177.0, 29.0)];
pub const BATTERIES: D2D_RECT_F = rect(18., 132., 181., 29.);
const SYSTEM_BARS: [D2D_RECT_F; 2] = [
    rect(15.0, 55.0, 145.0, 26.0),
    rect(15.0, 105.0, 145.0, 26.0),
];
const MEDIA_BAR: D2D_RECT_F = rect(451.5, 42.0, 25.0, 122.0);
const MEDIA_HIT: D2D_RECT_F = rect(446.0, 40.0, 36.0, 126.0);
pub const CARDS: [(Action, D2D_RECT_F); 6] = [
    (Action::Output, rect(178.0, 47.0, 112.0, 42.0)),
    (Action::Input, rect(178.0, 97.0, 112.0, 42.0)),
    (Action::Wifi, rect(299.0, 47.0, 113.0, 42.0)),
    (Action::Bluetooth, rect(299.0, 97.0, 113.0, 42.0)),
    (Action::Mixer, rect(421.0, 47.0, 67.0, 42.0)),
    (Action::Alerts, rect(421.0, 97.0, 67.0, 42.0)),
];
pub const TRANSPORT: [(Action, D2D_RECT_F); 3] = [
    (Action::Previous, rect(208.0, 127.0, 36.0, 36.0)),
    (Action::Toggle, rect(271.0, 125.0, 40.0, 40.0)),
    (Action::Next, rect(339.0, 127.0, 36.0, 36.0)),
];
const TIMELINE: D2D_RECT_F = rect(175.0, 97.0, 238.0, 5.0);
const MEDIA_COVER: D2D_RECT_F = rect(20.0, 42.0, 137.0, 127.0);
const SURFACE: u32 = 0x050505;
const EDGE: u32 = 0x68696c;
const TRACK: u32 = 0x2b2c30;
const RAIL: u32 = 0x505258;
const CONTROL: u32 = 0x1f1f1f;
const CONTROL_HOVER: u32 = 0x39393c;
const CONTROL_PRESS: u32 = 0x343437;
const TEXT: u32 = 0xf7f7f7;
const MUTED: u32 = 0xbfc0c4;
const BLUE: u32 = 0xb8dbfc;
const ACCENTS: [u32; 6] = [BLUE, 0xd8c7ff, 0xa9edcf, 0xffcca2, 0xffbfda, 0xe5e7ea];
const BAR_FILL: u32 = 0xfafaf9;
const DARK_INK: u32 = 0x101010;

pub fn tab_center(tab: Tab) -> (f32, f32) {
    (CENTERS[tab.index()], 22.0)
}

pub fn size(view: View, tab: Tab) -> (f32, f32) {
    match view {
        View::Hidden => (COMPACT.0, 12.0),
        View::Compact => COMPACT,
        View::Panel if tab == Tab::Home => HOME_PANEL,
        View::Panel if tab == Tab::System => SYSTEM_PANEL,
        View::Panel if tab == Tab::Performance => PERFORMANCE_PANEL,
        View::Panel => PANEL,
        View::Notice => NOTICE,
    }
}

pub fn within(box_: D2D_RECT_F, x: f32, y: f32) -> bool {
    (box_.left..box_.right).contains(&x) && (box_.top..box_.bottom).contains(&y)
}

fn within_circle(box_: D2D_RECT_F, x: f32, y: f32) -> bool {
    ((x - center(box_).0).powi(2) + (y - center(box_).1).powi(2))
        <= ((box_.right - box_.left) / 2.0).powi(2)
}

pub fn tab_bounds(slot: Tab) -> D2D_RECT_F {
    let (x, y) = tab_center(slot);
    rect(x - 19., y - 15., 38., 30.)
}
pub fn tab_hit(x: f32, y: f32) -> Option<Action> {
    Tab::ALL
        .into_iter()
        .find(|&tab| within(tab_bounds(tab), x, y))
        .map(Action::Select)
}

pub fn hit(tab: Tab, x: f32, y: f32) -> Option<Action> {
    if let Some(action) = tab_hit(x, y) {
        return Some(action);
    }
    if tab == Tab::Home && within(CALENDAR_AREA, x, y) {
        return Some(Action::Calendar);
    }
    if tab == Tab::Codex {
        return within(SETTINGS_BUTTON, x, y).then_some(Action::RefreshCodex);
    }
    if tab == Tab::Performance {
        return if within(CHART_BUTTON, x, y) {
            Some(Action::Charts)
        } else if within(PIN_BUTTON, x, y) {
            Some(Action::PinPerformance)
        } else if (45.0..146.0).contains(&y) && (20.0..480.0).contains(&x) {
            Some(Action::MetricInfo(if x < 175.0 {
                0
            } else if x < 325.0 {
                2
            } else {
                3
            }))
        } else if (146.0..180.0).contains(&y) && (20.0..480.0).contains(&x) {
            Some(Action::MetricInfo(if x < 250.0 { 1 } else { 4 }))
        } else {
            None
        };
    }
    if tab == Tab::Music {
        if within(MEDIA_HIT, x, y) {
            return Some(Action::MediaVolume);
        }
        if within(rect(TIMELINE.left, 91.0, 238.0, 16.0), x, y) {
            return Some(Action::Seek);
        }
        if within(rect(175.0, 42.0, 247.0, 47.0), x, y) {
            return Some(Action::TrackInfo(y >= 66.0));
        }
        return TRANSPORT
            .iter()
            .find(|(_, area)| within_circle(*area, x, y))
            .map(|(action, _)| *action);
    }
    if !matches!(tab, Tab::Home | Tab::System) {
        return None;
    }
    for action in [Action::Volume, Action::MicVolume] {
        let mute = if action == Action::Volume {
            Action::Mute
        } else {
            Action::MicMute
        };
        if within(volume_bounds(tab, mute), x, y) {
            return Some(mute);
        }
        let area = volume_bounds(tab, action);
        // Leave a few pixels beyond both ends for exact 0 and 100 at fractional DPI.
        if (area.left - 2.0..=area.right + 2.0).contains(&x) && (area.top..area.bottom).contains(&y)
        {
            return Some(action);
        }
    }
    if tab != Tab::System {
        return None;
    }
    if within(SETTINGS_BUTTON, x, y) {
        return Some(Action::Settings);
    }
    CARDS
        .iter()
        .find(|(_, area)| within(*area, x, y))
        .map(|(action, _)| *action)
}

pub fn volume_bounds(tab: Tab, action: Action) -> D2D_RECT_F {
    let bars = if tab == Tab::System {
        SYSTEM_BARS
    } else {
        HOME_BARS
    };
    if matches!(action, Action::MediaVolume | Action::MediaMute) {
        return MEDIA_BAR;
    }
    let mut area = bars[usize::from(matches!(action, Action::MicVolume | Action::MicMute))];
    let diameter = area.bottom - area.top;
    if matches!(action, Action::Mute | Action::MicMute) {
        area.right = area.left + diameter;
    } else {
        area.left += diameter + 6.0;
    }
    area
}

pub fn fit_to_monitor(width: i32, height: i32, dpi: u32) -> f32 {
    let scale = dpi as f32 / 96.0;
    (width as f32 / (HOME_PANEL.0 * scale))
        .min(height as f32 / (crate::submenu::MAX_HEIGHT * scale))
        .clamp(0.1, 1.0)
}

pub fn seek_fraction(x: f32) -> f32 {
    ((x - TIMELINE.left) / (TIMELINE.right - TIMELINE.left)).clamp(0.0, 1.0)
}

pub fn slider(tab: Tab, action: Action, x: f32, y: f32) -> f32 {
    let area = volume_bounds(tab, action);
    let (distance, span) = if action == Action::MediaVolume {
        (area.bottom - y, area.bottom - area.top)
    } else {
        (x - area.left, area.right - area.left)
    };
    // An endpoint rounded to a physical pixel can land just inside its track.
    if distance <= 0.5 {
        0.0
    } else if distance >= span - 0.5 {
        1.0
    } else {
        distance / span
    }
}

fn check_progress(now: Instant, start: Instant, motion: bool, expanded: bool) -> f32 {
    if !motion {
        return 1.;
    }
    let age = now.saturating_duration_since(start).as_secs_f32();
    if expanded {
        phase(age, 0.11, 0.385)
    } else {
        phase(age, 0., 0.32)
    }
}

fn reaction_pulse(now: Instant, start: Instant, motion: bool) -> f32 {
    if !motion {
        return 0.;
    }
    let elapsed = now.saturating_duration_since(start).as_secs_f32();
    let p = phase(elapsed, 0., 0.24);
    p * (1. - phase(elapsed, 0.24, 0.64))
}

pub struct Frame<'a> {
    pub weather: Option<&'a crate::weather::Watch>,
    pub timers: TimerPanel,
    pub view: View,
    pub edge_notice: bool,
    pub tab: Tab,
    pub size: (f32, f32),
    pub reveal: f32,
    pub tab_motion: Option<&'a TabMotion>,
    pub clock: Option<Reading>,
    pub now: Instant,
    pub prior_tab: Option<Tab>,
    pub clock_motion: Option<(Reading, Duration)>,
    pub batteries: &'a [crate::system::peripherals::Battery],
    pub track_motion: Option<(&'a Music, Duration)>,
    pub date_motion: Option<(Date, f32)>,
    pub page_reveal: f32,
    pub alert: Option<&'a crate::notifications::Showing>,
    pub alerts_active: bool,
    pub music: &'a Music,
    pub badge: Option<crate::activity::Badge>,
    pub badge_motion: bool,
    pub capsule: crate::app::extras::Capsule,
    pub codex: crate::app::codex_panel::Panel,
    pub compact_bars: Option<[f32; 9]>,
    pub volume: Volume,
    pub mic: Volume,
    pub mic_indicator: Option<crate::system::mic::Indicator>,
    pub media_volume: Volume,
    pub liquid: Option<[Liquid; 3]>,
    pub dragging: Option<Action>,
    pub media_width: f32,
    pub radio_failed: bool,
    pub output: &'a str,
    pub input: &'a str,
    pub connections: Connections,
    pub radio_motion: Option<(Connections, Duration)>,
    pub mute_motion: [Option<(f32, Duration)>; 3],
    pub hover: Option<Action>,
    pub hint: bool,
    pub pressed: Option<Action>,
    pub metrics: Option<&'a Display>,
    pub metrics_compact: bool,
    pub submenu: Option<(&'a crate::submenu::Menu, f32)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ControlState {
    Idle,
    Highlighted,
    Pressed,
}

impl Frame<'_> {
    fn window_alpha(&self) -> u8 {
        if self.edge_notice {
            let start = size(View::Hidden, self.tab).1;
            (255.0 * phase(self.size.1, start, COMPACT.1)).round() as u8
        } else {
            255
        }
    }

    fn liquid(&self, index: usize, volume: Volume) -> Liquid {
        if let Some(bars) = self.liquid {
            return bars[index];
        }
        let mut pose = Liquid::at(volume.level);
        if index == 2 {
            pose.emphasis = crate::model::Glide::at(self.media_width);
        } else if volume.available {
            pose.interact(
                self.dragging.or(self.hover) == Some([Action::Volume, Action::MicVolume][index]),
                self.pressed == Some([Action::Mute, Action::MicMute][index]),
                1.,
            );
        }
        pose
    }

    fn control_state(&self, action: Action, highlighted: bool) -> ControlState {
        if self.pressed == Some(action) {
            ControlState::Pressed
        } else if highlighted || self.hover == Some(action) {
            ControlState::Highlighted
        } else {
            ControlState::Idle
        }
    }
}

const fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

fn color(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 255) as f32 / 255.0,
        g: ((hex >> 8) & 255) as f32 / 255.0,
        b: (hex & 255) as f32 / 255.0,
        a,
    }
}

fn rounded(rect: D2D_RECT_F, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect,
        radiusX: radius,
        radiusY: radius,
    }
}

const fn center(box_: D2D_RECT_F) -> (f32, f32) {
    (
        (box_.left + box_.right) * 0.5,
        (box_.top + box_.bottom) * 0.5,
    )
}

// The top shoulders and lower corners share this shape with the pointer test.
unsafe fn notch(
    factory: &ID2D1Factory,
    x: f32,
    (width, height): (f32, f32),
) -> Result<ID2D1PathGeometry> {
    let shape = factory.CreatePathGeometry()?;
    let sink = shape.Open()?;
    let point = |u, v| Vector2::new(x + u, v);
    let compactness = ((width - COMPACT.0) / (PANEL.0 - COMPACT.0)).clamp(0.0, 1.0);
    let side = 11.0 * (1.0 - compactness);
    let bottom = (22.5 + 6.5 * compactness).min(height * 0.5);
    let shoulder = side * 0.65;
    let top_bend = (side * 1.4 + 4.0).min(height - bottom);
    let top_inset = 0.0;
    let top_corner_x = side * 0.8;
    let top_corner_y = top_bend * 0.28;
    let corner_x = bottom * 0.447_715_2;
    let corner_y = corner_x;
    let turn = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| {
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: point(a.0, a.1),
            point2: point(b.0, b.1),
            point3: point(c.0, c.1),
        })
    };
    sink.BeginFigure(point(top_inset, 0.0), D2D1_FIGURE_BEGIN_FILLED);
    sink.AddLine(point(width - top_inset, 0.0));
    turn(
        (width - top_corner_x, 0.0),
        (width - shoulder, top_corner_y),
        (width - side, top_bend),
    );
    sink.AddLine(point(width - side, height - bottom));
    turn(
        (width - side, height - corner_y),
        (width - side - corner_x, height),
        (width - side - bottom, height),
    );
    sink.AddLine(point(side + bottom, height));
    turn(
        (side + corner_x, height),
        (side, height - corner_y),
        (side, height - bottom),
    );
    sink.AddLine(point(side, top_bend));
    turn(
        (shoulder, top_corner_y),
        (top_corner_x, 0.0),
        (top_inset, 0.0),
    );
    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
    sink.Close()?;
    Ok(shape)
}

struct Dib {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    ptr: *mut u8,
    width: u32,
    height: u32,
}

impl Dib {
    unsafe fn new(width: u32, height: u32) -> Result<Self> {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return Err(windows::core::Error::from_thread());
        }
        let mut ptr = std::ptr::null_mut();
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut ptr, None, 0) {
            Ok(bitmap) => bitmap,
            Err(error) => {
                let _ = DeleteDC(dc);
                return Err(error);
            }
        };
        let old = SelectObject(dc, bitmap.into());
        Ok(Self {
            dc,
            bitmap,
            old,
            ptr: ptr.cast(),
            width,
            height,
        })
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

struct TextRun {
    value: String,
    font: IDWriteTextFormat,
    tabular: bool,
    width: f32,
    height: f32,
    layout: IDWriteTextLayout,
}

pub struct Renderer {
    bars_style: u8,
    accent: u32,
    clock_style: u8,
    order: [Tab; Tab::ALL.len()],
    layout: crate::navigation::Layout,
    bitmap: IWICBitmap,
    dib: Dib,
    // Only reuse a fully expanded app notice until its content changes.
    notice_base: Option<(Instant, u32, bool)>,
    target: ID2D1RenderTarget,
    ink: ID2D1SolidColorBrush,
    rim: ID2D1LinearGradientBrush,
    codex_blue: ID2D1LinearGradientBrush,
    quota_arcs: [Option<codex::QuotaArc>; 2],
    pub solid: bool,
    pub panel_opacity: f32,
    factory: ID2D1Factory,
    shape: Option<((f32, f32), ID2D1PathGeometry)>,
    audio_icons: audio_icons::AudioIcons,
    symbols: symbols::Symbols,
    title: IDWriteTextFormat,
    media_title: IDWriteTextFormat,
    small: IDWriteTextFormat,
    caption: IDWriteTextFormat,
    timer_step: IDWriteTextFormat,
    metric_value: IDWriteTextFormat,
    metric_fps: IDWriteTextFormat,
    metric_digits: IDWriteTypography,
    write: IDWriteFactory,
    text_runs: RefCell<Vec<TextRun>>,
    time_right: IDWriteTextFormat,
    artist: IDWriteTextFormat,
    detail: IDWriteTextFormat,
    card_label: IDWriteTextFormat,
    card_label_center: IDWriteTextFormat,
    calendar_faces: OnceCell<[IDWriteTextFormat; 4]>,
    flow: f32,
    scale: f32,
    cover: Option<(Arc<crate::model::Cover>, ID2D1BitmapBrush)>,
    menu_icons: self::submenu::Icons,
    previous_cover: Option<(Arc<crate::model::Cover>, ID2D1BitmapBrush)>,
}

thread_local! {
    static GEIST: RefCell<Option<IDWriteFontCollection1>> = const { RefCell::new(None) };
    static FIGTREE: RefCell<Option<IDWriteFontCollection1>> = const { RefCell::new(None) };
}

fn geist_collection() -> Result<IDWriteFontCollection1> {
    GEIST.with_borrow_mut(|slot| embedded_font(slot, include_bytes!("../assets/Geist.ttf")))
}

fn embedded_font(
    slot: &mut Option<IDWriteFontCollection1>,
    data: &'static [u8],
) -> Result<IDWriteFontCollection1> {
    if let Some(fonts) = slot.as_ref() {
        return Ok(fonts.clone());
    }
    unsafe {
        let write: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let base: IDWriteFactory = write.cast()?;
        let loader = write.CreateInMemoryFontFileLoader()?;
        base.RegisterFontFileLoader(&loader)?;
        let file = loader.CreateInMemoryFontFileReference(
            &base,
            data.as_ptr().cast(),
            data.len() as u32,
            None::<&IUnknown>,
        )?;
        let builder = write.CreateFontSetBuilder()?;
        builder.AddFontFile(&file)?;
        let fonts = write.CreateFontCollectionFromFontSet(&builder.CreateFontSet()?)?;
        *slot = Some(fonts.clone());
        Ok(fonts)
    }
}

fn calendar_faces(style: u8) -> Result<[IDWriteTextFormat; 4]> {
    let geist = geist_collection()?;
    let figtree = FIGTREE
        .with_borrow_mut(|slot| embedded_font(slot, include_bytes!("../assets/Figtree.ttf")))?;
    unsafe {
        let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let face = |name, collection: &IDWriteFontCollection1, size, weight| {
            let format = write.CreateTextFormat(
                name,
                collection,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                if crate::i18n::english() {
                    w!("en-US")
                } else {
                    w!("pt-BR")
                },
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            Ok::<_, windows::core::Error>(format)
        };
        Ok([
            match style {
                1 => face(w!("Geist"), &geist, 53., DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
                2 => face(w!("Geist"), &geist, 54., DWRITE_FONT_WEIGHT_LIGHT)?,
                _ => face(w!("Figtree"), &figtree, 56., DWRITE_FONT_WEIGHT_BOLD)?,
            },
            face(w!("Geist"), &geist, 18., DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
            face(w!("Geist"), &geist, 13., DWRITE_FONT_WEIGHT_MEDIUM)?,
            face(w!("Geist"), &geist, 11.5, DWRITE_FONT_WEIGHT_NORMAL)?,
        ])
    }
}

impl Renderer {
    pub fn new(dpi: u32) -> Result<Self> {
        Self::for_monitor(dpi, 1.0)
    }

    pub fn for_monitor(dpi: u32, fit: f32) -> Result<Self> {
        unsafe {
            let scale = dpi as f32 / 96.0 * fit;
            let width = (PANEL.0 * scale).ceil() as u32;
            let height = (crate::submenu::MAX_HEIGHT * scale).ceil() as u32;
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let bitmap = wic.CreateBitmap(
                width,
                height,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )?;
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let pixel_format = D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            };
            let target = factory.CreateWicBitmapRenderTarget(
                &bitmap,
                &D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                    pixelFormat: pixel_format,
                    dpiX: dpi as f32 * fit,
                    dpiY: dpi as f32 * fit,
                    ..Default::default()
                },
            )?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let gradient = |stops: &[(f32, u32, f32)]| {
                let stops: Vec<_> = stops
                    .iter()
                    .map(|&(position, tint, alpha)| D2D1_GRADIENT_STOP {
                        position,
                        color: color(tint, alpha),
                    })
                    .collect();
                let stops = target.CreateGradientStopCollection(
                    &stops,
                    D2D1_GAMMA_2_2,
                    D2D1_EXTEND_MODE_CLAMP,
                )?;
                target.CreateLinearGradientBrush(
                    &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default(),
                    None,
                    &stops,
                )
            };
            let rim = gradient(&[
                (0.0, 0xffffff, 0.13),
                (0.30, 0xffffff, 0.06),
                (1.0, 0xffffff, 0.10),
            ])?;
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let geist = geist_collection()?;
            let format = |size, weight| {
                let format = write.CreateTextFormat(
                    w!("Geist"),
                    &geist,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    if crate::i18n::english() {
                        w!("en-US")
                    } else {
                        w!("pt-BR")
                    },
                )?;
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                let trim = write.CreateEllipsisTrimmingSign(&format)?;
                format.SetTrimming(
                    &DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        ..Default::default()
                    },
                    &trim,
                )?;
                format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                Ok::<_, windows::core::Error>(format)
            };
            let time_right = format(11.5, DWRITE_FONT_WEIGHT_MEDIUM)?;
            time_right.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
            let caption = format(11.5, DWRITE_FONT_WEIGHT_MEDIUM)?;
            caption.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            let card_label_center = format(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
            card_label_center.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            let timer_step = format(21., DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
            timer_step.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            let metric_value = format(26.0, DWRITE_FONT_WEIGHT_BOLD)?;
            metric_value.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            let metric_fps = format(38.0, DWRITE_FONT_WEIGHT_BOLD)?;
            metric_fps.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            let metric_digits = write.CreateTypography()?;
            metric_digits.AddFontFeature(DWRITE_FONT_FEATURE {
                nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                parameter: 1,
            })?;
            Ok(Self {
                bitmap,
                dib: Dib::new(width, height)?,
                bars_style: 0,
                accent: BLUE,
                clock_style: 0,
                order: Tab::ALL,
                layout: crate::navigation::Layout::new(Tab::ALL, Default::default(), true),
                notice_base: None,
                ink: target.CreateSolidColorBrush(&color(0xffffff, 1.0), None)?,
                rim,
                codex_blue: gradient(&[
                    (0., 0x69c8ff, 1.),
                    (0.51, 0x1689ff, 1.),
                    (1., 0x284ce9, 1.),
                ])?,
                solid: high_contrast(),
                panel_opacity: PANEL_OPACITY,
                audio_icons: audio_icons::AudioIcons::new(&factory)?,
                symbols: symbols::Symbols::new(&factory)?,
                factory,
                shape: None,
                quota_arcs: Default::default(),
                title: format(14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
                media_title: format(20.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
                small: format(12.0, DWRITE_FONT_WEIGHT_NORMAL)?,
                caption,
                card_label_center,
                timer_step,
                metric_value,
                metric_fps,
                metric_digits,
                time_right,
                artist: format(15.0, DWRITE_FONT_WEIGHT_NORMAL)?,
                detail: format(11.0, DWRITE_FONT_WEIGHT_MEDIUM)?,
                card_label: format(12.5, DWRITE_FONT_WEIGHT_MEDIUM)?,
                write,
                text_runs: RefCell::default(),
                calendar_faces: OnceCell::new(),
                target,
                scale,
                cover: None,
                previous_cover: None,
                menu_icons: Default::default(),
                flow: 1.0,
            })
        }
    }

    pub fn refresh_material(&mut self) {
        self.solid = high_contrast();
    }

    pub fn personalize(&mut self, bars: u8, accent: u8, clock: u8, order: [Tab; Tab::ALL.len()]) {
        let color = ACCENTS.get(accent as usize).copied().unwrap_or(BLUE);
        if self.accent != color {
            self.accent = color;
            self.notice_base = None
        }
        if self.clock_style != clock {
            self.clock_style = clock;
            self.calendar_faces.take();
            self.text_runs.get_mut().clear()
        }
        self.order = order;
        self.layout = crate::navigation::Layout::new(order, Default::default(), true);
        self.bars_style = bars;
    }
    fn paint(&self, hex: u32, alpha: f32) -> &ID2D1SolidColorBrush {
        let hex = if hex == BLUE { self.accent } else { hex };
        unsafe {
            self.ink.SetColor(&color(hex, alpha * self.flow));
        }
        &self.ink
    }

    fn fill(&self, box_: D2D_RECT_F, radius: f32, hex: u32, a: f32) {
        unsafe {
            self.target
                .FillRoundedRectangle(&rounded(box_, radius), self.paint(hex, a));
        }
    }

    fn line(&self, a: (f32, f32), b: (f32, f32), hex: u32, opacity: f32, width: f32) {
        unsafe {
            self.target.DrawLine(
                Vector2::new(a.0, a.1),
                Vector2::new(b.0, b.1),
                self.paint(hex, opacity),
                width,
                None,
            );
        }
    }

    fn text(&self, value: &str, box_: D2D_RECT_F, font: &IDWriteTextFormat, hex: u32) {
        self.text_opacity(value, box_, font, hex, 1.0);
    }

    fn text_opacity(
        &self,
        value: &str,
        box_: D2D_RECT_F,
        font: &IDWriteTextFormat,
        hex: u32,
        opacity: f32,
    ) {
        self.cached_text(value, box_, font, hex, opacity, false);
    }

    fn cached_text(
        &self,
        value: &str,
        box_: D2D_RECT_F,
        font: &IDWriteTextFormat,
        hex: u32,
        opacity: f32,
        tabular: bool,
    ) {
        if opacity * self.flow <= 0.0 || value.is_empty() {
            return;
        }
        let width = box_.right - box_.left;
        let height = box_.bottom - box_.top;
        let mut runs = self.text_runs.borrow_mut();
        let draw = |layout: &IDWriteTextLayout| unsafe {
            self.target.DrawTextLayout(
                Vector2::new(box_.left, box_.top),
                layout,
                self.paint(hex, opacity),
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        };
        if let Some(run) = runs.iter().find(|r| {
            r.tabular == tabular
                && r.width == width
                && r.height == height
                && &r.font == font
                && r.value == value
        }) {
            draw(&run.layout);
            return;
        }
        let utf16: Vec<u16> = value.encode_utf16().collect();
        unsafe {
            if let Ok(layout) = self.write.CreateTextLayout(&utf16, font, width, height) {
                if tabular {
                    let _ = layout.SetTypography(
                        &self.metric_digits,
                        DWRITE_TEXT_RANGE {
                            startPosition: 0,
                            length: utf16.len() as u32,
                        },
                    );
                }
                draw(&layout);
                // Bound memory during minute changes, scrolling and rapidly changing audio.
                if value.len() <= 64 {
                    if runs.len() >= 64 {
                        runs.clear();
                    }
                    runs.push(TextRun {
                        value: value.into(),
                        font: font.clone(),
                        tabular,
                        width,
                        height,
                        layout,
                    });
                }
            } else {
                self.target.DrawText(
                    &utf16,
                    font,
                    &box_,
                    self.paint(hex, opacity),
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
    }

    fn dot(&self, x: f32, y: f32, radius: f32, hex: u32, opacity: f32) {
        unsafe {
            self.target.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2::new(x, y),
                    radiusX: radius,
                    radiusY: radius,
                },
                self.paint(hex, opacity),
            );
        }
    }

    fn button(&self, area: D2D_RECT_F, state: ControlState) {
        let fill = match state {
            ControlState::Idle => CONTROL,
            ControlState::Highlighted => CONTROL_HOVER,
            ControlState::Pressed => CONTROL_PRESS,
        };
        self.fill(area, (area.bottom - area.top) * 0.5, fill, 1.0);
    }

    fn cover(&self, box_: D2D_RECT_F, radius: f32, zoom: f32, previous: bool, session: bool) {
        let cover = if previous {
            &self.previous_cover
        } else {
            &self.cover
        };
        if let Some((picture, brush)) = cover {
            let width = box_.right - box_.left;
            let height = box_.bottom - box_.top;
            let scale =
                (width / picture.width as f32).max(height / picture.height as f32) * zoom.max(1.0);
            let mut transform = Matrix3x2::scale(scale, scale);
            transform.M31 = box_.left + (width - picture.width as f32 * scale) * 0.5;
            transform.M32 = box_.top + (height - picture.height as f32 * scale) * 0.5;
            unsafe {
                brush.SetTransform(&transform);
                brush.SetOpacity(self.flow);
                self.target
                    .FillRoundedRectangle(&rounded(box_, radius), brush);
            }
        } else {
            // The placeholder follows the same moving cover rectangle as real art.
            let (x, y) = center(box_);
            let r = (box_.right - box_.left).min(box_.bottom - box_.top) * 0.45;
            self.dot(x, y, r, TRACK, 1.);
            let k = phase(r, 12., 40.);
            if k > 0. {
                self.dot(x, y, r - 2., CONTROL, k);
                for f in [0.55, 0.68, 0.81, 0.94] {
                    self.ring((x, y), r * f, 1., TEXT, 0.11 * k);
                }
                for start in [-1.15, 1.99] {
                    self.arc((x, y), r * 0.81, start, start + 0.42, TEXT, 0.4 * k);
                    self.arc((x, y), r * 0.68, start, start + 0.42, TEXT, 0.24 * k);
                }
            }
            self.dot(x, y, r * 0.35, if session { BLUE } else { MUTED }, 1.);
            self.dot(x, y, r * 0.085, DARK_INK, 1.);
        }
    }

    fn transport(
        &self,
        action: Action,
        (x, y): (f32, f32),
        playing: bool,
        enabled: bool,
    ) -> Result<()> {
        let ink = if !enabled {
            0x747e83
        } else if action == Action::Toggle {
            DARK_INK
        } else {
            TEXT
        };
        if action == Action::Toggle && playing {
            self.fill(rect(x - 5.0, y - 6.5, 3.5, 13.0), 1.3, ink, 1.0);
            self.fill(rect(x + 1.5, y - 6.5, 3.5, 13.0), 1.3, ink, 1.0);
        } else {
            let sign = if action == Action::Previous {
                -1.0
            } else {
                1.0
            };
            let (back, tip, h) = if action == Action::Toggle {
                (-4.5, 7.5, 7.0)
            } else {
                (-5.5, 4.5, 6.0)
            };
            unsafe {
                let triangle = self.factory.CreatePathGeometry()?;
                let sink = triangle.Open()?;
                sink.BeginFigure(
                    Vector2::new(x + sign * back, y - h),
                    D2D1_FIGURE_BEGIN_FILLED,
                );
                sink.AddLine(Vector2::new(x + sign * tip, y));
                sink.AddLine(Vector2::new(x + sign * back, y + h));
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                self.target
                    .FillGeometry(&triangle, self.paint(ink, 1.0), None);
            }
            if action != Action::Toggle {
                self.line(
                    (x + 6.0 * sign, y - 6.0),
                    (x + 6.0 * sign, y + 6.0),
                    ink,
                    1.0,
                    2.0,
                );
            }
        }
        Ok(())
    }

    fn playback_mark(&self, x: f32, y: f32, heights: [f32; 9]) {
        self.audio_mark(x, y, self.bars_style, heights);
    }

    fn audio_mark(&self, x: f32, y: f32, style: u8, heights: [f32; 9]) {
        if style == 2 {
            let mut prior = None;
            for (i, h) in heights.iter().enumerate() {
                let p = (
                    x + (i as f32 - 4.) * 5.,
                    y + if i % 2 == 0 { -1. } else { 1. } * h * 0.42,
                );
                if let Some(a) = prior {
                    self.line(a, p, BAR_FILL, 1., 1.8)
                }
                self.dot(p.0, p.1, 1., BAR_FILL, 1.);
                prior = Some(p);
            }
            return;
        }
        for (i, h) in heights.into_iter().enumerate() {
            if style == 1 {
                let n = (h / 4.).round().clamp(1., 5.) as usize;
                for j in 0..n {
                    self.dot(
                        x + (i as f32 - 4.) * 5.,
                        y + (j as f32 - (n - 1) as f32 * 0.5) * 4.,
                        1.38,
                        BAR_FILL,
                        1.,
                    )
                }
                continue;
            }
            self.fill(
                rect(x + (i as f32 - 4.0) * 5.0 - 1.25, y - h * 0.5, 2.5, h),
                1.25,
                BAR_FILL,
                1.0,
            );
        }
    }

    fn sliders_icon(&self, x: f32, y: f32, ink: u32) {
        for (offset, position) in [(-5.0, 3.0), (0.0, -3.0), (5.0, 2.0)] {
            self.line((x - 7.0, y + offset), (x + 7.0, y + offset), ink, 1.0, 1.6);
            self.dot(x + position, y + offset, 2.1, ink, 1.0);
        }
    }

    fn bell_icon(&self, x: f32, y: f32, ink: u32) {
        self.bell(x, y, ink, false);
    }

    fn ring(&self, (x, y): (f32, f32), radius: f32, stroke: f32, ink: u32, alpha: f32) {
        unsafe {
            self.target.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2::new(x, y),
                    radiusX: radius,
                    radiusY: radius,
                },
                self.paint(ink, alpha),
                stroke,
                None,
            );
        }
    }

    fn arc(&self, (x, y): (f32, f32), r: f32, start: f32, end: f32, ink: u32, opacity: f32) {
        let point = |i: u32| {
            let a = start + (end - start) * i as f32 / 8.0;
            (x + a.cos() * r, y + a.sin() * r)
        };
        for i in 0..8 {
            self.line(point(i), point(i + 1), ink, opacity, 1.75);
        }
    }

    // Fade overlapping parts as a single silhouette.
    fn begin_group(&mut self, opacity: f32) {
        if opacity < 1. {
            unsafe {
                self.target.PushLayer(
                    &D2D1_LAYER_PARAMETERS {
                        contentBounds: rect(0., 0., PANEL.0, PERFORMANCE_PANEL.1),
                        maskTransform: Matrix3x2::identity(),
                        opacity,
                        ..Default::default()
                    },
                    None,
                );
            }
        }
        self.flow = 1.;
    }
    fn end_group(&self, opacity: f32) {
        if opacity < 1. {
            unsafe { self.target.PopLayer() }
        }
    }
    fn tab_icon(&self, tab: Tab, x: f32, y: f32, ink: u32) {
        match tab {
            Tab::Home => self.home_icon(x, y, ink),
            Tab::Music => self.note(x, y, ink),
            Tab::System => self.switches(x, y, ink),
            Tab::Performance => self.gauge_icon(x, y, ink),
            Tab::Codex => self.codex_icon(x, y, ink),
            Tab::Timers => self.timer_icon(x, y, ink),
            Tab::Weather => self.weather_icon(x, y, ink),
        }
    }

    pub fn set_layout(&mut self, layout: crate::navigation::Layout) {
        self.layout = layout;
    }

    fn tabs(&self, frame: &Frame<'_>) {
        let offset = self.layout.offset();
        let mut bar = TAB_BAR;
        bar.left += offset;
        bar.right -= offset;
        self.fill(bar, 16.0, SURFACE, 0.90);
        let [left, right] = frame
            .tab_motion
            .copied()
            .unwrap_or_else(|| TabMotion::new(frame.tab.slot(self.layout.order)))
            .edges();
        let pill = rect(left + offset, 9., right - left, 26.);
        self.fill(pill, 13.0, tint_between(CONTROL, self.accent, 0.18), 1.0);
        unsafe {
            self.target.DrawRoundedRectangle(
                &rounded(pill, 13.0),
                self.paint(BLUE, 0.20),
                0.8,
                None,
            );
        }
        for &tab in self.layout.tabs() {
            let (x, y) = tab_center(tab.slot(self.layout.order));
            let x = x + offset;
            let hover = frame.hover == Some(Action::Select(tab));
            let ink = if tab == frame.tab || hover {
                TEXT
            } else {
                MUTED
            };
            self.tab_icon(tab, x, y, ink);
        }
        let label = match frame.hover {
            Some(Action::Select(tab)) if frame.hint => Some(tab),
            _ if frame.tab == Tab::Performance => None,
            _ if matches!(
                frame.dragging.or(frame.hover),
                Some(Action::Volume | Action::Mute | Action::MicVolume | Action::MicMute)
            ) =>
            {
                None
            }
            _ => Some(frame.tab),
        };
        if frame.tab == Tab::Home
            && frame.hover == Some(Action::Batteries)
            && frame.dragging.is_none()
        {
            self.text(
                tr("Baterias"),
                rect(8., 10., 104., 24.),
                &self.caption,
                self.accent,
            );
        } else if let Some(tab) = label {
            self.text(tab.label(), rect(8., 10., 104., 24.), &self.caption, TEXT);
        }
    }

    fn page_header(&mut self, frame: &Frame<'_>, show: f32) {
        self.tabs(frame);
        self.flow = show;
        match frame.tab {
            Tab::Home => self.home_weather(frame),
            Tab::System => self.settings_button(frame),
            Tab::Codex => self.codex_header(frame),
            Tab::Performance => self.performance_header(frame),
            Tab::Timers if !frame.timers.timer.active() && frame.timers.finished => {
                self.text(tr("Tempo esgotado"), SETTINGS_BUTTON, &self.caption, BLUE)
            }
            Tab::Weather if frame.weather.is_some() => self.city_choice(frame),
            Tab::Music
                if frame.music.session != 0
                    && (frame.media_width > 0.15
                        || frame.dragging.or(frame.hover) == Some(Action::MediaVolume)) =>
            {
                let label = volume_label(tr("Mídia"), frame.media_volume);
                self.text(&label, rect(388.0, 10.0, 107.0, 24.0), &self.caption, TEXT);
            }
            _ => {}
        }
    }

    fn text_width(&self, value: &str, font: &IDWriteTextFormat) -> f32 {
        let wide: Vec<_> = value.encode_utf16().collect();
        unsafe {
            let mut metrics = DWRITE_TEXT_METRICS::default();
            self.write
                .CreateTextLayout(&wide, font, 8192.0, 40.0)
                .and_then(|layout| layout.GetMetrics(&mut metrics))
                .map_or(8192.0, |_| metrics.width)
        }
    }

    fn wrapped_name(&self, name: &str, area: D2D_RECT_F) {
        let wide: Vec<_> = name.encode_utf16().collect();
        unsafe {
            if let Ok(layout) = self.write.CreateTextLayout(
                &wide,
                &self.caption,
                area.right - area.left,
                area.bottom - area.top,
            ) {
                let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
                self.target.DrawTextLayout(
                    Vector2::new(area.left, area.top),
                    &layout,
                    self.paint(TEXT, 1.0),
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                );
            }
        }
    }

    fn music_panel(&mut self, frame: &Frame<'_>, show: f32) -> Result<()> {
        let music = frame.music;
        self.flow = phase(show, 0.08, 0.79);
        if music.session == 0 {
            self.text(
                tr("Nenhuma mídia em reprodução"),
                rect(175., 78., 311., 30.),
                &self.media_title,
                TEXT,
            );
            self.text(
                tr("Reproduza uma música ou vídeo para começar."),
                rect(175., 110., 311., 21.),
                &self.small,
                MUTED,
            );
            return Ok(());
        }
        let title = music.display_title();
        let start = self.flow;
        let track = frame
            .track_motion
            .filter(|(previous, _)| !music.same_track(previous));
        let age = track.map_or(0.21, |(_, elapsed)| elapsed.as_secs_f32());
        let title_enter = phase(age, 0.055, 0.145);
        let artist_enter = phase(age, 0.08, 0.17);
        if let Some((previous, _)) = track {
            let title_exit = phase(age, 0.0, 0.07);
            let artist_exit = phase(age, 0.025, 0.095);
            self.flow = start * (1.0 - title_exit);
            self.text(
                previous.display_title(),
                rect(175.0, 42.0 - 4.0 * title_exit, 247.0, 28.0),
                &self.media_title,
                TEXT,
            );
            self.flow = start * (1.0 - artist_exit);
            self.text(
                &previous.artist,
                rect(175.0, 66.0 - 4.0 * artist_exit, 247.0, 23.0),
                &self.artist,
                MUTED,
            );
        }
        self.flow = start * title_enter;
        self.text(
            title,
            rect(175.0, 42.0 + 4.0 * (1.0 - title_enter), 247.0, 28.0),
            &self.media_title,
            TEXT,
        );
        self.flow = start * artist_enter;
        let spotify = crate::media::is_spotify(&music.source);
        self.text(
            &music.artist,
            rect(
                175.0,
                66.0 + 4.0 * (1.0 - artist_enter),
                if spotify { 224.0 } else { 247.0 },
                23.0,
            ),
            &self.artist,
            MUTED,
        );
        if spotify {
            let (x, y) = (
                (189.0 + self.text_width(&music.artist, &self.artist)).min(412.0),
                77.5,
            );
            self.dot(x, y, 6.4, TEXT, 1.0);
            for (dy, span) in [(-1.4, 4.1), (0.8, 3.5), (2.8, 2.9)] {
                let points = [
                    (x - span, y + dy),
                    (x - 0.6, y + dy - 0.6),
                    (x + span, y + dy + 0.9),
                ];
                for pts in points.windows(2) {
                    self.line(pts[0], pts[1], SURFACE, 1.0, 0.9);
                }
            }
        }
        self.flow = phase(show, 0.16, 0.87);
        if let Some(progress) = music
            .progress
            .filter(|progress| !progress.duration.is_zero())
        {
            let current = progress.position(music.playing, frame.now);
            let fraction = (current.as_secs_f64() / progress.duration.as_secs_f64()) as f32;
            self.fill(TIMELINE, 2.5, RAIL, 1.0);
            if fraction > 0.0 {
                self.fill(rect(175.0, 97.0, 238.0 * fraction, 5.0), 2.5, BAR_FILL, 1.0);
            }
            if music.seek {
                let radius =
                    if frame.hover == Some(Action::Seek) || frame.dragging == Some(Action::Seek) {
                        4.5
                    } else {
                        3.4
                    };
                self.dot(TIMELINE.left + 238. * fraction, 99.5, radius, BAR_FILL, 1.);
            }
            self.cached_text(
                &elapsed_label(current),
                rect(175.0, 103.0, 86.0, 17.0),
                &self.small,
                MUTED,
                1.,
                true,
            );
            self.cached_text(
                &elapsed_label(progress.duration),
                rect(327.0, 103.0, 86.0, 17.0),
                &self.time_right,
                MUTED,
                1.,
                true,
            );
        }
        self.flow = phase(show, 0.23, 1.0);
        for ((action, mut area), enabled) in
            TRANSPORT
                .into_iter()
                .zip([music.previous, music.toggle, music.next])
        {
            let state = if enabled {
                frame.control_state(action, false)
            } else {
                ControlState::Idle
            };
            let (_, y) = center(area);
            if state == ControlState::Pressed {
                let shift = match action {
                    Action::Previous => -2.0,
                    Action::Next => 2.0,
                    _ => 0.0,
                };
                area.left += 1.0 + shift;
                area.right += shift - 1.0;
                area.top += 1.0;
                area.bottom -= 1.0;
            }
            if action == Action::Toggle && enabled {
                self.fill(
                    area,
                    20.0,
                    match state {
                        ControlState::Idle => BAR_FILL,
                        ControlState::Highlighted => tint_between(BAR_FILL, self.accent, 0.85),
                        ControlState::Pressed => 0xdad8d6,
                    },
                    1.0,
                );
            } else if state != ControlState::Idle || action == Action::Toggle {
                self.button(area, state);
            }
            if action == Action::Toggle {
                if let Some((previous, age)) = frame
                    .track_motion
                    .filter(|(prev, _)| prev.playing != music.playing)
                {
                    let start = self.flow;
                    let t = phase(age.as_secs_f32(), 0.0, 0.13);
                    self.flow = start * (1.0 - t);
                    self.transport(action, (center(area).0, y), previous.playing, enabled)?;
                    self.flow = start * t;
                    let x = center(area).0;
                    let scale = 0.90 + 0.10 * t;
                    let mut base = Matrix3x2::identity();
                    let mut transform = Matrix3x2::scale(scale, scale);
                    transform.M31 = x * (1.0 - scale);
                    transform.M32 = y * (1.0 - scale);
                    unsafe {
                        self.target.GetTransform(&mut base);
                        self.target.SetTransform(&(transform * base));
                    }
                    let result = self.transport(action, (x, y), music.playing, enabled);
                    unsafe {
                        self.target.SetTransform(&base);
                    }
                    self.flow = start;
                    result?;
                    continue;
                }
            }
            self.transport(action, (center(area).0, y), music.playing, enabled)?;
        }
        self.line((432., 52.), (432., 155.), EDGE, 0.5, 1.);
        let area = media_bar(frame.media_width);
        self.volume_bar(
            area,
            Action::MediaVolume,
            frame.media_volume,
            frame.liquid(2, frame.media_volume),
            phase(frame.media_width, 0.5, 0.92),
            frame.control_state(Action::MediaVolume, false),
            frame.mute_motion[2],
        )?;
        if let Some(Action::TrackInfo(artist)) = frame.hover.filter(|_| frame.hint) {
            let name = if artist { music.artist.as_str() } else { title };
            if self.text_width(
                name,
                if artist {
                    &self.artist
                } else {
                    &self.media_title
                },
            ) > if artist && spotify { 224.0 } else { 247.0 }
            {
                let area = rect(13.0, 41.0, 420.0, 50.0);
                self.fill(area, 10.0, CONTROL, 1.0);
                self.wrapped_name(name, rect(22.0, 42.0, 402.0, 48.0));
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn volume_bar(
        &self,
        area: D2D_RECT_F,
        action: Action,
        volume: Volume,
        liquid: Liquid,
        icon: f32,
        state: ControlState,
        mute_motion: Option<(f32, Duration)>,
    ) -> Result<()> {
        let vertical = action == Action::MediaVolume;
        let level = liquid.level();
        let mic = matches!(action, Action::MicVolume | Action::MicMute);
        let mute_button = matches!(action, Action::Mute | Action::MicMute);
        let mut area = area;
        if !vertical && !mute_button && volume.available {
            let grow = liquid.emphasis.value();
            area.top -= grow;
            area.bottom += grow;
        }
        let (x, y) = if vertical {
            (center(area).0, area.bottom - 16.0)
        } else {
            center(area)
        };
        let width = area.right - area.left;
        let height = area.bottom - area.top;
        let radius = width.min(height) * 0.5;
        let mute = if volume.available {
            mute_fraction(volume.muted, mute_motion)
        } else {
            0.
        };
        let tint = if volume.available {
            tint_between(RAIL, 0x62646a, liquid.emphasis.value())
        } else {
            TRACK
        };
        let glyph = |ink| {
            if icon <= 0.0 {
                return;
            }
            let mut base = Matrix3x2::identity();
            unsafe {
                self.target.GetTransform(&mut base);
                // Keep padding as the vertical media slider expands.
                let factor = if mute_button {
                    1. - 0.06 * liquid.press.value()
                } else {
                    (width / 26.0).min(0.86)
                };
                let mut smaller = Matrix3x2::scale(factor, factor);
                smaller.M31 = x * (1.0 - factor);
                smaller.M32 = y * (1.0 - factor);
                if icon < 1.0 {
                    self.target.PushLayer(
                        &D2D1_LAYER_PARAMETERS {
                            contentBounds: area,
                            maskTransform: Matrix3x2::identity(),
                            opacity: icon,
                            ..Default::default()
                        },
                        None,
                    );
                }
                self.target.SetTransform(&(smaller * base));
                if mic {
                    self.microphone(x, y, mute, ink);
                } else {
                    self.speaker_level(x, y, mute, ink, if volume.available { level } else { 0. });
                }
                self.target.SetTransform(&base);
                if icon < 1.0 {
                    self.target.PopLayer();
                }
            }
        };
        if mute_button {
            glyph(if !volume.available {
                MUTED
            } else if state == ControlState::Idle {
                tint_between(TEXT, self.accent, mute)
            } else {
                tint_between(self.accent, TEXT, mute)
            });
            return Ok(());
        }
        self.fill(area, radius, tint, 0.96);
        if volume.available && level < 1.0 {
            // Inset on the unfilled track so it remains legible on a white desktop.
            let inner = rect(area.left + 0.5, area.top + 0.5, width - 1., height - 1.);
            unsafe {
                self.target.DrawRoundedRectangle(
                    &rounded(inner, radius - 0.5),
                    self.paint(TEXT, 0.18),
                    1.,
                    None,
                );
            }
        }
        if !volume.available || level <= 0. {
            glyph(if volume.available { TEXT } else { MUTED });
            return Ok(());
        }
        let tint = tint_between(BAR_FILL, 0xaaa8a7, mute);
        if level >= 1. {
            self.fill(area, radius, tint, 1.);
            glyph(DARK_INK);
            return Ok(());
        }
        let progress = if vertical {
            rect(
                area.left,
                area.bottom - height * level,
                width,
                height * level,
            )
        } else {
            rect(area.left, area.top, width * level, height)
        };
        // A full-radius fill lies entirely inside the track unless the icon straddles its tip.
        let cross = vertical && icon > 0. && (y - 10.0..=y + 10.0).contains(&progress.top);
        let r = radius
            .min((progress.right - progress.left) * 0.5)
            .min((progress.bottom - progress.top) * 0.5);
        let ink = if vertical && progress.top <= y {
            DARK_INK
        } else {
            TEXT
        };
        if r == radius && !cross {
            self.fill(progress, r, tint, 1.);
            glyph(ink);
            return Ok(());
        }
        unsafe {
            let track = self
                .factory
                .CreateRoundedRectangleGeometry(&rounded(area, radius))?
                .into();
            let filled = self
                .factory
                .CreateRoundedRectangleGeometry(&rounded(progress, r))?
                .into();
            self.with_mask(area, &track, || {
                if cross {
                    glyph(TEXT);
                }
                self.target
                    .FillGeometry(&filled, self.paint(tint, 1.), None);
                if cross {
                    self.with_mask(area, &filled, || glyph(DARK_INK));
                } else {
                    glyph(ink);
                }
            });
        }
        Ok(())
    }

    fn with_mask(&self, bounds: D2D_RECT_F, mask: &ID2D1Geometry, paint: impl FnOnce()) {
        let layer = D2D1_LAYER_PARAMETERS {
            contentBounds: bounds,
            geometricMask: ManuallyDrop::new(Some(mask.clone())),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            ..Default::default()
        };
        unsafe {
            self.target.PushLayer(&layer, None);
            paint();
            self.target.PopLayer();
        }
        drop(ManuallyDrop::into_inner(layer.geometricMask));
    }

    fn audio_bars(&mut self, frame: &Frame<'_>, show: f32) -> Result<()> {
        for (i, (action, mute, volume)) in [
            (Action::Volume, Action::Mute, frame.volume),
            (Action::MicVolume, Action::MicMute, frame.mic),
        ]
        .into_iter()
        .enumerate()
        {
            let state = frame.control_state(action, frame.dragging == Some(action));
            self.flow = phase(show, i as f32 * 0.1, 0.9);
            let mut area = volume_bounds(frame.tab, action);
            let shift = (1.0 - self.flow) * 5.0;
            let mut button = volume_bounds(frame.tab, mute);
            button.top += shift;
            button.bottom += shift;
            self.volume_bar(
                button,
                mute,
                volume,
                frame.liquid(i, volume),
                1.0,
                frame.control_state(mute, false),
                frame.mute_motion[i],
            )?;
            area.top += shift;
            area.bottom += shift;
            self.volume_bar(
                area,
                action,
                volume,
                frame.liquid(i, volume),
                0.0,
                state,
                frame.mute_motion[i],
            )?;
            if !volume.available && frame.tab == Tab::Home {
                self.text(
                    if i == 0 {
                        tr("Sem saída")
                    } else {
                        tr("Sem entrada")
                    },
                    area,
                    &self.card_label_center,
                    MUTED,
                );
            }
            if frame
                .dragging
                .or(frame.hover)
                .is_some_and(|a| a == action || a == mute)
            {
                let name = if i == 0 { tr("Saída") } else { "Mic" };
                self.text(
                    &volume_label(name, volume),
                    rect(5.0, 10.0, 107.0, 24.0),
                    &self.caption,
                    TEXT,
                );
            }
        }
        Ok(())
    }

    fn home_weather(&self, frame: &Frame<'_>) {
        if let Some(data) = frame.weather.and_then(|w| w.forecast()) {
            let state = frame.control_state(Action::Select(Tab::Weather), false);
            if state != ControlState::Idle {
                self.button(rect(399., 9., 70., 26.), state);
            }
            let bounds = if data.condition == crate::weather::Condition::Unknown {
                SETTINGS_BUTTON
            } else {
                self.sky(414., 22., 0.8, data.condition, TEXT, BLUE);
                rect(425., 5., 40., 34.)
            };
            self.cached_text(
                &data.temperature,
                bounds,
                &self.card_label_center,
                BLUE,
                1.,
                true,
            );
        }
    }

    fn peripheral_icon(&self, kind: crate::system::peripherals::Kind, x: f32, y: f32, ink: u32) {
        use crate::system::peripherals::Kind;
        let outline = |area, r| unsafe {
            self.target
                .DrawRoundedRectangle(&rounded(area, r), self.paint(ink, 1.), 1.45, None);
        };
        match kind {
            Kind::Mouse => {
                outline(rect(x - 5.8, y - 8., 11.6, 16.), 5.8);
                self.round_line((x, y - 4.6), (x, y - 1.5), ink, 1.65);
            }
            Kind::Keyboard => {
                outline(rect(x - 9.5, y - 6., 19., 12.), 2.6);
                for dx in [-6., -3., 0., 3., 6.] {
                    for dy in [-2.6, 0.1] {
                        self.dot(x + dx, y + dy, 0.78, ink, 1.);
                    }
                }
                self.round_line((x - 3.5, y + 3.), (x + 3.5, y + 3.), ink, 1.35);
            }
            Kind::Audio => self.device_icon(crate::submenu::DeviceIcon::Headphones, x, y, ink),
            Kind::Speaker => self.speaker_level(x, y, 0., ink, 0.7),
            Kind::Bluetooth => self.radio_icon(Action::Bluetooth, x, y, ink),
            Kind::Other => {
                outline(rect(x - 9., y - 5., 16., 10.), 2.4);
                self.round_line((x + 9.5, y - 1.5), (x + 9.5, y + 1.5), ink, 1.5);
                self.round_line((x - 5., y), (x + 2., y), ink, 1.5);
            }
        }
    }

    fn battery_ink(&self, percent: Option<u8>) -> u32 {
        match percent {
            Some(n) if n < crate::system::peripherals::LOW => 0xffba83,
            None => MUTED,
            _ => self.accent,
        }
    }

    fn home_batteries(&mut self, frame: &Frame<'_>, show: f32) {
        let levels = frame.batteries;
        if levels.is_empty() {
            return;
        }
        self.flow = phase(show, 0.14, 1.);
        let state = frame.control_state(Action::Batteries, false);
        if state != ControlState::Idle {
            self.button(BATTERIES, state);
        }
        let y = center(BATTERIES).1 + (1. - self.flow) * 4.;
        let many = levels.len() > 2;
        for (i, b) in levels.iter().take(2).enumerate() {
            let x = 34. + i as f32 * if many { 70. } else { 84. };
            let ink = self.battery_ink(b.percent);
            self.peripheral_icon(b.kind, x, y, ink);
            let label = b
                .percent
                .map_or_else(|| "—".to_owned(), |n| format!("{n}%"));
            self.cached_text(
                &label,
                rect(x + 14., y - 11., 42., 22.),
                &self.card_label_center,
                if b.percent.is_some() { TEXT } else { MUTED },
                1.,
                true,
            );
        }
        if many {
            let extra = if levels.len() > 101 {
                "99+".to_owned()
            } else {
                format!("+{}", levels.len() - 2)
            };
            self.cached_text(
                &extra,
                rect(159., y - 11., 35., 22.),
                &self.card_label_center,
                self.accent,
                1.,
                true,
            );
        } else {
            for d in [-3.3, 3.3] {
                self.round_line((185., y + d), (188.5, y), MUTED, 1.45);
            }
        }
        self.flow = show;
    }

    fn home_panel(&mut self, frame: &Frame<'_>, show: f32) -> Result<()> {
        self.audio_bars(frame, phase(show, 0.04, 0.92))?;
        self.flow = show;
        self.line((216., 60.), (216., 150.), EDGE, 0.55, 1.);
        self.home_batteries(frame, show);
        if let Some(clock) = frame.clock {
            self.flow = phase(show, 0.12, 1.0);
            let faces = self.calendar_faces.get().unwrap();
            self.date_strip(
                clock.date,
                frame.date_motion,
                frame.control_state(Action::Calendar, false),
                (1.0 - self.flow) * 5.0,
                faces,
            );
        }
        Ok(())
    }

    fn date_strip(
        &self,
        date: Date,
        motion: Option<(Date, f32)>,
        state: ControlState,
        shift: f32,
        faces: &[IDWriteTextFormat; 4],
    ) {
        let (cx, cy) = center(CALENDAR_AREA);
        let cy = cy + shift;
        let (accent, side) = match state {
            ControlState::Idle => (self.accent, MUTED),
            ControlState::Highlighted => (TEXT, tint_between(MUTED, self.accent, 0.85)),
            ControlState::Pressed => (self.accent, TEXT),
        };
        let (old, t) = motion.unwrap_or((date, 1.));
        let change_month = (date.month, date.year) != (old.month, old.year);
        let line = |x, y, width, height| rect(x - width * 0.5, y - height * 0.5, width, height);
        let entering = t >= 1. / 3.;
        let shown = if entering { date } else { old };
        let fade = if entering {
            1. - phase(t, 1. / 3., 1.)
        } else {
            phase(t, 0., 1. / 3.)
        };
        let alpha = 1. - 0.10 * fade;
        let dy = if !entering {
            0.
        } else if date < old {
            -1.5 * fade
        } else {
            1.5 * fade
        };
        self.text_opacity(
            &shown.day_label(),
            line(cx, cy - 11. + dy, DAY_WIDTH, 26.),
            &faces[1],
            TEXT,
            alpha,
        );
        let (month_y, month_alpha) = if change_month {
            (cy + dy, alpha)
        } else {
            (cy, 1.)
        };
        self.text_opacity(
            &shown.month_label(),
            line(cx, month_y + 12., DAY_WIDTH, 20.),
            &faces[2],
            accent,
            month_alpha,
        );
        for forward in [false, true] {
            let x = cx + if forward { 97. } else { -97. };
            let (day, label, year) = shown.neighbor(forward);
            let mid = if year.is_some() { cy } else { cy + 8. };
            self.text_opacity(
                day,
                line(x, mid - 15., NEIGHBOR_WIDTH, 17.),
                &faces[3],
                side,
                alpha,
            );
            self.text_opacity(
                &label,
                line(x, mid + 0.5, NEIGHBOR_WIDTH, 19.),
                &faces[2],
                side,
                alpha,
            );
            if let Some(year) = year {
                self.text_opacity(
                    &year.to_string(),
                    line(x, mid + 15., NEIGHBOR_WIDTH, 17.),
                    &faces[3],
                    side,
                    alpha,
                );
            }
        }
    }

    fn settings_button(&self, frame: &Frame<'_>) {
        let state = frame.control_state(Action::Settings, false);
        let (cx, y) = center(SETTINGS_BUTTON);
        let inset = f32::from(state == ControlState::Pressed);
        self.button(
            rect(cx - 47.0 + inset, y - 13.0, 94.0 - 2.0 * inset, 26.0),
            state,
        );
        self.gear(cx - 29., y);
        self.text(
            tr("Ajustes"),
            rect(cx - 18.0, y - 13.0, 58.0, 26.0),
            &self.card_label_center,
            TEXT,
        );
    }

    fn system_panel(&mut self, frame: &Frame<'_>, show: f32) -> Result<()> {
        self.audio_bars(frame, show)?;
        self.flow = show;
        self.line((169., 52.), (169., 134.), EDGE, 0.55, 1.);
        for (action, area) in CARDS {
            let (label, detail, active) = match action {
                Action::Output => (
                    tr("Saída"),
                    if frame.volume.available {
                        frame.output
                    } else {
                        ""
                    },
                    false,
                ),
                Action::Input => (
                    tr("Entrada"),
                    if frame.mic.available { frame.input } else { "" },
                    false,
                ),
                Action::Wifi => (
                    "Wi-Fi",
                    match frame.connections.wifi {
                        RadioStatus::On => tr("Sem conexão"),
                        RadioStatus::Off => tr("Desativado"),
                        RadioStatus::Disabled => tr("Bloqueado"),
                        RadioStatus::Connected => tr("Conectado"),
                        _ => tr("Indisponível"),
                    },
                    frame.connections.wifi.enabled(),
                ),
                Action::Bluetooth => (
                    "Bluetooth",
                    match frame.connections.bluetooth {
                        RadioStatus::On => tr("Ativado"),
                        RadioStatus::Connected => tr("Conectado"),
                        RadioStatus::Off => tr("Desativado"),
                        RadioStatus::Disabled => tr("Bloqueado"),
                        _ => tr("Indisponível"),
                    },
                    frame.connections.bluetooth.enabled(),
                ),
                Action::Alerts => (tr("Avisos"), "", frame.alerts_active),
                _ => ("Mixer", "", false),
            };
            self.flow = if area.top >= CARDS[1].1.top {
                phase(show, 0.13, 1.0)
            } else {
                phase(show, 0.0, 0.88)
            };
            let state = frame.control_state(action, false);
            let pressed = f32::from(state == ControlState::Pressed);
            let (base, on) = match state {
                ControlState::Idle => (TRACK, self.accent),
                ControlState::Highlighted => (RAIL, tint_between(self.accent, TEXT, 0.33)),
                ControlState::Pressed => (CONTROL_HOVER, tint_between(self.accent, DARK_INK, 0.14)),
            };
            let mut fraction = f32::from(active);
            if let Some((prior, age)) = frame.radio_motion {
                let prior_active = match action {
                    Action::Wifi => prior.wifi.enabled(),
                    Action::Bluetooth => prior.bluetooth.enabled(),
                    _ => active,
                };
                if prior_active != active {
                    let t = phase(age.as_secs_f32(), 0.0, 0.155);
                    fraction = f32::from(prior_active) * (1.0 - t) + fraction * t;
                }
            }
            let tint = tint_between(base, on, fraction);
            let ink = if fraction > 0.43 { DARK_INK } else { TEXT };
            let (cx, y) = center(area);
            if matches!(action, Action::Mixer | Action::Alerts) {
                let cy = y - 7.;
                self.dot(cx, cy, 12.5 - pressed, tint, 1.);
                if action == Action::Alerts {
                    self.bell(cx, cy, ink, active);
                } else {
                    for (dx, dy) in [(-5., 2.), (0., -3.), (5., 0.5)] {
                        let x = cx + dx;
                        self.round_line((x, cy - 6.), (x, cy + dy - 1.), TEXT, 1.4);
                        self.round_line((x, cy + dy + 1.), (x, cy + 6.), TEXT, 1.4);
                        self.fill(rect(x - 2., cy + dy - 1.3, 4., 2.6), 1., TEXT, 1.);
                    }
                }
                self.text(
                    label,
                    rect(area.left, y + 5., area.right - area.left, 16.),
                    &self.caption,
                    if active { BLUE } else { TEXT },
                );
                continue;
            }
            let x = area.left + 16.;
            if matches!(action, Action::Output | Action::Input) {
                if state != ControlState::Idle {
                    self.fill(area, 12., base, 0.5);
                }
                let available = if action == Action::Output {
                    frame.volume.available
                } else {
                    frame.mic.available
                };
                self.route_icon(action, x, y, if available { BLUE } else { MUTED });
                let arrow = area.right - 17.;
                let y = y - 7.;
                for side in [-1., 1.] {
                    self.round_line((arrow + side * 3., y - 1.5), (arrow, y + 1.5), MUTED, 1.35);
                }
            } else {
                self.dot(x, y, 14. - pressed, tint, 1.);
                self.radio_icon(action, x, y, ink);
            }
            let x = area.left
                + if matches!(action, Action::Wifi | Action::Bluetooth) {
                    36.
                } else {
                    33.
                };
            let width = area.right - x - 3.0;
            self.text(
                label,
                rect(x, y - 16.0, width, 17.0),
                &self.card_label,
                TEXT,
            );
            self.text(
                if detail.is_empty() {
                    tr("Indisponível")
                } else {
                    detail
                },
                rect(x, y + 2.0, width, 14.0),
                &self.detail,
                if active { BLUE } else { MUTED },
            );
        }
        self.flow = show;
        if frame.radio_failed {
            self.text(
                tr("Alteração indisponível · botão direito para ver opções"),
                rect(26.0, 141.0, 448.0, 15.0),
                &self.caption,
                TEXT,
            );
        } else if frame.hint {
            let label = match frame.hover {
                Some(Action::Output) => frame.output,
                Some(Action::Input) => frame.input,
                Some(Action::Wifi | Action::Bluetooth) => tr("Botão direito para ver opções"),
                _ => "",
            };
            if !label.is_empty() {
                if self.text_width(label, &self.caption) > 444.0 {
                    self.fill(rect(9.0, 2.0, 482.0, 40.0), 12.0, CONTROL, 1.0);
                    self.wrapped_name(label, rect(16.0, 2.0, 468.0, 40.0));
                } else {
                    self.text(label, rect(28.0, 140.0, 444.0, 16.0), &self.caption, TEXT);
                }
            }
        }
        Ok(())
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        self.shape.as_ref().is_some_and(|(_, shape)| unsafe {
            shape
                .FillContainsPoint(Vector2::new(x, y), None, 0.25)
                .is_ok_and(|inside| inside.as_bool())
        })
    }

    fn prepare_cover(
        target: &ID2D1RenderTarget,
        cached: &mut Option<(Arc<crate::model::Cover>, ID2D1BitmapBrush)>,
        next: Option<&Arc<crate::model::Cover>>,
    ) -> Result<()> {
        let Some(next) = next else {
            *cached = None;
            return Ok(());
        };
        if cached
            .as_ref()
            .is_some_and(|(last, _)| Arc::ptr_eq(last, next))
        {
            return Ok(());
        }
        unsafe {
            let bitmap = target.CreateBitmap(
                D2D_SIZE_U {
                    width: next.width,
                    height: next.height,
                },
                Some(next.pixels.as_ptr().cast()),
                next.width * 4,
                &D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                },
            )?;
            *cached = Some((next.clone(), target.CreateBitmapBrush(&bitmap, None, None)?));
        }
        Ok(())
    }

    pub fn draw(&mut self, frame: &Frame<'_>) -> Result<SIZE> {
        self.notice_base = None;
        let picture = frame
            .alert
            .map_or_else(|| frame.music.cover.as_ref(), |a| a.item.icon.as_ref());
        Self::prepare_cover(&self.target, &mut self.cover, picture)?;
        let previous = if frame.alert.is_some() {
            frame.music.cover.as_ref()
        } else {
            frame
                .track_motion
                .and_then(|(music, _)| music.cover.as_ref())
        };
        Self::prepare_cover(&self.target, &mut self.previous_cover, previous)?;
        let (width, height) = frame.size;
        if self
            .shape
            .as_ref()
            .is_none_or(|(size, _)| *size != frame.size)
        {
            self.shape = Some((frame.size, unsafe {
                notch(&self.factory, 0.0, frame.size)?
            }));
        }
        let (_, shape) = self.shape.as_ref().unwrap();
        let shape = shape.clone();
        let (panel_w, panel_h) = size(View::Panel, frame.tab);
        let compact_width = if frame.metrics_compact {
            frame.capsule.size().0
        } else {
            COMPACT.0
        };
        let shell = ((width - compact_width)
            / (if frame.view == View::Notice {
                NOTICE.0
            } else {
                PANEL.0
            } - compact_width))
            .clamp(0.0, 1.0);
        let alpha = if self.solid {
            1.0
        } else {
            let end = if frame.view == View::Notice {
                NOTICE_OPACITY
            } else {
                self.panel_opacity
            };
            COMPACT_OPACITY + (end - COMPACT_OPACITY) * shell
        };
        if frame.clock.is_some()
            && (frame.tab == Tab::Home || frame.prior_tab.is_some())
            && self.calendar_faces.get().is_none()
        {
            let _ = self.calendar_faces.set(calendar_faces(self.clock_style)?);
        }
        if frame.submenu.is_none() {
            self.menu_icons.clear();
        }
        let render_content = |this: &mut Self| -> Result<()> {
            if let Some((menu, progress)) = frame.submenu {
                this.composite_submenu(frame, menu, progress, shell, panel_w)
            } else {
                this.contents(frame, shell, panel_w)
            }
        };
        unsafe {
            self.target.BeginDraw();
            self.target.Clear(Some(&color(0, 0.0)));
            self.target
                .FillGeometry(&shape, self.paint(SURFACE, alpha), None);
            self.rim.SetStartPoint(Vector2::new(0.0, 0.0));
            self.rim.SetEndPoint(Vector2::new(0.0, height));
            self.target
                .DrawGeometry(&shape, self.paint(0, 0.20), 2.5, None);
            self.target.DrawGeometry(&shape, &self.rim, 1.0, None);
            // The stable compact marks and cover never touch the curved silhouette.
            let clipped = frame.view != View::Compact
                && (width != panel_w
                    || height < panel_h
                    || frame.reveal < 1.0
                    || frame.prior_tab.is_some()
                    || frame.submenu.is_some());
            if clipped {
                let mask: ID2D1Geometry = shape.clone().into();
                let layer = D2D1_LAYER_PARAMETERS {
                    contentBounds: rect(0.0, 0.0, width, height),
                    geometricMask: ManuallyDrop::new(Some(mask)),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(),
                    opacity: 1.0,
                    ..Default::default()
                };
                self.target.PushLayer(&layer, None);
                drop(ManuallyDrop::into_inner(layer.geometricMask));
            }
            let panel_result = render_content(self);
            if let Some(mic) = frame.mic_indicator {
                if frame.view == View::Compact
                    || (frame.view == View::Panel
                        && frame.reveal >= 1.
                        && frame.submenu.is_none()
                        && frame.tab == Tab::Home)
                {
                    self.flow = 1.;
                    let x = if frame.metrics_compact {
                        7.
                    } else if frame.view == View::Compact {
                        14.5
                    } else {
                        13.
                    };
                    if mic == crate::system::mic::Indicator::InUse {
                        self.dot(x, 7., 2.6, 0xffb469, 1.);
                    } else {
                        self.dot(x, 7., 3., 0xff8989, 1.);
                        self.line((x - 1.7, 8.7), (x + 1.7, 5.3), 0x231518, 1., 1.3);
                    }
                }
            }
            if clipped {
                self.target.PopLayer();
            }
            self.flow = 1.0;
            self.target.SetTransform(&Matrix3x2::identity());
            self.target.EndDraw(None, None)?;
            panel_result?;
        }
        Ok(SIZE {
            cx: (width * self.scale).ceil() as i32,
            cy: (height * self.scale).ceil() as i32,
        })
    }

    fn clock_text(
        &self,
        reading: Reading,
        previous: Option<(Reading, Duration)>,
        area: D2D_RECT_F,
        font: &IDWriteTextFormat,
        digit_width: f32,
    ) {
        let now = format!("{:02}:{:02}", reading.hour, reading.minute);
        let (cx, _) = center(area);
        let left = cx - 2.23 * digit_width;
        let old = previous.map(|(prior, age)| {
            (
                format!("{:02}:{:02}", prior.hour, prior.minute),
                age,
                (u32::from(prior.hour) * 60 + u32::from(prior.minute) + 1) % 1440
                    == u32::from(reading.hour) * 60 + u32::from(reading.minute),
            )
        });
        let mut edge = left;
        for (i, value) in now.bytes().enumerate() {
            let width = if i == 2 {
                digit_width * 0.46
            } else {
                digit_width
            };
            let glyph = rect(edge, area.top, width, area.bottom - area.top);
            let ch = [value];
            let text = std::str::from_utf8(&ch).unwrap();
            if let Some((prior, age, adjacent)) = old
                .as_ref()
                .filter(|(prior, ..)| prior.as_bytes()[i] != value)
            {
                let t = phase(age.as_secs_f32(), 0.0, if *adjacent { 0.16 } else { 0.12 });
                let old_digit = [prior.as_bytes()[i]];
                let shift = if *adjacent { 4.0 } else { 0.0 };
                let glyph_at = |dy| D2D_RECT_F {
                    top: glyph.top + dy,
                    bottom: glyph.bottom + dy,
                    ..glyph
                };
                self.text_opacity(
                    std::str::from_utf8(&old_digit).unwrap(),
                    glyph_at(-shift * t),
                    font,
                    TEXT,
                    1.0 - t,
                );
                self.text_opacity(text, glyph_at(shift * (1.0 - t)), font, TEXT, t);
            } else {
                self.text(text, glyph, font, TEXT);
            }
            edge += width;
        }
    }

    fn countdown(&self, width: f32, fraction: f32) {
        let anchor = ((width * self.scale).ceil() * 0.5).floor() / self.scale;
        let left = anchor - ((NOTICE.0 * 0.5 - 77.0) * self.scale).round() / self.scale;
        let span = NOTICE.0 - 77.0 - 51.0;
        self.fill(rect(left, 46.0, span, 2.0), 1.0, TEXT, 0.17);
        let remaining = span * fraction;
        if remaining > 0.0 {
            self.fill(
                // Fade the final cap in place instead of changing its radius at fractional DPI.
                rect(left, 46.0, remaining.max(2.0), 2.0),
                1.0,
                TEXT,
                0.90 * (remaining * 0.5).min(1.0),
            );
        }
    }

    // The only changing pixels in this state are on the flat, text-free rail.
    // Restore the original surface through the clip, never blend over old ticks.
    fn draw_presented(&mut self, frame: &Frame<'_>) -> Result<SIZE> {
        if let Some(alert) = frame.alert.filter(|a| {
            !matches!(a.item.local, Some(crate::notifications::Local::Volume(..)))
                && frame.view == View::Notice
                && frame.size == NOTICE
                && frame.reveal == 1.0
        }) {
            let key = (alert.started, alert.item.count, self.solid);
            if self.notice_base == Some(key) {
                unsafe {
                    self.target.BeginDraw();
                    self.target.PushAxisAlignedClip(
                        &rect(75., 45., 196., 4.),
                        D2D1_ANTIALIAS_MODE_ALIASED,
                    );
                    self.target.Clear(Some(&color(
                        SURFACE,
                        if self.solid { 1.0 } else { NOTICE_OPACITY },
                    )));
                    self.countdown(NOTICE.0, alert.remaining(frame.now));
                    self.target.PopAxisAlignedClip();
                    self.target.EndDraw(None, None)?;
                }
                return Ok(SIZE {
                    cx: (NOTICE.0 * self.scale).ceil() as i32,
                    cy: (NOTICE.1 * self.scale).ceil() as i32,
                });
            }
            let size = self.draw(frame)?;
            self.notice_base = Some(key);
            Ok(size)
        } else {
            self.draw(frame)
        }
    }

    fn download_icon(&self, x: f32, y: f32) {
        self.line((x, y - 8.), (x, y + 2.), BLUE, 1., 1.8);
        for d in [-1., 1.] {
            self.line((x + d * 4.5, y - 2.), (x, y + 2.5), BLUE, 1., 1.8);
            self.line((x + d * 7., y + 3.), (x + d * 7., y + 7.), BLUE, 1., 1.8);
        }
        self.line((x - 7.9, y + 7.), (x + 7.9, y + 7.), BLUE, 1., 1.8);
    }

    fn app_notice(
        &mut self,
        alert: &crate::notifications::Showing,
        frame: &Frame<'_>,
        width: f32,
        height: f32,
        left: f32,
        t: f32,
    ) {
        use crate::notifications::{Kind, Local};
        let now = frame.now;
        let space = width
            - left
            - if alert.item.local == Some(crate::notifications::Local::Game) {
                24.
            } else {
                51.
            };
        self.flow = t * phase(space, 70.0, 155.0) * phase(height, 50.0, 57.0);
        if self.flow <= 0.0 {
            return;
        }
        let top = (height - NOTICE.1) * 0.5;
        let x = width - 30.0;
        let y = height * 0.5 - 7.0;
        if alert.item.local.is_none() {
            for dx in [-5.0, 0.0, 5.0] {
                self.dot(x + dx, y + 21.0, 1.35, MUTED, 1.0);
            }
        }
        let kind = alert.item.kind;
        let accent = if kind == Kind::Attention
            || matches!(alert.item.local, Some(Local::Heat | Local::Battery(_)))
        {
            0xffca86
        } else {
            BLUE
        };
        self.text(
            alert.item.source.name(),
            rect(left, top + 5.5, space, 21.0),
            &self.title,
            TEXT,
        );
        if let Some(crate::notifications::Local::Volume(value, ..)) = alert.item.local {
            let level = alert.volume_position(now).unwrap_or_default();
            self.text(
                &format!("{value}%"),
                rect(width - 91., top + 5., 65., 22.),
                &self.time_right,
                TEXT,
            );
            let span = width - left - 30.;
            if span > 0. {
                self.fill(rect(left, top + 33., span, 6.), 3., TRACK, 1.);
                if level > 0. {
                    let w = span * level;
                    self.fill(
                        rect(left, top + 33., w, 6.),
                        3f32.min(w * 0.5),
                        BAR_FILL,
                        1.,
                    )
                }
            }
            return;
        }
        let subtitle = alert.item.subtitle();
        // Private previews must not survive expiry in the shared layout cache.
        unsafe {
            self.target.DrawText(
                &subtitle.encode_utf16().collect::<Vec<_>>(),
                &self.small,
                &rect(left, top + 24.0, space, 19.0),
                self.paint(MUTED, 1.0),
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        // Anchor to the monitor centre, including the integer origin of UpdateLayeredWindow.
        // Only fade in once the shell has enough space; never stretch the countdown.
        let old_flow = self.flow;
        self.flow *= phase(width, NOTICE.0 - 15.0, NOTICE.0);
        if self.flow > 0.0 {
            self.countdown(width, alert.remaining(now));
        }
        self.flow = old_flow;
        if alert.item.local == Some(crate::notifications::Local::Game) {
            return;
        }
        let motion = frame.badge_motion && frame.capsule.reactions;
        let pulse = reaction_pulse(now, alert.started, motion);
        let completion = alert.item.count == 1
            && (kind == Kind::Complete
                || alert.item.local == Some(crate::notifications::Local::Download));
        let tick = if completion {
            check_progress(now, alert.started, motion, true)
        } else {
            1.
        };
        let radius = 10.5 + 2.5 * pulse;
        self.fill(
            rect(x - radius, y - radius, radius * 2., radius * 2.),
            radius,
            accent,
            (0.13 + 0.15 * pulse) * phase(tick, 0., 0.18),
        );
        if completion {
            self.check_mark(x, y, accent, tick);
            return;
        }
        let y = y - pulse * 1.6;
        if alert.item.count > 1 {
            let count = if alert.item.count > 99 {
                "99+".into()
            } else {
                alert.item.count.to_string()
            };
            self.text(
                &count,
                rect(x - 13.0, y - 10.0, 26.0, 20.0),
                &self.caption,
                accent,
            );
        } else if kind == Kind::Attention || matches!(alert.item.local, Some(Local::Battery(_))) {
            self.text(
                "!",
                rect(x - 8.0, y - 11.0, 16.0, 22.0),
                &self.card_label_center,
                accent,
            );
        } else {
            self.fill(rect(x - 3.0, y - 3.0, 6.0, 6.0), 3.0, accent, 1.0);
        }
    }

    fn check_mark(&self, x: f32, y: f32, ink: u32, p: f32) {
        let joint = (x - 1.6, y + 3.4);
        for (a, b, t) in [
            ((x - 5., y), joint, p * 3.),
            (joint, (x + 5.2, y - 3.4), (p * 3. - 1.) * 0.5),
        ] {
            if t <= 0. {
                break;
            }
            let end = (a.0 + (b.0 - a.0) * t.min(1.), a.1 + (b.1 - a.1) * t.min(1.));
            self.line(a, end, ink, 1., 1.9);
            self.dot(a.0, a.1, 0.95, ink, 1.);
            self.dot(end.0, end.1, 0.95, ink, 1.);
        }
    }

    fn badge(&self, badge: crate::activity::Badge, x: f32, frame: &Frame<'_>) {
        use crate::activity::Badge::*;
        let (now, motion) = (frame.now, frame.badge_motion);
        // The compact shell curves inward by 11 DIP. Keep the cloud's 10.64 DIP
        // radius clear of both this shoulder and the microphone indicator.
        let compact = !frame.metrics_compact;
        let cloud_x = x - 38.;
        match badge {
            Timer(secs, percent, running) => {
                let ink = if running { BLUE } else { MUTED };
                let y = if percent.is_some() { 13. } else { 16. };
                if running {
                    self.arc((x - 41., y), 5., 0., std::f32::consts::TAU, ink, 1.);
                    self.line((x - 41., y - 3.), (x - 41., y + 1.), ink, 1., 1.4);
                } else {
                    for dx in [-43., -39.] {
                        self.line((x + dx, y - 4.), (x + dx, y + 4.), ink, 1., 2.);
                    }
                }
                self.cached_text(
                    &crate::app::timer::label(secs),
                    rect(x - 32., y - 10., 76., 20.),
                    &self.card_label_center,
                    TEXT,
                    1.,
                    true,
                );
                if let Some(p) = percent {
                    self.fill(rect(x - 46., 23., 92., 2.5), 1.25, RAIL, 1.);
                    if p > 0 {
                        self.fill(rect(x - 46., 23., 0.92 * p as f32, 2.5), 1.25, BAR_FILL, 1.);
                    }
                }
            }
            Reaction(kind, at) => {
                use crate::activity::Reaction as R;
                let lift = reaction_pulse(now, at, motion);
                let cx = if compact { cloud_x } else { x - 41. };
                let cy = if matches!(kind, R::Complete | R::Download) {
                    16.
                } else {
                    16. - lift * 2.5
                };
                if kind == R::Ended {
                    self.mini_codex(cx, cy, now, true, false);
                } else {
                    self.dot(cx, cy, 10. + lift, BLUE, 0.18 + 0.12 * lift);
                    if kind == R::Message {
                        for dx in [-4., 0., 4.] {
                            self.dot(cx + dx, cy, 1.2, BLUE, 1.);
                        }
                    } else {
                        self.check_mark(
                            cx,
                            cy,
                            BLUE,
                            check_progress(now, at, motion && frame.capsule.reactions, false),
                        );
                    }
                }
                self.text(
                    kind.label(),
                    rect(cx + 16., 5., 82., 21.),
                    &self.card_label,
                    TEXT,
                );
            }
            Work(s) | Question(s) => {
                let waiting = matches!(badge, Question(_));
                let ink = if waiting { 0xffca86 } else { BLUE };
                let cx = if compact { cloud_x } else { x - 42. };
                self.mini_codex(cx, 16., now, !waiting, motion);
                let label = if s == u64::MAX {
                    tr("Responder").into()
                } else {
                    let time = if s < 3600 {
                        format!("{:02}:{:02}", s / 60, s % 60)
                    } else if compact && s >= 360_000 {
                        format!("{}h", s / 3600)
                    } else {
                        format!("{}h{:02}", s / 3600, s % 3600 / 60)
                    };
                    let prefix = match (compact, waiting) {
                        (true, true) => tr("Espera"),
                        (true, false) => "Codex",
                        (false, true) => tr("Aguarda "),
                        (false, false) => "Codex ",
                    };
                    format!("{prefix} {time}")
                };
                self.cached_text(
                    &label,
                    rect(cx + 15., 5., if compact { 76. } else { 85. }, 21.),
                    if waiting || compact {
                        &self.detail
                    } else {
                        &self.card_label
                    },
                    if waiting { ink } else { TEXT },
                    1.,
                    compact,
                );
            }
            Transfer(steam, None) => {
                let name = if steam { "Steam" } else { tr("Baixando") };
                let width = self.text_width(name, &self.card_label).ceil() + 2.;
                let left = x - (width + 22.) / 2.;
                self.download_icon(left + 8., 16.);
                self.text(
                    name,
                    rect(left + 22., 5., width, 22.),
                    &self.card_label,
                    TEXT,
                );
            }
            Transfer(steam, Some(n)) => {
                self.text(
                    if steam { "Steam" } else { tr("Baixando") },
                    rect(x - 47., 1., 63., 20.),
                    &self.detail,
                    TEXT,
                );
                self.text(
                    &format!("{n}%"),
                    rect(x + 11., 1., 36., 20.),
                    &self.time_right,
                    BLUE,
                );
                self.fill(rect(x - 46., 22., 92., 2.5), 1.25, RAIL, 1.);
                if n > 0 {
                    self.fill(rect(x - 46., 22., 0.92 * n as f32, 2.5), 1.25, BAR_FILL, 1.);
                }
            }
        }
    }

    fn page_body(&mut self, frame: &Frame<'_>, show: f32) -> Result<()> {
        match frame.tab {
            Tab::Home => self.home_panel(frame, show)?,
            Tab::Music => self.music_panel(frame, show)?,
            Tab::System => self.system_panel(frame, show)?,
            Tab::Performance => self.performance_panel(frame, show)?,
            Tab::Codex => self.codex_panel(frame, show),
            Tab::Timers => self.timer_panel(frame, show)?,
            Tab::Weather => self.weather_panel(frame, show),
        }
        Ok(())
    }

    fn changing_pages(&mut self, frame: &Frame<'_>, motion: &TabMotion) -> Result<()> {
        self.flow = frame.reveal;
        self.page_header(frame, frame.reveal);
        let visible = motion.page();
        let tab = self.layout.order[visible.slot.index()];
        let active = tab == frame.tab;
        let page = Frame {
            tab,
            prior_tab: frame.prior_tab.filter(|_| active),
            hover: frame.hover.filter(|_| active),
            pressed: frame.pressed.filter(|_| active),
            hint: active && frame.hint,
            ..*frame
        };
        let opacity = visible.alpha * frame.reveal;
        self.begin_group(opacity);
        if tab == Tab::Home {
            if let Some(clock) = frame.clock {
                self.clock_text(
                    clock,
                    frame.clock_motion,
                    CLOCK_BOX,
                    &self.calendar_faces.get().unwrap()[0],
                    35.5,
                );
            }
        } else if tab == Tab::Music {
            self.cover(MEDIA_COVER, 12., 1., false, frame.music.session != 0);
        }
        let result = self.page_body(&page, 1.);
        self.end_group(opacity);
        result
    }

    fn contents(&mut self, frame: &Frame<'_>, shell: f32, panel_w: f32) -> Result<()> {
        let (width, height) = frame.size;
        if let Some(badge) = frame
            .badge
            .filter(|_| frame.view == View::Compact && !frame.metrics_compact)
        {
            self.flow = 1.0 - phase(shell, 0., 0.35);
            self.badge(badge, width * 0.5, frame);
            return Ok(());
        }
        let playing = frame.capsule.music && frame.music.playing && frame.music.session != 0;
        let (mid, t) = (width * 0.5, frame.reveal);
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let panel = frame.view == View::Panel;
        let notice = frame.view == View::Notice;
        // A hidden island has no idle dash, bars or album art to crossfade.
        // Keep the shell empty until it can contain the icon.
        if frame.edge_notice && height <= 33.0 {
            return Ok(());
        }
        if let Some(motion) = frame
            .tab_motion
            .filter(|_| panel && frame.prior_tab.is_some())
        {
            return self.changing_pages(frame, motion);
        }
        let media = panel && frame.tab == Tab::Music;
        let home = panel && frame.tab == Tab::Home;
        let offset = (width - panel_w) * 0.5;
        let motion = phase(shell, 0.0, 0.88);
        // Wait for horizontal margins and for the lowest control to clear the bottom curve.
        let room = if frame.metrics_compact && frame.tab == Tab::Performance && panel {
            phase(
                height,
                PERFORMANCE_PANEL.1 - 33.0,
                PERFORMANCE_PANEL.1 - 2.0,
            )
        } else {
            phase(width, 477.0, 499.0).min(phase(
                height,
                size(View::Panel, frame.tab).1 - 10.0,
                size(View::Panel, frame.tab).1 - 1.0,
            ))
        };
        if let Some(clock) = frame.clock.filter(|_| home && motion > 0.0) {
            self.flow = phase(shell, 0.58, 0.95);
            if self.flow > 0.0 {
                let (cx, cy) = center(CLOCK_BOX);
                let x = lerp(mid, cx + offset, motion);
                let y = lerp(COMPACT.1 * 0.5, cy, phase(shell, 0.0, 0.66));
                let scale = lerp(0.66, 1.0, motion);
                let font = &self.calendar_faces.get().unwrap()[0];
                let mut transform = Matrix3x2::scale(scale, scale);
                transform.M31 = x - cx * scale;
                transform.M32 = y - cy * scale;
                unsafe {
                    self.target.SetTransform(&transform);
                }
                self.clock_text(clock, frame.clock_motion, CLOCK_BOX, font, 35.5);
                unsafe {
                    self.target.SetTransform(&Matrix3x2::identity());
                }
            }
        }
        self.flow = 1.0 - phase(shell, 0.0, 0.43);
        if self.flow > 0.0 && !frame.metrics_compact && !frame.edge_notice {
            if playing || frame.compact_bars.is_some() {
                self.line((mid - 8., 9.), (mid - 8., 23.), EDGE, 0.5, 1.);
                self.playback_mark(mid + 23.0, 16.0, frame.compact_bars.unwrap_or(REST));
            } else {
                self.fill(rect(mid - 14.0, 14.5, 28.0, 3.0), 1.5, MUTED, 0.84);
            }
        }
        // On entry from the edge there is no compact cover to travel from.
        let source = if frame.edge_notice {
            rect(26.0, 4.0, 26.0, 26.0)
        } else {
            rect(mid - 41.0, 4.0, 24.0, 24.0)
        };
        let mut cover_right = source.right;
        if media || notice || ((playing || frame.compact_bars.is_some()) && !frame.metrics_compact)
        {
            let dest = if notice {
                rect(23.0, 8.0, 42.0, 42.0)
            } else if media {
                rect(
                    MEDIA_COVER.left + offset,
                    MEDIA_COVER.top.min(height * 0.34),
                    MEDIA_COVER.right - MEDIA_COVER.left,
                    MEDIA_COVER.bottom - MEDIA_COVER.top,
                )
            } else {
                source
            };
            let k = if media {
                // Interpolate with the actual shell, including when paused.
                shell.min(((height - 28.0) / (MEDIA_COVER.bottom - 28.0)).clamp(0.0, 1.0))
            } else if frame.edge_notice {
                phase(height, 33., 55.)
            } else if notice {
                shell
            } else {
                1.0
            };
            self.flow = if frame.edge_notice {
                k
            } else if (playing || frame.compact_bars.is_some()) && (media || notice) {
                1.0
            } else if media || notice {
                t
            } else {
                1.0 - phase(shell, 0.0, 0.43)
            };
            if media && frame.metrics_compact {
                self.flow *= phase(t, 0.0, 0.9);
            }
            if self.flow > 0.0 {
                // Clear the tab strip before it appears. Keep the art inside the moving bottom edge.
                let top = if media {
                    lerp(source.top, dest.top, phase(shell, 0.0, 0.63))
                } else {
                    lerp(source.top, dest.top, k)
                };
                let mut area = rect(
                    lerp(source.left, dest.left, k),
                    top,
                    lerp(source.right - source.left, dest.right - dest.left, k),
                    lerp(source.bottom - source.top, dest.bottom - dest.top, k),
                );
                if media {
                    let available = (height - top - lerp(4.0, 12.0, k)).max(1.0);
                    let ratio = (available / (area.bottom - top)).min(1.0);
                    area.right = area.left + (area.right - area.left) * ratio;
                    area.bottom = top + (area.bottom - top) * ratio;
                }
                let radius = lerp(5.5, if media { 12.0 } else { 8.0 }, k);
                let start = self.flow;
                let mut zoom = 1.0;
                if media && frame.music.session != 0 {
                    let mut play = f32::from(frame.music.playing);
                    if let Some((previous, age)) = frame.track_motion {
                        let t = phase(age.as_secs_f32(), 0.0, 0.21);
                        if !frame.music.same_track(previous) {
                            self.flow = start * (1.0 - phase(age.as_secs_f32(), 0.0, 0.12));
                            if self.flow > 0.0 {
                                let scale = 0.015 * phase(age.as_secs_f32(), 0.0, 0.12);
                                let dx = (area.right - area.left) * scale;
                                let dy = (area.bottom - area.top) * scale;
                                self.cover(
                                    D2D_RECT_F {
                                        left: area.left + dx,
                                        right: area.right - dx,
                                        top: area.top + dy,
                                        bottom: area.bottom - dy,
                                    },
                                    radius,
                                    1.0,
                                    true,
                                    previous.session != 0,
                                );
                            }
                            self.flow = start * t;
                            zoom = 1.035 - 0.035 * t;
                        }
                        play = lerp(
                            f32::from(previous.playing),
                            play,
                            phase(age.as_secs_f32(), 0.0, 0.16),
                        );
                    }
                    let ix = (area.right - area.left) * 0.01 * (1.0 - play) * k;
                    let iy = (area.bottom - area.top) * 0.01 * (1.0 - play) * k;
                    area = D2D_RECT_F {
                        left: area.left + ix,
                        right: area.right - ix,
                        top: area.top + iy,
                        bottom: area.bottom - iy,
                    };
                }
                cover_right = area.right;
                if let Some(alert) = frame.alert {
                    let blend = if frame.edge_notice {
                        k
                    } else {
                        phase(shell, 0.0, 0.50)
                    };
                    if !frame.edge_notice
                        && blend < 1.0
                        && (playing || frame.compact_bars.is_some())
                    {
                        self.flow = 1.0 - blend;
                        self.cover(area, radius, zoom, true, frame.music.session != 0);
                    }
                    self.flow = blend;
                    use crate::notifications::Local;
                    let local = alert.item.local;
                    if local.is_some() {
                        let (x, y) = center(area);
                        let tint = if matches!(local, Some(Local::Heat | Local::Battery(_))) {
                            0xffca86
                        } else {
                            BLUE
                        };
                        self.dot(x, y, (area.bottom - area.top) * 0.48, tint, 0.14);
                    } else {
                        self.fill(area, radius, CONTROL, 1.);
                    }
                    if alert.item.icon.is_some() {
                        let pad = (area.right - area.left) * 0.172;
                        self.cover(
                            rect(
                                area.left + pad,
                                area.top + pad,
                                area.right - area.left - pad * 2.0,
                                area.bottom - area.top - pad * 2.0,
                            ),
                            radius * 0.86,
                            1.0,
                            false,
                            false,
                        );
                    } else {
                        let (x, y) = center(area);
                        match local {
                            Some(Local::Volume(level, muted, _)) => self.speaker_level(
                                x,
                                y,
                                f32::from(muted),
                                TEXT,
                                f32::from(level) / 100.,
                            ),
                            Some(Local::Bluetooth) => {
                                self.radio_icon(Action::Bluetooth, x, y, BLUE)
                            }
                            Some(Local::Battery(kind)) => {
                                self.peripheral_icon(kind, x, y, 0xffba83)
                            }
                            Some(Local::Game) => self.pulse_icon(x, y, BLUE),
                            Some(Local::Timer) => self.timer_icon(x, y, BLUE),
                            Some(Local::Download | Local::Update) => self.download_icon(x, y),
                            Some(Local::Heat) => {
                                let hot = 0xffca86;
                                self.fill(rect(x - 3.5, y - 10., 7., 17.), 3.5, hot, 1.);
                                self.dot(x, y + 5., 5., hot, 1.);
                                self.fill(rect(x - 1.7, y - 8., 3.4, 9.), 1.7, CONTROL, 1.);
                                self.line((x, y - 3.), (x, y + 2.), hot, 1., 1.6);
                            }
                            None => self.text(
                                &alert.item.source.name().chars().take(1).collect::<String>(),
                                rect(x - 10., y - 10., 20., 20.),
                                &self.card_label_center,
                                TEXT,
                            ),
                        }
                    }
                } else {
                    self.cover(area, radius, zoom, false, frame.music.session != 0);
                }
            }
        }
        if let Some(alert) = frame.alert {
            self.app_notice(alert, frame, width, height, cover_right + 12.0, t);
        } else if notice {
            let left = cover_right + 12.0;
            let space = width - 63.0 - left;
            self.flow = t * phase(space, 65.0, 140.0) * phase(height, 50.0, 57.0);
            if self.flow > 0.0 {
                let y = (height - NOTICE.1) * 0.5;
                self.text(
                    &frame.music.title,
                    rect(left, y + 8.0, space, 23.0),
                    &self.title,
                    TEXT,
                );
                self.text(
                    &frame.music.artist,
                    rect(left, y + 32.0, space, 17.0),
                    &self.small,
                    MUTED,
                );
                self.playback_mark(width - 36.0, height * 0.5, REST);
            }
        } else if panel && t > 0.0 {
            let mut offset_transform = Matrix3x2::identity();
            offset_transform.M31 = offset;
            unsafe {
                self.target.SetTransform(&offset_transform);
            }
            self.flow = if frame.metrics_compact {
                t * phase(shell, 0.65, 0.90)
            } else {
                t
            };
            let show = room.sqrt() * (t * frame.page_reveal).sqrt();
            self.page_header(frame, show);
            if show > 0. {
                self.page_body(frame, show)?;
            }
        }
        if frame.metrics_compact && (!panel || shell < 0.80) {
            if let Some(metrics) = frame.metrics {
                self.flow = 1.0 - phase(shell, 0.36, 0.80);
                let mut shift = Matrix3x2::identity();
                shift.M32 = (height - 48.0) * 0.35;
                unsafe {
                    self.target.SetTransform(&shift);
                }
                self.metric_labels(frame, metrics, false, width);
            }
        }
        Ok(())
    }

    fn copy(&self, extent: SIZE, stride: u32, dst: &mut [u8]) -> Result<()> {
        unsafe {
            self.bitmap.CopyPixels(
                &WICRect {
                    Width: extent.cx,
                    Height: extent.cy,
                    ..Default::default()
                },
                stride,
                dst,
            )
        }
    }

    pub fn present(
        &mut self,
        hwnd: HWND,
        center: i32,
        top: i32,
        frame: &Frame<'_>,
    ) -> Result<SIZE> {
        let extent = self.draw_presented(frame)?;
        let stride = self.dib.width * 4;
        let data = unsafe {
            std::slice::from_raw_parts_mut(self.dib.ptr, (stride * self.dib.height) as usize)
        };
        self.copy(extent, stride, data)?;
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                None,
                Some(&POINT {
                    x: center - extent.cx / 2,
                    y: top,
                }),
                Some(&extent),
                Some(self.dib.dc),
                Some(&POINT::default()),
                Default::default(),
                Some(&BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: frame.window_alpha(),
                    AlphaFormat: AC_SRC_ALPHA as u8,
                }),
                ULW_ALPHA,
            )?;
        }
        Ok(extent)
    }

    pub fn export(&mut self, path: &std::path::Path, frame: &Frame<'_>) -> Result<()> {
        let size = self.draw_presented(frame)?;
        let mut pixels = vec![0; (size.cx * size.cy * 4) as usize];
        self.copy(size, size.cx as u32 * 4, &mut pixels)?;
        let window_alpha = u16::from(frame.window_alpha());
        for pixel in pixels.chunks_exact_mut(4) {
            let alpha = u16::from(pixel[3]);
            pixel[3] = ((alpha * window_alpha + 127) / 255) as u8;
            for channel in &mut pixel[..3] {
                *channel = (u16::from(*channel) * 255)
                    .checked_div(alpha)
                    .unwrap_or(0)
                    .min(255) as u8;
            }
        }
        write_bitmap(path, size, &pixels)
    }
}

fn write_bitmap(path: &std::path::Path, size: SIZE, pixels: &[u8]) -> Result<()> {
    // BITMAPV4HEADER, BGRA with explicit alpha mask, top-down rows.
    let mut bmp = b"BM".to_vec();
    bmp.extend_from_slice(&(122 + pixels.len() as u32).to_le_bytes());
    bmp.extend_from_slice(&0u32.to_le_bytes());
    bmp.extend_from_slice(&122u32.to_le_bytes());
    for field in [
        108,
        size.cx as u32,
        (-size.cy) as u32,
        0x0020_0001,
        3,
        pixels.len() as u32,
        0,
        0,
        0,
        0,
        0x00ff_0000,
        0x0000_ff00,
        0x0000_00ff,
        0xff00_0000,
        0x7352_4742,
    ] {
        bmp.extend_from_slice(&field.to_le_bytes());
    }
    bmp.resize(122, 0);
    bmp.extend_from_slice(pixels);
    std::fs::write(path, bmp).map_err(windows::core::Error::from)
}

fn tint_between(from: u32, to: u32, amount: f32) -> u32 {
    let channel = |shift| {
        let a = ((from >> shift) & 255_u32) as f32;
        let b = ((to >> shift) & 255_u32) as f32;
        ((a + (b - a) * amount).round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

fn high_contrast() -> bool {
    let mut settings = HIGHCONTRASTW {
        cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    (unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            settings.cbSize,
            Some((&mut settings as *mut HIGHCONTRASTW).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    })
    .is_ok()
        && settings.dwFlags.contains(HCF_HIGHCONTRASTON)
}

fn volume_label(name: &str, volume: Volume) -> String {
    if !volume.available {
        return if name == tr("Mídia") {
            tr("Sem volume").into()
        } else {
            tr_format!("{name} · indisponível", name = name)
        };
    }
    let state = if volume.muted { tr(" · mudo") } else { "" };
    format!("{name} · {:.0}%{state}", volume.level * 100.0)
}

pub const MUTE_DURATION: Duration = Duration::from_millis(110);

pub fn mute_fraction(muted: bool, motion: Option<(f32, Duration)>) -> f32 {
    let target = f32::from(muted);
    motion.map_or(target, |(from, age)| {
        from + (target - from) * phase(age.as_secs_f32(), 0., MUTE_DURATION.as_secs_f32())
    })
}

fn phase(t: f32, start: f32, end: f32) -> f32 {
    let t = ((t - start) / (end - start)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn elapsed_label(time: Duration) -> String {
    let seconds = time.as_secs();
    if seconds < 3600 {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    } else {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            (seconds / 60) % 60,
            seconds % 60
        )
    }
}

pub fn media_bar(expansion: f32) -> D2D_RECT_F {
    // Keep the center and vertical scale stable during hover.
    let mut area = MEDIA_BAR;
    let (x, _) = center(area);
    let half_width = 3.5 + 9.0 * expansion.clamp(0.0, 1.0);
    area.left = x - half_width;
    area.right = x + half_width;
    area
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaction_respects_reduced_motion_and_settles() {
        let at = Instant::now();
        let peak = at + Duration::from_millis(240);
        assert_eq!(reaction_pulse(peak, at, false), 0.);
        for expanded in [true, false] {
            assert_eq!(check_progress(at, at, false, expanded), 1.);
            assert_eq!(check_progress(at, at, true, expanded), 0.);
            assert!((0.0..1.0).contains(&check_progress(peak, at, true, expanded)));
            assert_eq!(
                check_progress(at + Duration::from_millis(400), at, true, expanded),
                1.
            );
        }
        assert_eq!(reaction_pulse(peak, at, true), 1.);
        assert_eq!(reaction_pulse(at + Duration::from_secs(1), at, true), 0.);
    }

    #[test]
    fn mute_restarts_at_the_visible_fraction() {
        for t in [0.3, 0.5, 0.7] {
            let visible = mute_fraction(true, Some((0., MUTE_DURATION.mul_f32(t))));
            assert!(visible > 0. && visible < 1.);
            assert_eq!(
                mute_fraction(false, Some((visible, Duration::ZERO))),
                visible
            );
            assert_eq!(mute_fraction(false, Some((visible, MUTE_DURATION))), 0.);
        }
    }

    #[test]
    fn tabs_are_separate_from_header_actions_at_fractional_dpi() {
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            for tab in Tab::ALL {
                let (x, y) = tab_center(tab);
                for dx in [-18., 0., 18.] {
                    let x = ((x + dx) * scale).round() / scale;
                    assert_eq!(tab_hit(x, y), Some(Action::Select(tab)));
                    for button in [SETTINGS_BUTTON, PIN_BUTTON, CHART_BUTTON] {
                        assert!(!within(button, x, y));
                    }
                }
            }
        }
        for tab in [Tab::Timers, Tab::Weather] {
            assert_eq!(hit(tab, 95., 75.), None);
        }
    }

    #[test]
    fn settings_button_is_only_in_the_system_header() {
        let (x, y) = center(SETTINGS_BUTTON);
        assert_eq!(hit(Tab::System, x, y), Some(Action::Settings));
        assert_eq!(hit(Tab::Performance, x, y), Some(Action::PinPerformance));
        assert_eq!(hit(Tab::Home, x, y), None);
        assert_eq!(hit(Tab::Music, x, y), None);
        assert_eq!(hit(Tab::System, x, 68.0), Some(Action::Mixer));
    }

    #[test]
    fn horizontal_levels_and_mute_share_both_tabs() {
        for (action, mute) in [
            (Action::Volume, Action::Mute),
            (Action::MicVolume, Action::MicMute),
        ] {
            for tab in [Tab::Home, Tab::System] {
                let area = volume_bounds(tab, action);
                let (x, y) = center(area);
                assert_eq!(hit(tab, x, y), Some(action));
                let button = volume_bounds(tab, mute);
                assert!(button.right < area.left);
                assert_eq!(slider(tab, action, button.left, y), 0.0);
                assert_eq!(slider(tab, action, area.right + 25.0, y), 1.0);
                assert_eq!(hit(tab, center(button).0, y), Some(mute));
                for level in [0.0, 0.01, 0.05, 0.10, 0.15, 0.20, 0.25, 0.5, 0.99, 1.0] {
                    let x = area.left + level * (area.right - area.left);
                    for scale in [1.0_f32, 1.25, 1.5, 2.0] {
                        let physical = (x * scale).round() / scale;
                        assert_eq!(hit(tab, physical, y), Some(action));
                        assert!((slider(tab, action, physical, y) - level).abs() < 0.005);
                    }
                    assert!((slider(tab, action, x, y) - level).abs() < 0.0001);
                }
            }
        }
    }

    #[test]
    fn embedded_geist_and_long_date_fields_fit() -> Result<()> {
        unsafe {
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let geist = geist_collection()?;
            let mut index = 0;
            let mut exists = Default::default();
            geist.FindFamilyName(w!("Geist"), &mut index, &mut exists)?;
            assert!(exists.as_bool());
            let [clock, active, month, neighbor] = calendar_faces(0)?;
            assert_eq!(clock.GetFontWeight(), DWRITE_FONT_WEIGHT_BOLD);
            assert_eq!(clock.GetFontStyle(), DWRITE_FONT_STYLE_NORMAL);
            let fonts = clock.GetFontCollection()?;
            fonts.FindFamilyName(w!("Figtree"), &mut index, &mut exists)?;
            assert!(exists.as_bool());
            for (format, height, fields) in [
                (
                    clock,
                    CLOCK_BOX.bottom - CLOCK_BOX.top,
                    &[("00:00", 262.0), ("11:11", 262.0), ("20:01", 262.0)][..],
                ),
                (
                    active,
                    26.,
                    &[
                        ("segunda, 30", DAY_WIDTH),
                        ("domingo, 28", DAY_WIDTH),
                        ("quarta, 29", DAY_WIDTH),
                    ],
                ),
                (
                    month,
                    20.,
                    &[
                        ("setembro de 2026", DAY_WIDTH),
                        ("dezembro de 2026", DAY_WIDTH),
                        ("31 dez", NEIGHBOR_WIDTH),
                        ("31 mar", NEIGHBOR_WIDTH),
                    ],
                ),
                (
                    neighbor,
                    17.,
                    &[("sáb", NEIGHBOR_WIDTH), ("2026", NEIGHBOR_WIDTH)],
                ),
            ] {
                for &(text, width) in fields {
                    let chars: Vec<_> = text.encode_utf16().collect();
                    let layout = write.CreateTextLayout(&chars, &format, width, height)?;
                    let mut metrics = DWRITE_TEXT_METRICS::default();
                    layout.GetMetrics(&mut metrics)?;
                    assert!(metrics.widthIncludingTrailingWhitespace <= width, "{text}");
                    assert!(
                        metrics.height <= height,
                        "{text}, {} > {height}",
                        metrics.height
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn volume_labels_fit_the_header() -> Result<()> {
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        let check = || -> Result<()> {
            let r = Renderer::new(96)?;
            for name in ["Saída", "Mic", "Mídia"] {
                for available in [true, false] {
                    let v = Volume {
                        available,
                        muted: true,
                        level: 1.,
                    };
                    let label = volume_label(name, v);
                    let width = r.text_width(&label, &r.caption);
                    println!("{label} = {width:.2} DIP");
                    assert!(width <= 107., "{label}: {width:.2} DIP");
                }
            }
            Ok(())
        };
        let result = check();
        unsafe { CoUninitialize() };
        result
    }

    #[test]
    fn liquid_does_not_paint_outside_the_rounded_track() -> Result<()> {
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        let result = (|| {
            for dpi in [96, 120, 144] {
                let renderer = Renderer::new(dpi)?;
                let extent = SIZE {
                    cx: (PANEL.0 * renderer.scale).ceil() as i32,
                    cy: (PANEL.1 * renderer.scale).ceil() as i32,
                };
                let stride = extent.cx as u32 * 4;
                for (area, icon, action) in [
                    (
                        volume_bounds(Tab::Home, Action::Volume),
                        0.0,
                        Action::Volume,
                    ),
                    (
                        volume_bounds(Tab::System, Action::MicVolume),
                        0.0,
                        Action::MicVolume,
                    ),
                    (media_bar(0.0), 0.0, Action::MediaVolume),
                    (media_bar(0.66), 1.0, Action::MediaVolume),
                    (media_bar(1.0), 1.0, Action::MediaVolume),
                ] {
                    let draw = |liquid: Liquid| -> Result<Vec<u8>> {
                        unsafe {
                            renderer.target.BeginDraw();
                            renderer.target.Clear(Some(&color(0, 0.0)));
                            let bar = renderer.volume_bar(
                                area,
                                action,
                                Volume {
                                    level: liquid.level(),
                                    muted: false,
                                    available: true,
                                },
                                liquid,
                                icon,
                                ControlState::Idle,
                                None,
                            );
                            renderer.target.EndDraw(None, None)?;
                            bar?;
                        }
                        let mut pixels = vec![0; stride as usize * extent.cy as usize];
                        renderer.copy(extent, stride, &mut pixels)?;
                        Ok(pixels)
                    };
                    let zero = draw(Liquid::at(0.0))?;
                    let mut moving = Liquid::at(0.02);
                    assert!(moving.advance(1.0, 1.0 / 60.0));
                    for liquid in [
                        Liquid::at(0.002),
                        Liquid::at(0.02),
                        Liquid::at(0.52),
                        Liquid::at(1.0),
                        moving,
                    ] {
                        let level = liquid.level();
                        let pixels = draw(liquid)?;
                        let mut has_fill = false;
                        for (empty, current) in zero.chunks_exact(4).zip(pixels.chunks_exact(4)) {
                            if empty[3] == 0 {
                                assert_eq!(
                                    current[3], 0,
                                    "paint outside track at {dpi} DPI, level {level}, {area:?}"
                                );
                            }
                            has_fill |= current[2] > empty[2];
                        }
                        assert!(has_fill, "missing fill at {dpi} DPI, level {level}");
                    }
                }
            }
            Ok(())
        })();
        unsafe { CoUninitialize() };
        result
    }

    #[test]
    fn bars_keep_their_scale_and_media_hover_only_changes_width() {
        let area = volume_bounds(Tab::Music, Action::MediaVolume);
        assert_eq!(
            slider(Tab::Music, Action::MediaVolume, 464.0, area.top),
            1.0
        );
        assert_eq!(
            slider(Tab::Music, Action::MediaVolume, 464.0, center(area).1),
            0.5
        );
        assert_eq!(
            slider(Tab::Music, Action::MediaVolume, 464.0, area.bottom),
            0.0
        );
        let thin = media_bar(0.0);
        let wide = media_bar(1.0);
        assert_eq!(
            (thin.top, thin.bottom, center(thin).0),
            (wide.top, wide.bottom, center(wide).0)
        );
        assert!(thin.left > wide.left);
        assert_eq!(hit(Tab::Music, 464.0, 87.0), Some(Action::MediaVolume));
        for (action, area) in TRANSPORT {
            let (x, y) = center(area);
            assert_eq!(hit(Tab::Music, x, y), Some(action));
            assert!(area.right < MEDIA_HIT.left);
        }
        assert_eq!(size(View::Panel, Tab::System), (500.0, 160.0));
        for tab in Tab::ALL {
            let (x, y) = tab_center(tab);
            for source in Tab::ALL {
                assert_eq!(hit(source, x, y), Some(Action::Select(tab)));
            }
        }
        for (action, area) in CARDS {
            let (x, y) = center(area);
            assert_eq!(hit(Tab::System, x, y), Some(action));
        }
        assert_eq!(elapsed_label(Duration::from_secs(3661)), "1:01:01");
    }
}
