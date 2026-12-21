use super::*;
use crate::i18n::tr;
use std::collections::{BTreeMap, HashMap};
use windows::Devices::Enumeration::{DeviceInformationUpdate, DeviceWatcher};
pub const BT_CHANGE: u32 = 0x8026;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Headset {
    pub id: u64,
    pub name: String,
    pub battery: Option<u8>,
}
struct Device {
    key: String,
    info: Headset,
}
enum Event {
    Add(String, Device),
    Remove(String),
    Battery(String, Option<u8>),
    Ready,
}
pub(super) fn container_id(value: IInspectable) -> Option<GUID> {
    value
        .cast::<windows::Foundation::IPropertyValue>()
        .ok()?
        .GetGuid()
        .ok()
        .filter(|v| *v != GUID::zeroed())
}
pub(super) fn battery(value: IInspectable) -> Option<u8> {
    let v = value.cast::<windows::Foundation::IPropertyValue>().ok()?;
    v.GetUInt8()
        .ok()
        .or_else(|| v.GetUInt32().ok()?.try_into().ok())
        .filter(|n| *n <= 100)
}

fn profile_selector(devices: &BTreeMap<String, BluetoothDeviceInfo>) -> Option<HSTRING> {
    let ids: Vec<_> = devices
        .iter()
        .filter(|(_, d)| d.connected && d.battery.is_none())
        .filter_map(|(key, _)| GUID::try_from(key.as_str()).ok())
        .map(|id| format!("System.Devices.ContainerId:=\"{{{id:?}}}\""))
        .collect();
    (!ids.is_empty()).then(|| {
        HSTRING::from(format!(
            "System.Devices.Present:=System.StructuredQueryType.Boolean#True AND ({})",
            ids.join(" OR ")
        ))
    })
}

// Some Bluetooth drivers expose the percentage only on the underlying profile node.
// Read the local property bag once per menu query, without connecting to a peripheral.
pub(super) fn profile_batteries(devices: &mut BTreeMap<String, BluetoothDeviceInfo>) -> Result<()> {
    let Some(selector) = profile_selector(devices) else {
        return Ok(());
    };
    let cid = HSTRING::from("System.Devices.ContainerId");
    let power = HSTRING::from("System.Devices.BatteryLife");
    let profile = HSTRING::from("{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2");
    let props: windows_collections::IIterable<HSTRING> =
        vec![cid.clone(), power.clone(), profile.clone()].into();
    let list = crate::media::wait(
        DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
            &selector,
            &props,
            DeviceInformationKind::Device,
        )?,
    )?;
    for props in list.into_iter().filter_map(|d| d.Properties().ok()) {
        let Some(id) = props.Lookup(&cid).ok().and_then(container_id) else {
            continue;
        };
        if let Some(d) = devices
            .get_mut(&format!("{id:?}"))
            .filter(|d| d.connected && d.battery.is_none())
        {
            d.battery = [&power, &profile]
                .into_iter()
                .find_map(|k| props.Lookup(k).ok().and_then(battery));
        }
    }
    Ok(())
}

