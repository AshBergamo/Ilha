//! Use exactly the same bottom-up BGRA and transparency mask in Explorer and the tray.
#[path = "../src/app/icon.rs"]
mod icon;

fn main() -> std::io::Result<()> {
    let (mask, pixels) = icon::bitmap();
    let mut data = vec![0, 0, 1, 0, 1, 0, 32, 32, 0, 0, 1, 0, 32, 0];
    for n in [40 + 4096 + 128, 22, 40, 32, 64, 0x00200001, 0, 4096, 0, 0, 0, 0] {
        data.extend(u32::to_le_bytes(n));
    }
    for value in pixels {
        data.extend(value.to_le_bytes());
    }
    data.extend(mask);
    assert_eq!(data.len(), 22 + 40 + 4096 + 128);
    std::fs::write(std::env::args_os().nth(1).expect("output .ico"), data)
}
