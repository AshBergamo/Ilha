use crate::i18n::tr;
pub mod bt;
pub mod mic;
pub mod peripherals;
pub mod traffic;
use crate::model::{Connections, Network, RadioStatus, Volume};
use crate::submenu::DeviceIcon;
use std::{collections::BTreeMap, sync::mpsc};
use windows::Devices::{
    Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice},
    Enumeration::{DeviceInformation, DeviceInformationKind},
};
use windows::{
    core::{
        implement, Error, IInspectable, Interface, Result, GUID, HRESULT, HSTRING, PCWSTR, PWSTR,
    },
    Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState},
    Foundation::TypedEventHandler,
    Networking::Connectivity::{
        ConnectionProfile, NetworkConnectivityLevel as Level, NetworkInformation,
        NetworkStatusChangedEventHandler,
    },
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Foundation::{E_FAIL, HWND, LPARAM, PROPERTYKEY, WPARAM},
        Media::Audio::{Endpoints::*, *},
        System::Com::{
            CoCreateInstance, CoTaskMemFree,
            StructuredStorage::{PropVariantClear, PropVariantToStringAlloc, PropVariantToUInt32},
            CLSCTX_ALL, CLSCTX_INPROC_SERVER, STGM_READ,
        },
        UI::WindowsAndMessaging::PostMessageW,
    },
};

pub const DEVICE_CHANGED: u32 = 0x8004;
pub const VOLUME_CHANGED: u32 = 0x8005;
pub const NETWORK_CHANGED: u32 = 0x8006;
pub const RADIOS_CHANGED: u32 = 0x8008;
pub const SESSIONS_CHANGED: u32 = 0x8009;
pub const SESSION_LEVEL_CHANGED: u32 = 0x800a;
pub const BLUETOOTH_LIST: u32 = 0x800b;
pub(crate) const ISLAND_VOLUME: GUID = GUID::from_u128(0xa68cf3c3_e8b8_4f6b_8573_f1b58e7fcc80);

pub(crate) fn wake(hwnd: usize, msg: u32) {
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(0), LPARAM(0));
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeEvent(usize);

impl IAudioEndpointVolumeCallback_Impl for VolumeEvent_Impl {
    fn OnNotify(&self, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        if unsafe { data.as_ref() }.is_some_and(|event| event.guidEventContext != ISLAND_VOLUME) {
            wake(self.0, VOLUME_CHANGED);
        }
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceEvent(usize);

impl IMMNotificationClient_Impl for DeviceEvent_Impl {
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
        if (flow == eRender || flow == eCapture) && role == eMultimedia {
            wake(self.0, DEVICE_CHANGED);
        }
        Ok(())
    }

    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        wake(self.0, DEVICE_CHANGED);
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        wake(self.0, DEVICE_CHANGED);
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        wake(self.0, DEVICE_CHANGED);
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, key: &PROPERTYKEY) -> Result<()> {
        if *key == PKEY_Device_FriendlyName {
            wake(self.0, DEVICE_CHANGED);
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct Endpoint {
    id: String,
    control: Option<IAudioEndpointVolume>,
    pub name: String,
}

impl Endpoint {
    pub fn read(&self) -> Volume {
        let read = || unsafe {
            let control = self.control.as_ref()?;
            Some(Volume {
                level: control.GetMasterVolumeLevelScalar().ok()?.clamp(0.0, 1.0),
                muted: control.GetMute().ok()?.as_bool(),
                available: true,
            })
        };
        read().unwrap_or_default()
    }

    pub fn level(&self, level: f32) -> Result<()> {
        unsafe {
            self.control
                .as_ref()
                .ok_or_else(|| Error::from_hresult(E_FAIL))?
                .SetMasterVolumeLevelScalar(level, &ISLAND_VOLUME)
        }
    }

    pub fn mute(&self, muted: bool) -> Result<()> {
        unsafe {
            self.control
                .as_ref()
                .ok_or_else(|| Error::from_hresult(E_FAIL))?
                .SetMute(muted, &ISLAND_VOLUME)
        }
    }
}

pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub selected: bool,
    pub icon: DeviceIcon,
}

pub struct Audio {
    enumerator: IMMDeviceEnumerator,
    default_event: IMMNotificationClient,
    volume_event: IAudioEndpointVolumeCallback,
    pub output: Endpoint,
    pub input: Endpoint,
}

impl Audio {
    pub fn new(hwnd: HWND) -> Result<Self> {
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)?;
            let default_event: IMMNotificationClient = DeviceEvent(hwnd.0 as usize).into();
            let volume_event: IAudioEndpointVolumeCallback = VolumeEvent(hwnd.0 as usize).into();
            enumerator.RegisterEndpointNotificationCallback(&default_event)?;
            let mut audio = Self {
                enumerator,
                default_event,
                volume_event,
                output: Endpoint::default(),
                input: Endpoint::default(),
            };
            audio.reconnect();
            Ok(audio)
        }
    }

