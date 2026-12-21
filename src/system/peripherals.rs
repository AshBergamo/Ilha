use crate::i18n::tr;
mod receivers;

use super::{bluetooth_associations, bt, BluetoothDeviceInfo};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::mpsc,
    time::{Duration, Instant},
};
use windows::{
    core::{Array, Interface, Result, GUID, HSTRING},
    Devices::Enumeration::{DeviceInformation, DeviceInformationKind},
    Foundation::IPropertyValue,
    Win32::{Foundation::HWND, UI::WindowsAndMessaging::WM_APP},
};

pub const READY: u32 = WM_APP + 58;
pub const LOW: u8 = 20;
const REFRESH: Duration = Duration::from_secs(60);
const RETRY: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Mouse,
    Keyboard,
    Audio,
    Speaker,
    Bluetooth,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Battery {
    pub id: u64,
    pub name: String,
    pub kind: Kind,
    pub percent: Option<u8>,
}

// Stable, local lookup key. Never put a Bluetooth address or an interface path in the file.
pub fn device_key(id: &str) -> u64 {
    id.bytes().fold(0xcbf29ce484222325_u64, |hash, b| {
        (hash ^ u64::from(b.to_ascii_uppercase())).wrapping_mul(0x100000001b3)
    })
}

fn category(ids: &[HSTRING]) -> Kind {
    let has = |prefix: &str| ids.iter().any(|s| s.to_string_lossy().starts_with(prefix));
    match (has("Input.Mouse"), has("Input.Keyboard")) {
        (true, false) => Kind::Mouse,
        (false, true) => Kind::Keyboard,
        (false, false) if has("Audio.Speaker") => Kind::Speaker,
        (false, false) if has("Audio.Head") => Kind::Audio,
        _ => Kind::Other,
    }
}

// Container IDs join composite device nodes, Bluetooth endpoints and profile batteries.
// Do not match on a display name: two peripherals can have the same name.
pub(super) fn containers(
    devices: &mut BTreeMap<String, BluetoothDeviceInfo>,
    include_usb: bool,
) -> Result<()> {
    let power = HSTRING::from("System.Devices.BatteryLife");
    let types = HSTRING::from("System.Devices.CategoryIds");
    let props: windows_collections::IIterable<HSTRING> = vec![power.clone(), types.clone()].into();
    let list = crate::media::wait(DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
        &HSTRING::from("System.Devices.Connected:=System.StructuredQueryType.Boolean#True AND System.Devices.LocalMachine:=System.StructuredQueryType.Boolean#False"),
        &props,DeviceInformationKind::DeviceContainer)?)?;
    for device in list {
        let (Ok(raw), Ok(bag)) = (device.Id(), device.Properties()) else {
            continue;
        };
        let Ok(id) = GUID::try_from(raw.to_string_lossy().trim_matches(['{', '}'])) else {
            continue;
        };
        if id == GUID::zeroed() {
            continue;
        }
        let key = format!("{id:?}");
        let mut ids = Array::new();
        if let Ok(value) = bag.Lookup(&types).and_then(|v| v.cast::<IPropertyValue>()) {
            let _ = value.GetStringArray(&mut ids);
        }
        if !include_usb && !devices.contains_key(&key) {
            continue;
        }
        let kind = category(&ids);
        let row = devices
            .entry(key.clone())
            .or_insert_with(|| BluetoothDeviceInfo {
                id: device_key(&key),
                kind,
                name: device.Name().unwrap_or_default().to_string_lossy(),
                connected: true,
                paired: false,
                battery: None,
                bluetooth: false,
            });
        if kind != Kind::Other {
            row.kind = kind;
        }
        if row.connected {
            row.battery = row
                .battery
                .or_else(|| bag.Lookup(&power).ok().and_then(bt::battery));
        }
    }
    Ok(())
}

