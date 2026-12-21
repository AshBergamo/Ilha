use crate::i18n::tr;
use crate::{
    model::{Action, Volume},
    submenu::{Hit, Target},
};
use std::{
    mem::ManuallyDrop,
    sync::{Arc, Mutex},
};
use windows::{
    core::{implement, Error, IUnknown, Interface, Result, BSTR, HRESULT},
    Win32::{
        Foundation::{E_INVALIDARG, E_OUTOFMEMORY, HWND, LPARAM, LRESULT, VARIANT_BOOL, WPARAM},
        System::{
            Com::SAFEARRAY,
            Ole::{SafeArrayCreateVector, SafeArrayDestroy, SafeArrayPutElement},
            Variant::*,
        },
        UI::{Accessibility::*, WindowsAndMessaging::PostMessageW},
    },
};
use windows_core::BOOL;

pub const SET_VOLUME: u32 = 0x800e;
pub const TOGGLE_PERFORMANCE: u32 = 0x800f;
pub const MENU_COMMAND: u32 = 0x8010;

#[derive(Clone)]
pub struct MenuControl {
    pub hit: Hit,
    pub name: String,
    pub target: Option<Target>,
    pub rect: UiaRect,
    pub volume: Option<Volume>,
}

#[derive(Clone, Copy)]
pub enum MenuCommand {
    Invoke,
    Level(f32),
}

#[derive(Clone, Default)]
pub struct State {
    pub bars: [Option<(Volume, UiaRect)>; 3],
    pub frame: UiaRect,
    pub active: bool,
    pub media_serial: usize,
    pub performance_pin: Option<(bool, UiaRect)>,
    pub pinned_temps: Option<crate::performance::game::Temps>,
    pub codex_activity: Option<&'static str>,
    pub microphone: Option<&'static str>,
    pub menu: Vec<MenuControl>,
    pub menu_serial: usize,
}

#[derive(Clone, Default)]
pub struct Accessibility(Arc<Mutex<State>>);

impl Accessibility {
    pub fn update(&self, state: State) {
        let mut current = self.0.lock().unwrap();
        let next = state
            .menu
            .iter()
            .map(|c| (c.hit, c.name.as_str(), c.target.as_ref()));
        let previous = current
            .menu
            .iter()
            .map(|c| (c.hit, c.name.as_str(), c.target.as_ref()));
        let serial = current.menu_serial + usize::from(next.ne(previous));
        *current = State {
            menu_serial: serial & (usize::MAX >> 16),
            ..state
        };
    }

    pub fn menu_request(&self, token: usize, value: isize) -> Option<(MenuControl, MenuCommand)> {
        let state = self.0.lock().unwrap();
        if token >> 16 != state.menu_serial {
            return None;
        }
        let control = state.menu.get((token & 0xffff).checked_sub(5)?)?;
        Some((
            control.clone(),
            if value < 0 {
                MenuCommand::Invoke
            } else {
                MenuCommand::Level(value as f32 / 100_000.0)
            },
        ))
    }

    pub unsafe fn provider(&self, hwnd: HWND, wp: WPARAM, lp: LPARAM) -> LRESULT {
        let provider: IRawElementProviderSimple = self.node(hwnd.0 as usize, 0, 0);
        UiaReturnRawElementProvider(hwnd, wp, lp, &provider)
    }

    pub fn verify_system(&self, output: Volume, input: Volume) -> Result<()> {
        let root: IRawElementProviderFragment = self.node(0, 0, 0).cast()?;
        let first = unsafe { root.Navigate(NavigateDirection_FirstChild)? };
        let second = unsafe { first.Navigate(NavigateDirection_NextSibling)? };
        for (fragment, expected) in [(first, output), (second, input)] {
            let range: IRangeValueProvider = fragment.cast()?;
            if unsafe { range.Value()? } != expected.level as f64 * 100.0
                || unsafe { range.IsReadOnly()? }.as_bool() == expected.available
            {
                return Err(Error::new(
                    E_INVALIDARG,
                    "UI Automation não expôs o nível/estado.",
                ));
            }
        }
        Ok(())
    }

    pub fn verify_pin(&self, pinned: bool) -> Result<()> {
        let root: IRawElementProviderFragment = self.node(0, 0, 0).cast()?;
        let pin = unsafe { root.Navigate(NavigateDirection_FirstChild)? };
        let toggle: IToggleProvider = pin.cast()?;
        if unsafe { toggle.ToggleState()? }
            == if pinned {
                ToggleState_On
            } else {
                ToggleState_Off
            }
        {
            Ok(())
        } else {
            Err(Error::new(
                E_INVALIDARG,
                "UI Automation não expôs a fixação.",
            ))
        }
    }