    pub fn reconnect(&mut self) {
        unsafe {
            for (flow, slot) in [(eRender, &mut self.output), (eCapture, &mut self.input)] {
                if let Some(old) = slot.control.take() {
                    let _ = old.UnregisterControlChangeNotify(&self.volume_event);
                }
                *slot = Endpoint::default();
                if let Ok(device) = self.enumerator.GetDefaultAudioEndpoint(flow, eMultimedia) {
                    slot.id = device
                        .GetId()
                        .ok()
                        .and_then(|id| owned_string(id).ok())
                        .unwrap_or_default();
                    slot.name = endpoint_name(&device).unwrap_or_default();
                    slot.control = device
                        .Activate::<IAudioEndpointVolume>(CLSCTX_INPROC_SERVER, None)
                        .ok();
                    if let Some(control) = &slot.control {
                        if let Err(error) = control.RegisterControlChangeNotify(&self.volume_event)
                        {
                            eprintln!("Callback de volume: {error}");
                        }
                    }
                }
            }
        }
    }

    pub fn devices(&self, input: bool) -> Result<Vec<AudioDevice>> {
        let (flow, current) = if input {
            (eCapture, &self.input)
        } else {
            (eRender, &self.output)
        };
        unsafe {
            let list = self
                .enumerator
                .EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
            let mut devices = Vec::new();
            for index in 0..list.GetCount()? {
                let device = list.Item(index)?;
                let id = owned_string(device.GetId()?)?;
                let name =
                    endpoint_name(&device).unwrap_or_else(|_| tr("Dispositivo de áudio").into());
                let selected = id == current.id;
                let icon = endpoint_icon(&device, input);
                devices.push(AudioDevice {
                    id,
                    name,
                    selected,
                    icon,
                });
            }
            Ok(devices)
        }
    }

    pub fn select(&mut self, input: bool, id: &str) -> Result<()> {
        if !self.devices(input)?.iter().any(|device| device.id == id) {
            return Err(Error::new(
                E_FAIL,
                tr("O dispositivo de áudio já não está disponível."),
            ));
        }
        // shortcut: PolicyConfig is undocumented. Fall back to Sound Settings if it fails.
        unsafe {
            let policy: PolicyConfig = CoCreateInstance(&POLICY_CLIENT, None, CLSCTX_ALL)?;
            let wide = HSTRING::from(id);
            (Interface::vtable(&policy).set_default)(
                Interface::as_raw(&policy),
                PCWSTR(wide.as_ptr()),
                eMultimedia,
            )
            .ok()?;
        }
        self.reconnect();
        let endpoint = if input { &self.input } else { &self.output };
        if endpoint.id == id {
            Ok(())
        } else {
            Err(Error::new(
                E_FAIL,
                tr("O Windows ainda não confirmou o dispositivo padrão de multimídia."),
            ))
        }
    }

    pub fn render_devices(&self) -> Result<Vec<IMMDevice>> {
        unsafe {
            let list = self
                .enumerator
                .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            (0..list.GetCount()?).map(|i| list.Item(i)).collect()
        }
    }
}

windows_core::imp::define_interface!(
    PolicyConfig,
    PolicyConfigVtbl,
    0xf8679f50_850a_41cf_9c72_430f290290c8
);
#[repr(C)]
pub struct PolicyConfigVtbl {
    base: windows_core::IUnknown_Vtbl,
    methods_before_default_endpoint: [usize; 10],
    set_default: unsafe extern "system" fn(*mut std::ffi::c_void, PCWSTR, ERole) -> HRESULT,
}
const POLICY_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

pub(crate) unsafe fn owned_string(value: PWSTR) -> Result<String> {
    if value.is_null() {
        return Ok(String::new());
    }
    let text = value.to_string();
    CoTaskMemFree(Some(value.0.cast()));
    Ok(text?)
}