fn collect(out: &mut Vec<Battery>, devices: impl IntoIterator<Item = BluetoothDeviceInfo>) {
    for device in devices {
        if device.connected
            && (device.battery.is_some() || device.bluetooth)
            && device.battery.is_none_or(|n| n <= 100)
        {
            let key = device.id;
            if let Some(known) = out.iter_mut().find(|b| b.id == key) {
                known.percent = known.percent.or(device.battery);
                continue;
            }
            let name = device.name.trim();
            out.push(Battery {
                id: key,
                name: if name.is_empty() {
                    tr("Periférico").into()
                } else {
                    name.chars().filter(|c| !c.is_control()).take(96).collect()
                },
                kind: device.kind,
                percent: device.battery,
            });
        }
    }
    out.sort_by_key(|b| (b.kind, b.percent.is_none(), b.id));
    // Keep both kinds visible when two mice and a keyboard share the desk.
    if out.first().is_some_and(|b| b.kind == Kind::Mouse) {
        if let Some(i) = out.iter().position(|b| b.kind == Kind::Keyboard) {
            out[1..=i].rotate_right(1);
        }
    }
}

pub fn read(diagnostic: bool) -> Vec<Battery> {
    let mut out = Vec::new();
    receivers::read(&mut out);
    if diagnostic {
        for b in &out {
            println!(
                "{} · {}",
                b.name,
                b.percent
                    .map_or_else(|| tr("sem leitura").to_owned(), |v| format!("{v}%"))
            );
        }
    }
    if let Ok(_apartment) = crate::media::Apartment::new() {
        let bt = bluetooth_associations(true);
        let found = bt.is_ok();
        let mut devices = bt.unwrap_or_default();
        let connected = devices.len();
        let containers = containers(&mut devices, true);
        let profiles = bt::profile_batteries(&mut devices);
        if diagnostic {
            println!(
                "Receptores associados a um contêiner · {}",
                out.iter()
                    .filter(|b| devices.values().any(|d| d.id == b.id))
                    .count()
            );
            println!(
                "Bluetooth · {found} ({connected} conectados) | contêineres · {:?} | perfis · {:?}",
                containers.map_err(|e| e.code()),
                profiles.map_err(|e| e.code())
            );
        }
        collect(&mut out, devices.into_values());
    }
    out
}

#[derive(Default)]
pub struct Watch {
    pub levels: Vec<Battery>,
    warned: BTreeSet<u64>,
    next: Option<Instant>,
    rx: Option<mpsc::Receiver<Vec<Battery>>>,
    discard: bool,
    last: Option<Instant>,
}

impl Watch {
    pub(crate) fn accept(&mut self, levels: Vec<Battery>) -> bool {
        // Only a confirmed recovery rearms the warning, even across sleep or reconnection.
        for device in &levels {
            if matches!(device.percent, Some(LOW..=100)) {
                self.warned.remove(&device.id);
            }
        }
        let changed = self.levels != levels;
        self.levels = levels;
        self.last = Some(Instant::now());
        self.next = None;
        changed
    }

    pub fn next_low(&self) -> Option<(&Battery, u8)> {
        if self.rx.is_some() || self.next.is_some() || self.last?.elapsed() >= REFRESH {
            return None;
        }
        self.levels
            .iter()
            .filter_map(|b| {
                let n = b.percent?;
                (n < LOW && !self.warned.contains(&b.id)).then_some((b, n))
            })
            .min_by_key(|(_, n)| *n)
    }

    pub fn warned(&mut self, id: u64) {
        self.warned.insert(id);
    }

    pub fn invalidate(&mut self) {
        self.discard = self.rx.is_some();
        // USB arrival produces a burst of notifications. Only start one worker after it.
        self.next = Some(Instant::now() + Duration::from_millis(400));
    }

    pub fn resume(&mut self) {
        self.discard = self.rx.is_some();
        self.next = None;
        self.last = None;
    }

