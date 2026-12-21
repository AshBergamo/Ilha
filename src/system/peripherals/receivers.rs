//! Only the two verified vendor collections accept a battery request.
//! Never send a vendor report to an arbitrary keyboard, mouse or receiver.
use super::{Battery, Kind};
use std::sync::atomic::{AtomicU16, Ordering};
use windows::{
    core::{Owned, GUID, HSTRING, PCWSTR},
    Win32::{
        Devices::{DeviceAndDriverInstallation::*, HumanInterfaceDevice::*, Properties::*},
        Foundation::{ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE},
        Storage::FileSystem::{
            CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ,
            FILE_SHARE_WRITE, OPEN_EXISTING,
        },
        System::{Threading::CreateEventW, IO::*},
    },
};

#[derive(Clone, Copy)]
enum Receiver {
    Rs7,
    K552,
}
use Receiver::*;

impl Receiver {
    fn matches(self, path: &str) -> bool {
        let id = match self {
            Rs7 => "VID_A8A5&PID_2255&MI_02",
            K552 => "VID_320F&PID_22AA&MI_01&COL04",
        };
        path.split('#')
            .nth(1)
            .is_some_and(|part| part.eq_ignore_ascii_case(id))
    }

    fn request(self, seq: u16) -> ([u8; 65], usize) {
        let mut buf = [0; 65];
        let size = match self {
            Rs7 => {
                buf[..9].copy_from_slice(&[0, 0x55, 0x30, 0xa5, 0x0b, 0x2e, 1, 1, 1]);
                65
            }
            K552 => {
                let [lo, hi] = seq.to_le_bytes();
                buf[..4].copy_from_slice(&[4, lo, hi, 0x1a]);
                64
            }
        };
        (buf, size)
    }

    fn decode(self, reply: &[u8], seq: u16) -> Option<u8> {
        match self {
            Rs7 if reply.len() == 65
                && reply[..9] == [0, 0xaa, 0x30, 0xa5, 0x0b, 10, 1, 1, 1]
                && (1..=100).contains(&reply[9])
                && reply[10] <= 1 =>
            {
                Some(reply[9])
            }
            // The sleeping receiver replies with 0xff and a zero-filled payload.
            K552 if reply.len() == 64
                && reply[0] == 4
                && reply[1..3] == seq.to_le_bytes()
                && reply[3..8] == [0x1a, 0, 0, 0, 0]
                && reply[8] <= 100
                && reply[9] <= 2 =>
            {
                Some(reply[8])
            }
            _ => None,
        }
    }

    unsafe fn query(self, path: &str) -> Option<Battery> {
        let (page, usage, maker, product, kind, name) = match self {
            Rs7 => (0xff01, 0x10, "YJX-CHIP", "USB Receiver", Kind::Mouse, "RS7"),
            K552 => (
                0xff1c,
                0x92,
                "Telink",
                "2.4G Wireless Receiver",
                Kind::Keyboard,
                "K552",
            ),
        };
        let h = Owned::new(
            CreateFileW(
                &HSTRING::from(path),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            )
            .ok()?,
        );
        let mut data = PHIDP_PREPARSED_DATA::default();
        if !HidD_GetPreparsedData(*h, &mut data) {
            return None;
        }
        let mut caps = HIDP_CAPS::default();
        let status = HidP_GetCaps(data, &mut caps);
        HidD_FreePreparsedData(data);
        static NEXT: AtomicU16 = AtomicU16::new(1);
        let seq = NEXT.fetch_add(1, Ordering::Relaxed).max(1);
        let (mut request, len) = self.request(seq);
        if status != HIDP_STATUS_SUCCESS
            || (caps.UsagePage, caps.Usage) != (page, usage)
            || caps.InputReportByteLength as usize != len
            || caps.OutputReportByteLength as usize != len
            || caps.FeatureReportByteLength != 0
        {
            return None;
        }
        for (get, expected) in [
            (
                HidD_GetManufacturerString as unsafe fn(_, _, _) -> bool,
                maker,
            ),
            (HidD_GetProductString, product),
        ] {
            let mut text = [0u16; 128];
            if !get(*h, text.as_mut_ptr().cast(), size_of_val(&text) as u32)
                || !text
                    .into_iter()
                    .take_while(|&c| c != 0)
                    .eq(expected.encode_utf16())
            {
                return None;
            }
        }
        let mut reply = [0; 65];
        let percent = transfer(*h, &mut request[..len], true)
            .and_then(|_| transfer(*h, &mut reply[..len], false))
            .and_then(|_| self.decode(&reply[..len], seq));
        let id = container(path).map_or_else(
            || super::device_key(path),
            |id| super::device_key(&format!("{id:?}")),
        );
        Some(Battery {
            id,
            name: name.into(),
            kind,
            percent,
        })
    }
}