unsafe fn endpoint_icon(device: &IMMDevice, input: bool) -> DeviceIcon {
    let form = device
        .OpenPropertyStore(STGM_READ)
        .and_then(|properties| properties.GetValue(&PKEY_AudioEndpoint_FormFactor))
        .and_then(|mut value| {
            let raw = PropVariantToUInt32(&value);
            let _ = PropVariantClear(&mut value);
            raw
        })
        .map(|raw| EndpointFormFactor(raw as i32));
    match form {
        Ok(kind) if [Headset, Headphones, Handset].contains(&kind) => DeviceIcon::Headphones,
        Ok(kind) if kind == DigitalAudioDisplayDevice => DeviceIcon::Display,
        Ok(kind) if kind == Microphone => DeviceIcon::Mic,
        _ if input => DeviceIcon::Mic,
        _ => DeviceIcon::Speaker,
    }
}

pub(crate) unsafe fn endpoint_name(device: &IMMDevice) -> Result<String> {
    let store = device.OpenPropertyStore(STGM_READ)?;
    let mut value = store.GetValue(&PKEY_Device_FriendlyName)?;
    let name = PropVariantToStringAlloc(&value);
    let _ = PropVariantClear(&mut value);
    owned_string(name?)
}

impl Drop for Audio {
    fn drop(&mut self) {
        unsafe {
            for endpoint in [self.output.control.take(), self.input.control.take()]
                .into_iter()
                .flatten()
            {
                let _ = endpoint.UnregisterControlChangeNotify(&self.volume_event);
            }
            let _ = self
                .enumerator
                .UnregisterEndpointNotificationCallback(&self.default_event);
        }
    }
}

pub struct NetworkWatch(i64);

impl NetworkWatch {
    pub fn new(hwnd: HWND) -> Result<Self> {
        let hwnd = hwnd.0 as usize;
        NetworkInformation::NetworkStatusChanged(&NetworkStatusChangedEventHandler::new(
            move |_| {
                wake(hwnd, NETWORK_CHANGED);
                Ok(())
            },
        ))
        .map(Self)
    }
}

impl Drop for NetworkWatch {
    fn drop(&mut self) {
        let _ = NetworkInformation::RemoveNetworkStatusChanged(self.0);
    }
}

pub struct RadioWatch {
    pending: mpsc::Receiver<Result<Vec<Radio>>>,
    radios: Vec<(Radio, Option<i64>)>,
    commands: mpsc::Receiver<(RadioKind, Result<bool>)>,
    send: mpsc::Sender<(RadioKind, Result<bool>)>,
    busy: Vec<RadioKind>,
}

impl RadioWatch {
    pub fn new(hwnd: HWND) -> Result<Self> {
        let (tx, pending) = mpsc::channel();
        let (send, commands) = mpsc::channel();
        let hwnd = hwnd.0 as usize;
        Radio::GetRadiosAsync()?.when(move |result| {
            let radios =
                result.and_then(|list| (0..list.Size()?).map(|index| list.GetAt(index)).collect());
            if tx.send(radios).is_ok() {
                wake(hwnd, RADIOS_CHANGED);
            }
        })?;
        Ok(Self {
            pending,
            radios: Vec::new(),
            commands,
            send,
            busy: Vec::new(),
        })
    }

    pub fn update(&mut self, hwnd: HWND) -> Option<bool> {
        let mut failed = None;
        for (kind, result) in self.commands.try_iter() {
            self.busy.retain(|pending| *pending != kind);
            if !result.is_ok_and(|confirmed| confirmed) {
                failed = Some(kind == RadioKind::WiFi);
            }
        }
        let Ok(result) = self.pending.try_recv() else {
            return failed;
        };
        let radios = match result {
            Ok(radios) => radios,
            Err(error) => {
                eprintln!("Consulta de rádios: {error}");
                return failed;
            }
        };
        let hwnd = hwnd.0 as usize;
        for radio in radios {
            let token = radio
                .StateChanged(&TypedEventHandler::<Radio, IInspectable>::new(
                    move |_, _| {
                        wake(hwnd, RADIOS_CHANGED);
                        Ok(())
                    },
                ))
                .ok();
            self.radios.push((radio, token));
        }
        failed
    }

    fn changeable_radio(&self, kind: RadioKind) -> Option<&Radio> {
        let mut radios = self.radios.iter().filter_map(|(radio, _)| {
            (radio.Kind() == Ok(kind)
                && matches!(radio.State(), Ok(RadioState::On | RadioState::Off)))
            .then_some(radio)
        });
        let radio = radios.next()?;
        radios.next().is_none().then_some(radio)
    }

    pub fn can_toggle(&self, wifi: bool) -> bool {
        let kind = if wifi {
            RadioKind::WiFi
        } else {
            RadioKind::Bluetooth
        };
        self.changeable_radio(kind).is_some() && !self.busy.contains(&kind)
    }