    pub fn verify_panel(&self, count: usize) -> Result<()> {
        let state = self.0.lock().unwrap().clone();
        if state.menu.len() != count {
            return Err(unavailable());
        }
        for (i, control) in state.menu.iter().enumerate() {
            let item = self.node(0, 5 + i, state.menu_serial);
            unsafe {
                if matches!(control.hit, Hit::Detail(_)) {
                    let kind = item.GetPropertyValue(UIA_ControlTypePropertyId)?;
                    if VariantToInt32(&kind)? != UIA_TextControlTypeId.0
                        || item.GetPatternProvider(UIA_InvokePatternId).is_ok()
                    {
                        return Err(unavailable());
                    }
                } else if control.hit == Hit::Scrollbar {
                    let range: IRangeValueProvider =
                        item.GetPatternProvider(UIA_RangeValuePatternId)?.cast()?;
                    if !(0.0..=100.0).contains(&range.Value()?) {
                        return Err(unavailable());
                    }
                } else if matches!(control.hit, Hit::Panel(Action::Mute | Action::MicMute)) {
                    let toggle: IToggleProvider =
                        item.GetPatternProvider(UIA_TogglePatternId)?.cast()?;
                    let _ = toggle.ToggleState()?;
                } else {
                    let _: IInvokeProvider =
                        item.GetPatternProvider(UIA_InvokePatternId)?.cast()?;
                }
                let fragment: IRawElementProviderFragment = item.cast()?;
                if fragment.BoundingRectangle()?.width <= 0.0 || control.name.is_empty() {
                    return Err(unavailable());
                }
            }
        }
        Ok(())
    }

    pub fn verify_menu_input(&self, hwnd: HWND, hit: Hit, percent: Option<f64>) -> Result<()> {
        let node = {
            let state = self.0.lock().unwrap();
            let i = state
                .menu
                .iter()
                .position(|c| c.hit == hit)
                .ok_or_else(unavailable)?;
            self.node(hwnd.0 as usize, 5 + i, state.menu_serial)
        };
        unsafe {
            if let Some(value) = percent {
                let range: IRangeValueProvider =
                    node.GetPatternProvider(UIA_RangeValuePatternId)?.cast()?;
                range.SetValue(value)
            } else {
                let button: IInvokeProvider =
                    node.GetPatternProvider(UIA_InvokePatternId)?.cast()?;
                button.Invoke()
            }
        }
    }

    pub fn verify_menu(&self, hwnd: HWND) -> Result<()> {
        let root: IRawElementProviderFragment = self.node(hwnd.0 as usize, 0, 0).cast()?;
        let back = unsafe { root.Navigate(NavigateDirection_FirstChild)? };
        let slider = unsafe { back.Navigate(NavigateDirection_NextSibling)? };
        let mute = unsafe { slider.Navigate(NavigateDirection_NextSibling)? };
        let back: IRawElementProviderSimple = back.cast()?;
        let slider: IRangeValueProvider = slider.cast()?;
        let mute: IToggleProvider = mute.cast()?;
        let _invoke: IInvokeProvider =
            unsafe { back.GetPatternProvider(UIA_InvokePatternId)? }.cast()?;
        if (unsafe { slider.Value()? } - 52.0).abs() > 0.01
            || unsafe { mute.ToggleState()? } != ToggleState_Off
        {
            return Err(Error::new(
                E_INVALIDARG,
                "UI Automation não expôs o volume e o mudo do mixer.",
            ));
        }
        Ok(())
    }

    fn node(&self, hwnd: usize, index: usize, serial: usize) -> IRawElementProviderSimple {
        Node {
            hwnd,
            bridge: self.clone(),
            index,
            serial,
        }
        .into()
    }
}

pub fn action(index: usize) -> Option<Action> {
    match index {
        1 => Some(Action::Volume),
        2 => Some(Action::MicVolume),
        3 => Some(Action::MediaVolume),
        _ => None,
    }
}