fn watch(selector: HSTRING, send: mpsc::Sender<Event>, hwnd: usize) -> Result<DeviceWatcher> {
    let cid = HSTRING::from("System.Devices.Aep.ContainerId");
    let power = HSTRING::from("System.Devices.BatteryLife");
    let props: windows_collections::IIterable<HSTRING> = vec![cid.clone(), power.clone()].into();
    let watcher = DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(
        &selector,
        &props,
        DeviceInformationKind::AssociationEndpoint,
    )?;
    let notify = move |event| {
        if send.send(event).is_ok() {
            wake(hwnd, BT_CHANGE)
        }
    };
    let add = notify.clone();
    let bat = power.clone();
    watcher.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(
        move |_, d| {
            if let Some(d) = d.as_ref() {
                let id = d.Id()?.to_string_lossy();
                let props = d.Properties()?;
                let key = props
                    .Lookup(&cid)
                    .ok()
                    .and_then(container_id)
                    .map_or_else(|| id.clone(), |v| format!("{v:?}"));
                let mut name = d.Name()?.to_string_lossy();
                if name.trim().is_empty() {
                    name = tr("Dispositivo Bluetooth").into()
                }
                let battery = props.Lookup(&bat).ok().and_then(battery);
                add(Event::Add(
                    id,
                    Device {
                        info: Headset {
                            id: peripherals::device_key(&key),
                            name,
                            battery,
                        },
                        key,
                    },
                ));
            }
            Ok(())
        },
    ))?;
    let update = notify.clone();
    watcher.Updated(
        &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, d| {
            if let Some(d) = d.as_ref() {
                let props = d.Properties()?;
                if props.HasKey(&power)? {
                    update(Event::Battery(
                        d.Id()?.to_string_lossy(),
                        props.Lookup(&power).ok().and_then(battery),
                    ))
                }
            }
            Ok(())
        }),
    )?;
    let remove = notify.clone();
    watcher.Removed(
        &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, d| {
            if let Some(d) = d.as_ref() {
                remove(Event::Remove(d.Id()?.to_string_lossy()))
            }
            Ok(())
        }),
    )?;
    watcher.EnumerationCompleted(&TypedEventHandler::<DeviceWatcher, IInspectable>::new(
        move |_, _| {
            notify(Event::Ready);
            Ok(())
        },
    ))?;
    watcher.Start()?;
    Ok(watcher)
}
#[derive(Default)]
struct Links {
    endpoints: HashMap<String, Device>,
    previous: BTreeMap<String, Headset>,
    waiting: usize,
}
impl Links {
    fn apply(&mut self, e: Event) {
        match e {
            Event::Add(id, d) => {
                self.endpoints.insert(id, d);
            }
            Event::Battery(id, v) => {
                if let Some(d) = self.endpoints.get_mut(&id) {
                    d.info.battery = v
                }
            }
            Event::Remove(id) => {
                self.endpoints.remove(&id);
            }
            Event::Ready => {
                self.waiting = self.waiting.saturating_sub(1);
                if self.waiting == 0 {
                    self.previous = self.group()
                }
            }
        }
    }
    fn group(&self) -> BTreeMap<String, Headset> {
        let mut grouped = BTreeMap::<String, Headset>::new();
        for d in self.endpoints.values() {
            let h = grouped
                .entry(d.key.clone())
                .or_insert_with(|| d.info.clone());
            h.battery = h.battery.or(d.info.battery);
        }
        grouped
    }
    fn changes(&mut self) -> Vec<(Headset, bool)> {
        if self.waiting > 0 {
            return vec![];
        }
        let curr = self.group();
        let mut out = Vec::new();
        for (id, d) in &self.previous {
            if !curr.contains_key(id) {
                out.push((d.clone(), false))
            }
        }
        for (id, d) in &curr {
            if !self.previous.contains_key(id) {
                out.push((d.clone(), true))
            }
        }
        self.previous = curr;
        out
    }
}
pub struct Watch {
    watchers: Vec<DeviceWatcher>,
    events: mpsc::Receiver<Event>,
    links: Links,
}
impl Watch {
    pub fn start(hwnd: HWND) -> Self {
        let (tx, rx) = mpsc::channel();
        let connected = BluetoothConnectionStatus::Connected;
        let watchers: Vec<_> = [
            BluetoothDevice::GetDeviceSelectorFromConnectionStatus(connected),
            BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(connected),
        ]
        .into_iter()
        .filter_map(|s| watch(s.ok()?, tx.clone(), hwnd.0 as usize).ok())
        .collect();
        let links = Links {
            waiting: watchers.len(),
            ..Default::default()
        };
        Self {
            watchers,
            events: rx,
            links,
        }
    }
    pub fn changes(&mut self) -> Vec<(Headset, bool)> {
        for e in self.events.try_iter() {
            self.links.apply(e)
        }
        self.links.changes()
    }
    pub fn count(&self) -> usize {
        self.watchers.len()
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        for w in &self.watchers {
            let _ = w.Stop();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_query_only_targets_connected_containers_without_a_reading() {
        let mut devices = BTreeMap::new();
        let key = "2A8FB8D2-6239-48AE-B711-2AA1F86700EE";
        let row = |connected, battery| BluetoothDeviceInfo {
            id: 11,
            kind: peripherals::Kind::Bluetooth,
            bluetooth: true,
            name: "Teste".into(),
            connected,
            paired: true,
            battery,
        };
        devices.insert("endpoint".into(), row(true, None));
        devices.insert(key.into(), row(false, None));
        assert!(profile_selector(&devices).is_none());
        devices.insert(key.into(), row(true, Some(0)));
        assert!(profile_selector(&devices).is_none());
        devices.insert(key.into(), row(true, None));
        let selector = profile_selector(&devices).unwrap().to_string_lossy();
        assert!(selector.contains(key) && !selector.contains("endpoint"));
        // Exercise the real AQS parser without requiring paired hardware.
        use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
        unsafe { RoInitialize(RO_INIT_MULTITHREADED).unwrap() };
        let result = profile_batteries(&mut devices);
        unsafe { RoUninitialize() };
        result.unwrap();
        assert!(devices[key].battery.is_none());
    }

    #[test]
    fn only_percentages_are_displayable() {
        use windows::Foundation::PropertyValue;
        use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
        unsafe { RoInitialize(RO_INIT_MULTITHREADED).unwrap() };
        for (n, expected) in [(0, Some(0)), (100, Some(100)), (101, None), (255, None)] {
            assert_eq!(battery(PropertyValue::CreateUInt8(n).unwrap()), expected);
        }
        assert_eq!(battery(PropertyValue::CreateUInt32(300).unwrap()), None);
        unsafe { RoUninitialize() };
    }

    #[test]
    fn initial_connections_and_duplicate_endpoints_stay_quiet() {
        let mut links = Links {
            waiting: 2,
            ..Default::default()
        };
        let add = |id: &str| {
            Event::Add(
                id.into(),
                Device {
                    key: "1".into(),
                    info: Headset {
                        id: 1,
                        name: "Teste".into(),
                        battery: Some(87),
                    },
                },
            )
        };
        for e in [
            add("a"),
            Event::Ready,
            Event::Ready,
            add("b"),
            Event::Remove("a".into()),
        ] {
            links.apply(e)
        }
        assert!(links.changes().is_empty());
        links.apply(Event::Remove("b".into()));
        let changes = links.changes();
        assert_eq!((changes[0].0.battery, changes[0].1), (Some(87), false));
        links.apply(add("a"));
        assert!(links.changes()[0].1);
        links.apply(Event::Battery("a".into(), None));
        assert!(links.changes().is_empty());
        assert_eq!(links.previous["1"].battery, None);
    }
}