    fn due(&self, visible: bool) -> bool {
        if let Some(at) = self.next {
            return Instant::now() >= at;
        }
        self.last.is_none_or(|t| {
            let elapsed = t.elapsed();
            elapsed >= REFRESH
                || (visible
                    && elapsed >= RETRY
                    && self.levels.iter().any(|b| {
                        b.percent.is_none() && matches!(b.kind, Kind::Mouse | Kind::Keyboard)
                    }))
        })
    }

    pub fn update(&mut self, hwnd: HWND, visible: bool) -> bool {
        let mut changed = false;
        if let Some(rx) = &self.rx {
            let reply = match rx.try_recv() {
                Ok(levels) => levels,
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => Vec::new(),
            };
            self.rx = None;
            if !self.discard {
                changed = self.accept(reply);
            }
            self.discard = false;
        }
        if hwnd.0.is_null() || !self.due(visible) {
            return changed;
        }
        // Retire old readings on resume or after a prolonged interruption.
        if self.last.is_none_or(|t| t.elapsed() > REFRESH * 2) {
            changed |= !self.levels.is_empty();
            self.levels.clear();
        }
        let (tx, rx) = mpsc::channel();
        let window = hwnd.0 as usize;
        self.next = Some(Instant::now() + REFRESH);
        if std::thread::Builder::new()
            .name("ilha-baterias".into())
            .spawn(move || {
                if tx.send(read(false)).is_ok() {
                    super::wake(window, READY)
                }
            })
            .is_ok()
        {
            self.rx = Some(rx);
        } else {
            changed |= !self.levels.is_empty();
            self.levels.clear();
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Leitura real em desktop isolado, requer um periférico conectado"]
    fn compact_watch_receives_device_reading() {
        use windows::Win32::UI::WindowsAndMessaging::{
            DestroyWindow, PeekMessageW, MSG, PM_REMOVE,
        };
        crate::diagnostics::isolated(|| unsafe {
            let hwnd = crate::app::create_window()?;
            let mut watch = Watch::default();
            assert!(!watch.update(hwnd, false));
            assert!(watch.rx.is_some());
            let start = Instant::now();
            while !PeekMessageW(&mut MSG::default(), Some(hwnd), READY, READY, PM_REMOVE).as_bool()
            {
                assert!(start.elapsed() < Duration::from_secs(15));
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(watch.update(hwnd, false));
            assert!(!watch.levels.is_empty());
            assert!(!watch.update(hwnd, false));
            assert!(watch.rx.is_none());
            println!(
                "Leitura recolhida · {} periféricos, sem consulta repetida",
                watch.levels.len()
            );
            DestroyWindow(hwnd)
        })
        .unwrap();
    }

    #[test]
    fn one_warning_per_device_until_confirmed_recovery() {
        let mut w = Watch::default();
        let mouse = |percent| Battery {
            id: 1,
            kind: Kind::Mouse,
            name: "Teste".into(),
            percent,
        };
        let keys = |percent| Battery {
            id: 2,
            kind: Kind::Keyboard,
            name: "Teste".into(),
            percent,
        };
        w.accept(vec![mouse(Some(20)), keys(None)]);
        assert!(w.next_low().is_none());
        w.accept(vec![mouse(Some(19)), keys(Some(0))]);
        assert_eq!(w.next_low().map(|(d, n)| (d.id, n)), Some((2, 0)));
        w.warned(2);
        assert_eq!(w.next_low().map(|(d, n)| (d.id, n)), Some((1, 19)));
        w.warned(1);
        for levels in [
            vec![mouse(None)],
            vec![],
            vec![keys(Some(4)), mouse(Some(8))],
        ] {
            w.accept(levels);
            assert!(w.next_low().is_none());
        }
        w.accept(vec![mouse(Some(20))]);
        w.accept(vec![keys(Some(9)), mouse(Some(15))]);
        assert_eq!(w.next_low().unwrap().0.id, 1);
        w.invalidate();
        assert!(w.next_low().is_none());
        w.accept(vec![mouse(Some(15))]);
        w.last = Some(Instant::now() - REFRESH);
        assert!(w.next_low().is_none());
        w.resume();
        assert!(w.next_low().is_none());
    }

    #[test]
    fn connected_only_and_no_guess_from_the_name() {
        let device = |id, connected, battery| BluetoothDeviceInfo {
            id,
            kind: if id == 2 {
                Kind::Mouse
            } else {
                Kind::Bluetooth
            },
            name: "Teste".into(),
            connected,
            paired: true,
            battery,
            bluetooth: id != 6,
        };
        let mut readings = Vec::new();
        collect(
            &mut readings,
            [
                device(1, true, Some(100)),
                device(2, true, Some(0)),
                device(3, false, Some(84)),
                device(4, true, None),
                device(5, true, Some(101)),
                device(6, true, None),
            ],
        );
        assert_eq!(readings.len(), 3);
        assert_eq!(readings[2].percent, None);
        assert_eq!(readings[2].id, 4);
        assert_eq!(readings[0].percent, Some(0));
        assert_eq!(readings[1].kind, Kind::Bluetooth);
        let keys = [
            HSTRING::from("Input.Keyboard"),
            HSTRING::from("Input.Mouse"),
        ];
        assert_eq!(category(&keys), Kind::Other);
        assert_eq!(category(&keys[..1]), Kind::Keyboard);
        assert_eq!(category(&[HSTRING::from("Audio.Headphone")]), Kind::Audio);
        assert_eq!(category(&[HSTRING::from("Audio.Speakers")]), Kind::Speaker);
    }

    #[test]
    fn background_refresh_and_stale_worker_cannot_restore_removed_device() {
        let mut w = Watch::default();
        assert!(w.due(false));
        let (tx, rx) = mpsc::channel();
        w.rx = Some(rx);
        w.invalidate();
        tx.send(vec![Battery {
            id: 1,
            name: "Teste".into(),
            kind: Kind::Other,
            percent: Some(87),
        }])
        .unwrap();
        assert!(!w.update(HWND::default(), true));
        assert!(w.levels.is_empty() && w.rx.is_none());
    }

    #[test]
    fn windows_percentage_joins_the_receiver_instead_of_duplicating_it() {
        let mut levels = vec![
            Battery {
                id: device_key("one"),
                name: "RS7".into(),
                kind: Kind::Mouse,
                percent: Some(80),
            },
            Battery {
                id: device_key("two"),
                name: "K552".into(),
                kind: Kind::Keyboard,
                percent: None,
            },
        ];
        let device = |key, battery| BluetoothDeviceInfo {
            id: device_key(key),
            kind: Kind::Mouse,
            name: "Test".into(),
            connected: true,
            paired: false,
            battery: Some(battery),
            bluetooth: false,
        };
        collect(
            &mut levels,
            [device("ONE", 90), device("two", 82), device("third", 52)],
        );
        assert_eq!(levels.len(), 3);
        assert_eq!(levels[1].kind, Kind::Keyboard);
        assert_eq!(levels[1].percent, Some(82));
        assert!(levels
            .iter()
            .any(|b| b.name == "RS7" && b.percent == Some(80)));
    }

    #[test]
    fn cache_avoids_reopening_devices_for_each_paint() {
        let mut w = Watch::default();
        let (tx, rx) = mpsc::channel();
        w.rx = Some(rx);
        tx.send(vec![Battery {
            id: 1,
            name: "K552".into(),
            kind: Kind::Keyboard,
            percent: None,
        }])
        .unwrap();
        assert!(w.update(HWND::default(), true));
        assert!(!w.due(true) && !w.due(false));
        for _ in 0..30 {
            assert!(!w.update(HWND(1 as _), true));
            assert!(w.rx.is_none());
        }
        w.last = Some(Instant::now() - RETRY);
        assert!(w.due(true) && !w.due(false));
        w.last = Some(Instant::now() - REFRESH);
        assert!(w.due(false));
    }
}