#[test]
fn pinned_status_only_reports_available_temperatures() {
    let bridge = Accessibility::default();
    let root = bridge.node(0, 0, 0);
    for (temps, activity, expected) in [
        ([Some(50), Some(37)], None, "CPU 50 °C, GPU 37 °C"),
        (
            [None, Some(37)],
            Some(tr("Codex trabalhando")),
            "GPU 37 °C, Codex trabalhando",
        ),
        (
            [None, None],
            Some(tr("Codex aguarda você")),
            tr("Codex aguarda você"),
        ),
        ([None, None], None, ""),
    ] {
        bridge.update(State {
            pinned_temps: Some(temps),
            codex_activity: activity,
            ..Default::default()
        });
        let mut buf = [0; 64];
        unsafe {
            let status = root.GetPropertyValue(UIA_ItemStatusPropertyId).unwrap();
            VariantToString(&status, &mut buf).unwrap();
        }
        let len = buf.iter().position(|&n| n == 0).unwrap();
        assert_eq!(String::from_utf16_lossy(&buf[..len]), expected);
    }
}

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot,
    IRangeValueProvider,
    IToggleProvider,
    IInvokeProvider
)]
struct Node {
    hwnd: usize,
    bridge: Accessibility,
    index: usize,
    serial: usize,
}

fn unavailable() -> Error {
    Error::from_hresult(HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32))
}

fn unsupported() -> Error {
    Error::from_hresult(HRESULT(UIA_E_NOTSUPPORTED as i32))
}

fn variant(vt: VARENUM, value: VARIANT_0_0_0) -> VARIANT {
    let mut result = VARIANT::default();
    result.Anonymous.Anonymous = ManuallyDrop::new(VARIANT_0_0 {
        vt,
        Anonymous: value,
        ..Default::default()
    });
    result
}

impl Node_Impl {
    fn snapshot(&self) -> State {
        self.bridge.0.lock().unwrap().clone()
    }

    fn menu_control(&self) -> Result<MenuControl> {
        let state = self.bridge.0.lock().unwrap();
        if self.serial != state.menu_serial {
            return Err(unavailable());
        }
        self.index
            .checked_sub(5)
            .and_then(|i| state.menu.get(i))
            .cloned()
            .ok_or_else(unavailable)
    }

    fn menu_post(&self, value: isize) -> Result<()> {
        self.menu_control()?;
        unsafe {
            PostMessageW(
                Some(HWND(self.hwnd as *mut _)),
                MENU_COMMAND,
                WPARAM(self.serial << 16 | self.index),
                LPARAM(value),
            )
        }
    }

    fn bar(&self) -> Result<(Volume, UiaRect)> {
        if self.index >= 5 {
            let control = self.menu_control()?;
            if matches!(control.hit, Hit::Level(_) | Hit::Scrollbar) {
                return Ok((control.volume.ok_or_else(unavailable)?, control.rect));
            }
            return Err(unsupported());
        }
        let state = self.snapshot();
        if self.index == 3 && self.serial != state.media_serial {
            return Err(unavailable());
        }
        self.index
            .checked_sub(1)
            .and_then(|i| state.bars.get(i).copied().flatten())
            .ok_or_else(unavailable)
    }

    fn pin(&self) -> Result<(bool, UiaRect)> {
        if self.index == 4 {
            self.snapshot().performance_pin.ok_or_else(unavailable)
        } else {
            Err(unsupported())
        }
    }

    fn node(&self, index: usize, state: &State) -> IRawElementProviderSimple {
        self.bridge.node(
            self.hwnd,
            index,
            match index {
                3 => state.media_serial,
                5.. => state.menu_serial,
                _ => 0,
            },
        )
    }
}