    pub fn toggle(&mut self, wifi: bool, hwnd: HWND) -> Result<()> {
        let kind = if wifi {
            RadioKind::WiFi
        } else {
            RadioKind::Bluetooth
        };
        if self.busy.contains(&kind) {
            return Ok(());
        }
        let radio = self.changeable_radio(kind).ok_or_else(|| {
            Error::new(
                E_FAIL,
                tr("O Windows não expôs um rádio individual que possa ser alterado."),
            )
        })?;
        let target = if radio.State()? == RadioState::On {
            RadioState::Off
        } else {
            RadioState::On
        };
        let radio = radio.clone();
        let sender = self.send.clone();
        let target_window = hwnd.0 as usize;
        let access = Radio::RequestAccessAsync()?;
        access.when(move |access| {
            let complete = {
                let sender = sender.clone();
                move |value| {
                    let _ = sender.send((kind, value));
                    wake(target_window, RADIOS_CHANGED);
                }
            };
            let result = access.and_then(|access| {
                if access != RadioAccessStatus::Allowed {
                    return Err(Error::new(E_FAIL, tr("O Windows recusou acesso ao rádio.")));
                }
                radio.SetStateAsync(target)
            });
            match result {
                Ok(operation) => {
                    let completed = complete.clone();
                    if let Err(error) = operation.when(move |result| {
                        // StateChanged and a fresh read decide which state to display.
                        completed(
                            result.map(|permission| permission == RadioAccessStatus::Allowed),
                        );
                    }) {
                        complete(Err(error));
                    }
                }
                Err(error) => complete(Err(error)),
            }
        })?;
        self.busy.push(kind);
        Ok(())
    }

    pub fn states(&self) -> Connections {
        radio_states(self.radios.iter().map(|(radio, _)| radio))
    }
}

impl Drop for RadioWatch {
    fn drop(&mut self) {
        for (radio, token) in &self.radios {
            if let Some(token) = token {
                let _ = radio.RemoveStateChanged(*token);
            }
        }
    }
}

pub fn radio_states<'a>(radios: impl IntoIterator<Item = &'a Radio>) -> Connections {
    let mut states = Connections::default();
    for radio in radios {
        let status = match radio.Kind() {
            Ok(RadioKind::WiFi) => &mut states.wifi,
            Ok(RadioKind::Bluetooth) => &mut states.bluetooth,
            _ => continue,
        };
        match radio.State() {
            Ok(RadioState::On) => *status = RadioStatus::On,
            Ok(RadioState::Off)
                if matches!(*status, RadioStatus::Unknown | RadioStatus::Disabled) =>
            {
                *status = RadioStatus::Off;
            }
            Ok(RadioState::Disabled) if *status == RadioStatus::Unknown => {
                *status = RadioStatus::Disabled
            }
            _ => {}
        }
    }
    states
}

fn connected_wifi() -> Option<ConnectionProfile> {
    let wlan_active = |profile: &ConnectionProfile| {
        profile.IsWlanConnectionProfile().unwrap_or(false)
            && profile
                .GetNetworkConnectivityLevel()
                .is_ok_and(|level| level != Level::None)
    };
    NetworkInformation::GetInternetConnectionProfile()
        .ok()
        .filter(wlan_active)
        .or_else(|| {
            let profiles = NetworkInformation::GetConnectionProfiles().ok()?;
            (0..profiles.Size().ok()?)
                .filter_map(|index| profiles.GetAt(index).ok())
                .find(wlan_active)
        })
}

pub fn wifi_connected() -> bool {
    connected_wifi().is_some()
}

pub fn wifi_name() -> Option<String> {
    let name = connected_wifi()?
        .WlanConnectionProfileDetails()
        .ok()?
        .GetConnectedSsid()
        .ok()?;
    (!name.is_empty()).then(|| name.to_string_lossy())
}

pub struct BluetoothDeviceInfo {
    pub bluetooth: bool,
    pub id: u64,
    pub kind: peripherals::Kind,
    pub name: String,
    pub connected: bool,
    pub paired: bool,
    pub battery: Option<u8>,
}