unsafe fn container(path: &str) -> Option<GUID> {
    let mut instance = [0u16; 512];
    let mut ty = DEVPROPTYPE::default();
    let mut bytes = size_of_val(&instance) as u32;
    if CM_Get_Device_Interface_PropertyW(
        &HSTRING::from(path),
        &DEVPKEY_Device_InstanceId,
        &mut ty,
        Some(instance.as_mut_ptr().cast()),
        &mut bytes,
        0,
    ) != CR_SUCCESS
        || ty != DEVPROP_TYPE_STRING
        || instance[0] == 0
        || !instance.contains(&0)
    {
        return None;
    }
    let mut dev = 0;
    let mut id = GUID::zeroed();
    bytes = size_of::<GUID>() as u32;
    if CM_Locate_DevNodeW(
        &mut dev,
        PCWSTR(instance.as_ptr()),
        CM_LOCATE_DEVNODE_NORMAL,
    ) != CR_SUCCESS
        || CM_Get_DevNode_PropertyW(
            dev,
            &DEVPKEY_Device_ContainerId,
            &mut ty,
            Some((&raw mut id).cast()),
            &mut bytes,
            0,
        ) != CR_SUCCESS
        || ty != DEVPROP_TYPE_GUID
        || bytes as usize != size_of::<GUID>()
        || id == GUID::zeroed()
    {
        return None;
    }
    Some(id)
}

unsafe fn transfer(h: HANDLE, data: &mut [u8], send: bool) -> Option<()> {
    let event = Owned::new(CreateEventW(None, true, false, None).ok()?);
    let mut io = OVERLAPPED {
        hEvent: *event,
        ..Default::default()
    };
    let result = if send {
        WriteFile(h, Some(data), None, Some(&mut io))
    } else {
        ReadFile(h, Some(data), None, Some(&mut io))
    };
    if result.is_err_and(|e| e.code() != ERROR_IO_PENDING.to_hresult()) {
        return None;
    }
    let mut n = 0;
    if GetOverlappedResultEx(h, &io, &mut n, if send { 300 } else { 1100 }, false).is_err() {
        // Keep the buffer and OVERLAPPED alive until cancellation actually completes.
        let _ = CancelIoEx(h, Some(&io));
        let _ = GetOverlappedResult(h, &io, &mut n, true);
        return None;
    }
    (n as usize == data.len()).then_some(())
}

pub(super) fn read(out: &mut Vec<Battery>) {
    let paths = unsafe {
        let guid = HidD_GetHidGuid();
        let flags = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
        let mut len = 0;
        if CM_Get_Device_Interface_List_SizeW(&mut len, &guid, PCWSTR::null(), flags) != CR_SUCCESS
        {
            return;
        }
        let mut buf = vec![0; len as usize];
        if CM_Get_Device_Interface_ListW(&guid, PCWSTR::null(), &mut buf, flags) != CR_SUCCESS {
            return;
        }
        String::from_utf16_lossy(&buf)
    };
    for model in [Rs7, K552] {
        let mut matches = paths.split('\0').filter(|p| model.matches(p));
        if let (Some(path), None) = (matches.next(), matches.next()) {
            if let Some(level) = unsafe { model.query(path) } {
                out.push(level);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_specific_vendor_collections_match() {
        assert!(Rs7.matches("hid#vid_a8a5&pid_2255&mi_02#device"));
        assert!(!Rs7.matches("hid#vid_a8a4&pid_2255&mi_02#device"));
        assert!(!K552.matches("hid#vid_320f&pid_22aa&mi_01&col01#device"));
        assert!(!K552.matches("hid#vid_320f&pid_22aa&mi_01&col040#device"));
        assert!(K552.matches("hid#vid_320f&pid_22aa&mi_01&col04#device"));
    }

    #[test]
    fn rejects_sleep_stale_and_malformed_replies() {
        let mut m = [0; 65];
        m[..10].copy_from_slice(&[0, 0xaa, 0x30, 0xa5, 11, 10, 1, 1, 1, 80]);
        assert_eq!(Rs7.decode(&m, 1), Some(80));
        assert_eq!(Rs7.decode(&m[..10], 1), None);
        m[4] = 0x63;
        assert_eq!(Rs7.decode(&m, 1), None);
        m[4] = 11;
        m[9] = 101;
        assert_eq!(Rs7.decode(&m, 1), None);
        let mut k = [0; 64];
        k[..4].copy_from_slice(&[4, 2, 0, 0xff]);
        assert_eq!(K552.decode(&k, 2), None);
        k[3] = 0x1a;
        k[8] = 82;
        assert_eq!(K552.decode(&k, 2), Some(82));
        assert_eq!(K552.decode(&k, 3), None);
        k[8] = 255;
        assert_eq!(K552.decode(&k, 2), None);
        assert_eq!(K552.decode(&k[..4], 2), None);
    }
}
