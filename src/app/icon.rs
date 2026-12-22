use super::*;

// MAKEINTRESOURCEW(1) in assets/obsidiana.rc. Only the window class uses a shared icon.
pub(super) const ONYX: PCWSTR = PCWSTR(1usize as _);

pub(crate) fn load(size: i32) -> Result<HICON> {
    unsafe {
        let module = GetModuleHandleW(None)?;
        let handle = LoadImageW(
            Some(module.into()),
            ONYX,
            IMAGE_ICON,
            size,
            size,
            LR_DEFAULTCOLOR,
        )?;
        Ok(HICON(handle.0))
    }
}

pub(super) fn tray_size() -> i32 {
    unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem()).max(16) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onyx_has_native_frames_for_the_tray_and_explorer() {
        let ico = include_bytes!("../../assets/obsidiana.ico");
        assert_eq!(ico[..4], [0, 0, 1, 0]);
        let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
        let entries = ico[6..6 + 16 * count].chunks_exact(16);
        // A zero width/height in the ICO directory represents 256 pixels.
        for size in [16, 20, 24, 28, 32, 40, 48, 64, 0] {
            assert!(entries.clone().any(|entry| entry[..2] == [size; 2]));
        }
    }

    #[test]
    fn onyx_scales_keep_an_open_center_and_a_visible_ring() -> Result<()> {
        use windows::Win32::{
            Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory},
            System::Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
                COINIT_MULTITHREADED,
            },
        };
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        let check = || unsafe {
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            for size in [16, 20, 24, 28, 32, 40, 48, 64, 256] {
                let icon = load(size)?;
                let image = factory.CreateBitmapFromHICON(icon);
                DestroyIcon(icon)?;
                let image = image?;
                let (mut w, mut h) = (0, 0);
                image.GetSize(&mut w, &mut h)?;
                assert_eq!((w, h), (size as u32, size as u32));
                let mut pixels = vec![0; (w * h * 4) as usize];
                image.CopyPixels(std::ptr::null(), w * 4, &mut pixels)?;
                let alpha = |x: u32, y: u32| pixels[((y * w + x) * 4 + 3) as usize];
                assert_eq!(alpha(0, 0), 0);
                assert_eq!(alpha(w / 2, h / 2), 0);
                for (x, y) in [(1u32, 4u32), (7, 4), (4, 1), (4, 7)] {
                    assert!(
                        alpha(x * w / 8, y * h / 8) > 200,
                        "missing edge at {size}px"
                    );
                }
            }
            Ok(())
        };
        let result = check();
        unsafe { CoUninitialize() };
        result
    }
}