fn bluetooth_associations(only_connected: bool) -> Result<BTreeMap<String, BluetoothDeviceInfo>> {
    // Query existing associations only, including connected unpaired Classic and LE endpoints.
    let selectors = [
        BluetoothDevice::GetDeviceSelectorFromPairingState(true),
        BluetoothDevice::GetDeviceSelectorFromConnectionStatus(
            BluetoothConnectionStatus::Connected,
        ),
        BluetoothLEDevice::GetDeviceSelectorFromPairingState(true),
        BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(
            BluetoothConnectionStatus::Connected,
        ),
    ];
    let connected = HSTRING::from("System.Devices.Aep.IsConnected");
    let container = HSTRING::from("System.Devices.Aep.ContainerId");
    let power = HSTRING::from("System.Devices.BatteryLife");
    let mut devices: BTreeMap<String, BluetoothDeviceInfo> = BTreeMap::new();
    let mut last_error = None;
    let mut complete = 0;
    for (index, selector) in selectors.into_iter().enumerate() {
        if only_connected && index % 2 == 0 {
            continue;
        }
        let list = match selector.and_then(|selector| {
            let props: windows_collections::IIterable<HSTRING> =
                vec![connected.clone(), container.clone(), power.clone()].into();
            crate::media::wait(
                DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
                    &selector,
                    &props,
                    DeviceInformationKind::AssociationEndpoint,
                )?,
            )
        }) {
            Ok(list) => list,
            Err(error) => {
                last_error = Some(error);
                continue;
            }
        };
        complete += 1;
        for device in list {
            let Ok(id) = device.Id() else {
                continue;
            };
            let properties = device.Properties();
            let container_id = properties
                .as_ref()
                .ok()
                .and_then(|p| p.Lookup(&container).ok())
                .and_then(bt::container_id);
            let key = container_id.map_or_else(|| id.to_string_lossy(), |guid| format!("{guid:?}"));
            let name = device
                .Name()
                .ok()
                .filter(|name| !name.is_empty())
                .map_or_else(
                    || tr("Dispositivo Bluetooth").into(),
                    |name| name.to_string_lossy(),
                );
            let is_connected = index % 2 == 1
                || properties
                    .as_ref()
                    .ok()
                    .and_then(|p| p.Lookup(&connected).ok())
                    .and_then(|p| {
                        p.cast::<windows::Foundation::IPropertyValue>()
                            .ok()?
                            .GetBoolean()
                            .ok()
                    })
                    .unwrap_or(false);
            let is_paired = index % 2 == 0
                || device
                    .Pairing()
                    .and_then(|pairing| pairing.IsPaired())
                    .unwrap_or(false);
            let row = devices
                .entry(key.clone())
                .or_insert_with(|| BluetoothDeviceInfo {
                    id: peripherals::device_key(&key),
                    kind: peripherals::Kind::Bluetooth,
                    bluetooth: true,
                    name,
                    connected: false,
                    paired: false,
                    battery: None,
                });
            row.connected |= is_connected;
            row.paired |= is_paired;
            if is_connected {
                row.battery = row.battery.or_else(|| {
                    properties
                        .as_ref()
                        .ok()?
                        .Lookup(&power)
                        .ok()
                        .and_then(bt::battery)
                });
            }
        }
    }
    if complete == 0 || (last_error.is_some() && devices.is_empty()) {
        return Err(last_error.unwrap_or_else(|| Error::from_hresult(E_FAIL)));
    }
    Ok(devices)
}

pub fn bluetooth_devices() -> Result<Vec<BluetoothDeviceInfo>> {
    let mut devices = bluetooth_associations(false)?;
    let _ = peripherals::containers(&mut devices, false);
    // An unsupported profile property must not hide the Bluetooth device list.
    let _ = bt::profile_batteries(&mut devices);
    let mut devices: Vec<_> = devices.into_values().collect();
    devices.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(devices)
}

pub fn network() -> Network {
    let selected = NetworkInformation::GetInternetConnectionProfile()
        .ok()
        .and_then(|profile| {
            let level = profile.GetNetworkConnectivityLevel().ok()?;
            (level != Level::None).then_some((profile, level))
        });
    let (profile, level) = match selected {
        Some(pair) => pair,
        None => {
            let Ok(profiles) = NetworkInformation::GetConnectionProfiles() else {
                return Network::Unavailable;
            };
            let best: Option<(ConnectionProfile, Level)> = (0..profiles.Size().unwrap_or(0))
                .filter_map(|i| {
                    let profile = profiles.GetAt(i).ok()?;
                    let level = profile.GetNetworkConnectivityLevel().ok()?;
                    (level != Level::None).then_some((profile, level))
                })
                .max_by_key(|(_, level)| level.0);
            let Some(pair) = best else {
                return Network::Disconnected;
            };
            pair
        }
    };
    let internet = level == Level::InternetAccess;
    let kind = profile
        .NetworkAdapter()
        .and_then(|adapter| adapter.IanaInterfaceType())
        .ok();
    if profile.IsWlanConnectionProfile().unwrap_or(false) || kind == Some(71) {
        Network::Wifi(internet)
    } else if kind == Some(6) {
        Network::Ethernet(internet)
    } else {
        Network::Other(internet)
    }
}