#[allow(non_upper_case_globals)]
impl IRawElementProviderSimple_Impl for Node_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, id: UIA_PATTERN_ID) -> Result<IUnknown> {
        if self.index >= 5 {
            let control = self.menu_control()?;
            let supported = match control.hit {
                Hit::Detail(_) => return Err(unsupported()),
                Hit::Level(_) | Hit::Scrollbar => UIA_RangeValuePatternId,
                Hit::Mute(_) | Hit::Panel(Action::Mute | Action::MicMute) => UIA_TogglePatternId,
                _ => UIA_InvokePatternId,
            };
            return if id == supported {
                self.node(self.index, &self.snapshot()).cast()
            } else {
                Err(unsupported())
            };
        }
        if id == UIA_TogglePatternId && self.index == 4 {
            self.pin()?;
            self.node(self.index, &self.snapshot()).cast()
        } else if id == UIA_RangeValuePatternId && (1..=3).contains(&self.index) {
            self.bar()?;
            self.node(self.index, &self.snapshot()).cast()
        } else {
            Err(unsupported())
        }
    }

    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let menu = (self.index >= 5).then(|| self.menu_control()).transpose()?;
        let value = match id {
            UIA_ItemStatusPropertyId if self.index == 0 => {
                let state = self.bridge.0.lock().unwrap();
                if state.pinned_temps.is_none()
                    && state.codex_activity.is_none()
                    && state.microphone.is_none()
                {
                    return Ok(VARIANT::default());
                }
                let status = ["CPU", "GPU"]
                    .into_iter()
                    .zip(state.pinned_temps.unwrap_or_default())
                    .filter_map(|(label, t)| t.map(|t| format!("{label} {t} °C")))
                    .chain(state.codex_activity.map(str::to_owned))
                    .chain(state.microphone.map(str::to_owned))
                    .collect::<Vec<_>>()
                    .join(", ");
                variant(
                    VT_BSTR,
                    VARIANT_0_0_0 {
                        bstrVal: ManuallyDrop::new(BSTR::from(status.as_str())),
                    },
                )
            }
            UIA_NamePropertyId => variant(
                VT_BSTR,
                VARIANT_0_0_0 {
                    bstrVal: ManuallyDrop::new(BSTR::from(if let Some(control) = &menu {
                        control.name.as_str()
                    } else {
                        [
                            "Obsidiana",
                            tr("Volume da saída"),
                            tr("Nível do microfone"),
                            tr("Volume da sessão de mídia"),
                            tr("Fixar métricas de desempenho"),
                        ][self.index]
                    })),
                },
            ),
            UIA_ControlTypePropertyId => variant(
                VT_I4,
                VARIANT_0_0_0 {
                    lVal: if self.index == 0 {
                        UIA_PaneControlTypeId.0
                    } else if menu
                        .as_ref()
                        .is_some_and(|c| matches!(c.hit, Hit::Detail(_)))
                    {
                        UIA_TextControlTypeId.0
                    } else if menu.as_ref().is_some_and(|c| c.hit == Hit::Scrollbar) {
                        UIA_ScrollBarControlTypeId.0
                    } else if self.index == 4
                        || menu
                            .as_ref()
                            .is_some_and(|c| !matches!(c.hit, Hit::Level(_)))
                    {
                        UIA_ButtonControlTypeId.0
                    } else {
                        UIA_SliderControlTypeId.0
                    },
                },
            ),
            UIA_IsControlElementPropertyId
            | UIA_IsContentElementPropertyId
            | UIA_IsEnabledPropertyId => {
                let yes = id != UIA_IsEnabledPropertyId
                    || matches!(self.index, 0 | 4)
                    || menu.as_ref().map_or_else(
                        || self.bar().map(|bar| bar.0.available),
                        |control| Ok(control.volume.is_none_or(|volume| volume.available)),
                    )?;
                variant(
                    VT_BOOL,
                    VARIANT_0_0_0 {
                        boolVal: VARIANT_BOOL(if yes { -1 } else { 0 }),
                    },
                )
            }
            _ => VARIANT::default(),
        };
        Ok(value)
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        if self.index == 0 {
            unsafe { UiaHostProviderFromHwnd(HWND(self.hwnd as *mut _)) }
        } else {
            Err(unsupported())
        }
    }
}

#[allow(non_upper_case_globals)]
impl IRawElementProviderFragment_Impl for Node_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let state = self.snapshot();
        let mut indexes = (1..5 + state.menu.len()).filter(|index| {
            if *index >= 5 {
                true
            } else if *index == 4 {
                state.performance_pin.is_some()
            } else {
                state.bars[index - 1].is_some()
            }
        });
        let target = match direction {
            NavigateDirection_FirstChild if self.index == 0 => indexes.next(),
            NavigateDirection_LastChild if self.index == 0 => indexes.next_back(),
            NavigateDirection_Parent if self.index != 0 => Some(0),
            NavigateDirection_NextSibling if self.index != 0 => indexes.find(|i| *i > self.index),
            NavigateDirection_PreviousSibling if self.index != 0 => {
                indexes.rfind(|i| *i < self.index)
            }
            _ => None,
        };
        target
            .ok_or_else(unsupported)
            .and_then(|index| self.node(index, &state).cast())
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        if self.index == 0 {
            return Ok(std::ptr::null_mut());
        }
        unsafe {
            let array = SafeArrayCreateVector(VT_I4, 0, 3);
            if array.is_null() {
                return Err(Error::from_hresult(E_OUTOFMEMORY));
            }
            for (i, value) in [
                UiaAppendRuntimeId as i32,
                self.index as i32,
                self.serial as i32,
            ]
            .into_iter()
            .enumerate()
            {
                if let Err(error) =
                    SafeArrayPutElement(array, &(i as i32), (&value as *const i32).cast())
                {
                    let _ = SafeArrayDestroy(array);
                    return Err(error);
                }
            }
            Ok(array)
        }
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        if self.index == 0 {
            Ok(self.snapshot().frame)
        } else if self.index >= 5 {
            Ok(self.menu_control()?.rect)
        } else if self.index == 4 {
            Ok(self.pin()?.1)
        } else {
            Ok(self.bar()?.1)
        }
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> Result<()> {
        Err(unsupported())
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        self.node(0, &self.snapshot()).cast()
    }
}

