#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(any(windows, test))]
#[macro_use]
mod i18n;
#[cfg(windows)]
mod accessibility;
#[cfg(windows)]
mod activity;
#[cfg(windows)]
mod app;
#[cfg(windows)]
mod clock;
#[cfg(windows)]
mod codex;
#[cfg(windows)]
mod diagnostics;
#[cfg(windows)]
mod http;
#[cfg(windows)]
mod media;
#[cfg(any(windows, test))]
mod model;
#[cfg(any(windows, test))]
mod navigation;
#[cfg(windows)]
mod notifications;
#[cfg(windows)]
mod performance;
#[cfg(windows)]
mod playback_bars;
#[cfg(windows)]
mod render;
#[cfg(windows)]
mod sessions;
#[cfg(windows)]
mod steam;
#[cfg(windows)]
mod submenu;
#[cfg(windows)]
mod system;
#[cfg(windows)]
mod tab_motion;
#[cfg(windows)]
mod updates;
#[cfg(windows)]
mod weather;

#[cfg(windows)]
fn main() {
    match std::env::args_os()
        .nth(1)
        .as_deref()
        .and_then(|a| a.to_str())
    {
        Some(activity::ORIGIN) => return activity::browser(),
        Some("--evento-codex") => {
            if unsafe {
                windows::Win32::System::WinRT::RoInitialize(
                    windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
                )
            }
            .is_ok()
            {
                activity::hook();
                unsafe { windows::Win32::System::WinRT::RoUninitialize() }
            }
            return;
        }
        _ => {}
    }
    let _ = unsafe { windows::Win32::System::Console::AttachConsole(u32::MAX) };
    if let Err(error) = app::run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Obsidiana requires Windows x64.");
}