impl IRawElementProviderFragmentRoot_Impl for Node_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let state = self.snapshot();
        if !state.active && state.pinned_temps.is_none() {
            return Err(unavailable());
        }
        if let Some(i) = state.menu.iter().position(|control| {
            let area = control.rect;
            (area.left..area.left + area.width).contains(&x)
                && (area.top..area.top + area.height).contains(&y)
        }) {
            return self.node(i + 5, &state).cast();
        }
        if state.performance_pin.is_some_and(|(_, area)| {
            (area.left..area.left + area.width).contains(&x)
                && (area.top..area.top + area.height).contains(&y)
        }) {
            return self.node(4, &state).cast();
        }
        let target = state
            .bars
            .iter()
            .position(|bar| {
                bar.is_some_and(|(_, area)| {
                    (area.left..area.left + area.width).contains(&x)
                        && (area.top..area.top + area.height).contains(&y)
                })
            })
            .map_or(0, |i| i + 1);
        self.node(target, &state).cast()
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        Err(unsupported())
    }
}

impl IToggleProvider_Impl for Node_Impl {
    fn Toggle(&self) -> Result<()> {
        if self.index >= 5 {
            return if matches!(
                self.menu_control()?.hit,
                Hit::Mute(_) | Hit::Panel(Action::Mute | Action::MicMute)
            ) {
                self.menu_post(-1)
            } else {
                Err(unsupported())
            };
        }
        self.pin()?;
        unsafe {
            PostMessageW(
                Some(HWND(self.hwnd as *mut _)),
                TOGGLE_PERFORMANCE,
                WPARAM(0),
                LPARAM(0),
            )
        }
    }
    fn ToggleState(&self) -> Result<ToggleState> {
        let on = if self.index >= 5 {
            let control = self.menu_control()?;
            if !matches!(
                control.hit,
                Hit::Mute(_) | Hit::Panel(Action::Mute | Action::MicMute)
            ) {
                return Err(unsupported());
            }
            control.volume.ok_or_else(unavailable)?.muted
        } else {
            self.pin()?.0
        };
        Ok(if on { ToggleState_On } else { ToggleState_Off })
    }
}

impl IRangeValueProvider_Impl for Node_Impl {
    fn SetValue(&self, value: f64) -> Result<()> {
        if !(0.0..=100.0).contains(&value) {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        if !self.bar()?.0.available {
            return Err(unsupported());
        }
        if self.index >= 5 {
            return self.menu_post((value * 1000.0).round() as isize);
        }
        let target = self.serial << 2 | self.index;
        unsafe {
            PostMessageW(
                Some(HWND(self.hwnd as *mut _)),
                SET_VOLUME,
                WPARAM(target),
                LPARAM((value * 1000.0).round() as isize),
            )
        }
    }
    fn Value(&self) -> Result<f64> {
        Ok(self.bar()?.0.level as f64 * 100.0)
    }
    fn IsReadOnly(&self) -> Result<BOOL> {
        Ok(BOOL::from(!self.bar()?.0.available))
    }
    fn Maximum(&self) -> Result<f64> {
        Ok(100.0)
    }
    fn Minimum(&self) -> Result<f64> {
        Ok(0.0)
    }
    fn LargeChange(&self) -> Result<f64> {
        Ok(10.0)
    }
    fn SmallChange(&self) -> Result<f64> {
        Ok(2.0)
    }
}

impl IInvokeProvider_Impl for Node_Impl {
    fn Invoke(&self) -> Result<()> {
        match self.menu_control()?.hit {
            Hit::Back
            | Hit::Close
            | Hit::Settings
            | Hit::Row(_)
            | Hit::Panel(_)
            | Hit::Calendar(_) => self.menu_post(-1),
            _ => Err(unsupported()),
        }
    }
}
