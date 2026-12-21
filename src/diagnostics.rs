#[cfg(test)]
mod review;

use crate::{
    app::{
        animation_pose, create_window, reversal_pose, set_visible, tab_resize_pose, WINDOW_STYLE,
    },
    clock::{Date, Reading},
    media,
    model::{Action, Connections, Cover, Liquid, Music, Progress, RadioStatus, Tab, View, Volume},
    performance::{Display, Memory, Reading as Metric, Snapshot},
    render::{self, Frame, Renderer},
    system,
    tab_motion::TabMotion,
};
use std::{
    path::Path,
    time::{Duration, Instant},
};
use windows::{
    core::{Error, Result, HRESULT, HSTRING, PCWSTR},
    Devices::Radios::Radio,
    Win32::{
        Foundation::*,
        Graphics::Gdi::{InvalidateRect, UpdateWindow},
        System::{StationsAndDesktops::*, WinRT::*},
        UI::WindowsAndMessaging::*,
    },
};

fn require(value: bool, message: &str) -> Result<()> {
    if value {
        Ok(())
    } else {
        Err(Error::new(HRESULT(0x80004005u32 as i32), message))
    }
}

pub fn probe() -> Result<()> {
    unsafe {
        let hwnd = create_window()?;
        match system::Audio::new(hwnd) {
            Ok(audio) => {
                let state = audio.output.read();
                println!(
                    "Core Audio: saída padrão disponível={}, nome={}; volume={:.0}%, mudo={}.",
                    state.available,
                    !audio.output.name.is_empty(),
                    state.level * 100.0,
                    state.muted
                );
                let input = audio.input.read();
                println!(
                    "Core Audio: entrada padrão disponível={}, nome={}, mudo={}.",
                    input.available,
                    !audio.input.name.is_empty(),
                    input.muted
                );
                println!(
                    "Dispositivos ativos: saída={}, entrada={}.",
                    audio.devices(false).map_or(0, |list| list.len()),
                    audio.devices(true).map_or(0, |list| list.len())
                );
            }
            Err(error) => println!("Core Audio: {error}"),
        }
        let watch = system::NetworkWatch::new(hwnd);
        println!(
            "Perfil de rede: {}. WLAN conectada={}. Inscrição de rede={}.",
            system::network().label(),
            system::wifi_connected(),
            watch.is_ok()
        );
        drop(watch);
        DestroyWindow(hwnd)?;
    }
    match Radio::GetRadiosAsync().and_then(media::wait) {
        Ok(radios) => {
            let radios = (0..radios.Size()?)
                .filter_map(|index| radios.GetAt(index).ok())
                .collect::<Vec<_>>();
            let states = system::radio_states(&radios);
            println!(
                "Rádios: Wi-Fi={}, Bluetooth={}.",
                states.wifi.label(),
                states.bluetooth.label()
            );
        }
        Err(error) => println!("Rádios indisponíveis: {error}"),
    }
    media::probe()
}

pub fn device_probe() -> Result<()> {
    unsafe {
        let hwnd = create_window()?;
        let result = (|| {
            let mut audio = system::Audio::new(hwnd)?;
            for input in [false, true] {
                let devices = audio.devices(input)?;
                let current = devices.iter().find(|device| device.selected);
                let Some(current) = current else {
                    println!(
                        "{}: nenhum dispositivo padrão ativo.",
                        if input { "Entrada" } else { "Saída" }
                    );
                    continue;
                };
                audio.select(input, &current.id)?;
                println!(
                    "{}: PolicyConfig disponível e padrão atual confirmado (sem troca).",
                    if input { "Entrada" } else { "Saída" }
                );
                require(
                    audio.select(input, "endpoint-inexistente-teste").is_err(),
                    "Identificador indisponível deveria ser recusado.",
                )?;
            }
            Ok(())
        })();
        let _ = DestroyWindow(hwnd);
        result
    }
}

pub fn bluetooth_probe() -> Result<()> {
    let radios = media::wait(Radio::GetRadiosAsync()?)?;
    let radios: Vec<_> = (0..radios.Size()?)
        .filter_map(|i| radios.GetAt(i).ok())
        .collect();
    let status = system::radio_states(radios.iter());
    println!("Bluetooth: {}.", status.bluetooth.label());
    println!(
        "Wi-Fi: {}.",
        if system::wifi_connected() {
            "conectado"
        } else {
            status.wifi.label()
        }
    );
    let devices = system::bluetooth_devices()?;
    println!(
        "Baterias informadas pelo Windows = {}",
        devices
            .iter()
            .filter(|d| d.connected && d.battery.is_some())
            .count()
    );
    println!(
        "Bluetooth: dispositivos={}, conectados={}, pareados={}.",
        devices.len(),
        devices.iter().filter(|d| d.connected).count(),
        devices.iter().filter(|d| d.paired).count()
    );
    Ok(())
}

pub fn session_probe() -> Result<()> {
    unsafe {
        let hwnd = create_window()?;
        let result = (|| {
            let audio = system::Audio::new(hwnd)?;
            let mut sessions = crate::sessions::Sessions::default();
            sessions.connect(&audio, hwnd);
            println!(
                "Core Audio: sessões não expiradas={}, com controle={}.",
                sessions.entries.len(),
                sessions
                    .entries
                    .iter()
                    .filter(|entry| entry.state.available)
                    .count()
            );
            let system: Vec<_> = sessions
                .entries
                .iter()
                .filter(|entry| entry.system_sounds)
                .collect();
            let outputs: std::collections::HashSet<_> =
                system.iter().map(|entry| &entry.id.0).collect();
            println!(
                "Core Audio: sons do sistema confirmados={}, saídas distintas={}.",
                system.len(),
                outputs.len()
            );
            let observer = media::Media::new(hwnd).map_err(Error::from)?;
            if let Ok(media::Update::State(track)) =
                observer.updates.recv_timeout(Duration::from_secs(3))
            {
                let has_gain = sessions
                    .for_source(&track.source, track.competing_source)
                    .is_some();
                println!(
                    "GSMTC: origem={}, reprodução={}, associação de áudio disponível={}.",
                    !track.source.is_empty(),
                    track.playing,
                    has_gain
                );
            }
            Ok(())
        })();
        let _ = DestroyWindow(hwnd);
        result
    }
}

#[cfg(feature = "prova-sessoes")]
pub fn peak_probe() -> Result<()> {
    let read_pid = |key| {
        std::env::var(key)
            .ok()?
            .parse::<u32>()
            .ok()
            .filter(|&pid| pid != 0)
    };
    let (Some(soft), Some(loud)) = (read_pid("ILHA_PID_TESTE_A"), read_pid("ILHA_PID_TESTE_B"))
    else {
        return Err(Error::new(E_INVALIDARG, "Informe os dois PIDs de teste."));
    };
    require(soft != loud, "Use dois emissores distintos.")?;
    unsafe {
        let hwnd = create_window()?;
        let result = (|| {
            let audio = system::Audio::new(hwnd)?;
            let mut sessions = crate::sessions::Sessions::default();
            sessions.connect(&audio, hwnd);
            let (Some(a), Some(b)) = (sessions.test_index(soft), sessions.test_index(loud)) else {
                return Err(Error::new(E_FAIL, "Emissores de teste não encontrados."));
            };
            let started = Instant::now();
            let mut peaks = [0.0_f32; 2];
            for _ in 0..20 {
                for (i, index) in [a, b].into_iter().enumerate() {
                    let value = sessions.entries[index].peak().ok_or_else(|| {
                        Error::new(E_FAIL, "Medidor de pico indisponível na sessão.")
                    })?;
                    peaks[i] = peaks[i].max(value);
                }
                std::thread::sleep(Duration::from_millis(32));
            }
            println!(
                "Core Audio: picos {:.7} e {:.7} em duas sessões distintas ({} ms).",
                peaks[0],
                peaks[1],
                started.elapsed().as_millis()
            );
            require(
                peaks[0] > 0.0 && peaks[1] > 2.0 * peaks[0],
                "Os picos por sessão não acompanharam as duas amplitudes de teste.",
            )
        })();
        let _ = DestroyWindow(hwnd);
        result
    }
}

#[cfg(feature = "prova-sessoes")]
pub fn session_control_probe() -> Result<()> {
    // This test may write only sessions that belong to the two fixture PIDs.
    let parse = |name| {
        std::env::var(name)
            .ok()
            .and_then(|value| value.parse::<u32>().ok())
    };
    let (Some(first), Some(second)) = (parse("ILHA_PID_TESTE_A"), parse("ILHA_PID_TESTE_B")) else {
        return Err(Error::new(
            E_FAIL,
            "Informe os dois PIDs dos emissores de teste.",
        ));
    };
    require(first != second, "Os emissores devem ser diferentes.")?;
    unsafe {
        let hwnd = create_window()?;
        let result = (|| {
            let audio = system::Audio::new(hwnd)?;
            let mut sessions = crate::sessions::Sessions::default();
            sessions.connect(&audio, hwnd);
            let (first, second) = (sessions.test_index(first), sessions.test_index(second));
            let (Some(first), Some(second)) = (first, second) else {
                return Err(Error::new(
                    E_FAIL,
                    "Par de sessões de áudio de teste não encontrado.",
                ));
            };
            let main = audio.output.read();
            let a = sessions.entries[first].state;
            let b = sessions.entries[second].state;
            let target = if a.level > 0.43 { 0.31 } else { 0.67 };
            let result: Result<()> = (|| {
                sessions.entries[first].level(target);
                sessions.levels();
                require(
                    (sessions.entries[first].state.level - target).abs() < 0.01,
                    "O volume da sessão de teste não mudou.",
                )?;
                require(
                    sessions.entries[second].state == b && audio.output.read() == main,
                    "Uma sessão independente ou o volume geral mudou.",
                )?;
                sessions.entries[first].mute();
                sessions.levels();
                require(
                    sessions.entries[first].state.muted != a.muted
                        && sessions.entries[second].state == b
                        && audio.output.read() == main,
                    "O mudo não ficou restrito à sessão de teste.",
                )?;
                Ok(())
            })();
            sessions.entries[first].level(a.level);
            if sessions.entries[first].state.muted != a.muted {
                sessions.entries[first].mute();
            }
            require(
                (sessions.entries[first].state.level - a.level).abs() < 0.01
                    && sessions.entries[first].state.muted == a.muted,
                "A restauração do volume ou mudo de teste falhou.",
            )?;
            result?;
            println!("Duas sessões Core Audio controladas: volume e mudo alterados apenas na primeira e restaurados.");
            Ok(())
        })();
        let _ = DestroyWindow(hwnd);
        result
    }
}

pub fn sample_music() -> Music {
    let mut pixels = Vec::with_capacity(128 * 128 * 4);
    for y in 0i32..128 {
        for x in 0i32..128 {
            let sun = ((x - 69).pow(2) + (y - 49).pow(2)) < 29 * 29;
            let reflected = y >= 79 && (x - 69).abs() < 21 + (y - 79) / 3;
            let ripple = (x * 23 + y * 39 + (x * y % 19)) % 31;
            let pixel = if y >= 79 {
                if reflected && ripple > 23 {
                    [60, 108, 197, 255]
                } else {
                    [
                        (68 + ripple) as u8,
                        (39 + ripple) as u8,
                        (19 + ripple / 2) as u8,
                        255,
                    ]
                }
            } else if sun {
                [(82 + y / 4) as u8, (140 - y / 3) as u8, 255, 255]
            } else {
                [
                    (87 + y / 5) as u8,
                    (56 + y / 4) as u8,
                    (33 + y / 3) as u8,
                    255,
                ]
            };
            pixels.extend(pixel);
        }
    }
    Music {
        session: 1,
        source: "Spotify.exe".into(),
        competing_source: false,
        title: "Horizonte".into(),
        artist: "Luma".into(),
        album: String::new(),
        playing: true,
        previous: true,
        toggle: true,
        next: true,
        seek: true,
        progress: Some(Progress {
            position: Duration::from_secs(84),
            duration: Duration::from_secs(216),
            observed: Instant::now(),
        }),
        cover: Some(std::sync::Arc::new(Cover {
            width: 128,
            height: 128,
            pixels,
        })),
    }
}

fn frame(music: &Music, view: View) -> Frame<'_> {
    Frame {
        view,
        edge_notice: false,
        tab: Tab::System,
        size: render::size(view, Tab::System),
        reveal: if matches!(view, View::Panel | View::Notice) {
            1.0
        } else {
            0.0
        },
        tab_motion: None,
        prior_tab: None,
        clock_motion: None,
        batteries: &[],
        track_motion: None,
        now: music
            .progress
            .map_or_else(Instant::now, |progress| progress.observed),
        clock: Some(Reading {
            date: Date {
                year: 2026,
                month: 12,
                day: 13,
                weekday: 0,
            },
            hour: 21,
            minute: 8,
        }),
        date_motion: None,
        page_reveal: 1.0,
        music,
        alert: None,
        alerts_active: false,
        badge: None,
        badge_motion: true,
        weather: None,
        timers: render::TimerPanel {
            minutes: 5,
            focus_minutes: 25,
            ..Default::default()
        },
        mic_indicator: None,
        capsule: Default::default(),
        codex: Default::default(),
        compact_bars: None,
        volume: Volume {
            level: 0.65,
            muted: false,
            available: true,
        },
        mic: Volume {
            level: 0.40,
            muted: false,
            available: true,
        },
        media_volume: Volume {
            level: 0.58,
            muted: false,
            available: true,
        },
        liquid: None,
        dragging: None,
        media_width: 0.0,
        radio_failed: false,
        radio_motion: None,
        mute_motion: [None; 3],
        output: "QCY T13",
        input: "USB Mic",
        connections: Connections {
            wifi: RadioStatus::Connected,
            bluetooth: RadioStatus::Off,
        },
        hover: None,
        hint: false,
        pressed: None,
        metrics: None,
        metrics_compact: false,
        submenu: None,
    }
}

pub fn portable_previews(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let music = sample_music();
    let batteries = battery_samples();
    let metrics = sample_metrics(Instant::now());
    for dpi in [96, 120, 144, 192] {
        let mut r = Renderer::new(dpi)?;
        for (label, tab, installed) in [
            ("home", Tab::Home, false),
            ("system", Tab::System, false),
            ("media", Tab::Music, true),
            ("timers", Tab::Timers, true),
            ("weather", Tab::Weather, true),
            ("metrics", Tab::Performance, true),
            ("codex", Tab::Codex, true),
        ] {
            let mut f = frame(&music, View::Panel);
            f.tab = tab;
            f.batteries = &batteries[..2];
            f.metrics = Some(&metrics);
            f.size = render::size(f.view, f.tab);
            r.set_layout(crate::navigation::Layout::new(
                Tab::ALL,
                Default::default(),
                installed,
            ));
            r.export(&dir.join(format!("{dpi}-{label}.bmp")), &f)?;
        }
    }
    Ok(())
}

pub fn codex_previews(dir: &Path) -> Result<()> {
    use crate::{
        activity::CodexState::*,
        app::codex_panel::Panel,
        codex::{Connector, Limits, Window},
    };
    std::fs::create_dir_all(dir)?;
    let music = Music::default();
    let now = Instant::now();
    let week = Window {
        minutes: 10080,
        remaining: 87,
        reset: Some(1_798_032_600),
    };
    let short = Window {
        minutes: 300,
        remaining: 9,
        reset: Some(1_797_610_200),
    };
    let single = Some(Limits {
        primary: Some(week),
        secondary: None,
    });
    let dual = Some(Limits {
        primary: Some(short),
        secondary: Some(week),
    });
    for dpi in [96, 120, 144] {
        let mut r = Renderer::new(dpi)?;
        if dpi == 96 {
            let sequence = dir.join("movimento");
            std::fs::create_dir_all(&sequence)?;
            for i in 0..90 {
                let (state, first) = match i {
                    0..=14 => (Idle, 0),
                    15..=39 => (Work((i - 15) * 80 / 1000), 15),
                    40..=59 => (Waiting, 40),
                    _ => (Finished, 60),
                };
                r.export(
                    &sequence.join(format!("{i:02}.bmp")),
                    &Frame {
                        tab: Tab::Codex,
                        size: render::PANEL,
                        now,
                        codex: Panel {
                            state,
                            limits: single,
                            connector: Some(Connector::Ready),
                            received: true,
                            since: Some(now - Duration::from_millis((i - first) * 80)),
                            ..Default::default()
                        },
                        ..frame(&music, View::Panel)
                    },
                )?;
            }
        }
        for (label, state, limits) in [
            ("idle", Idle, single),
            ("review", Idle, single),
            ("first", Idle, single),
            ("missing", Idle, single),
            ("disabled", Idle, single),
            ("work", Work(83), single),
            ("typing", Work(83), single),
            ("ask", Waiting, dual),
            (
                "pair-full",
                Waiting,
                Some(Limits {
                    primary: Some(Window {
                        remaining: 100,
                        ..short
                    }),
                    secondary: Some(Window {
                        remaining: 0,
                        ..week
                    }),
                }),
            ),
            ("end", Finished, single),
            ("busy", Idle, None),
            ("absent", Idle, None),
            ("off", Disabled, single),
            (
                "zero",
                Idle,
                Some(Limits {
                    primary: Some(Window {
                        remaining: 0,
                        ..week
                    }),
                    secondary: None,
                }),
            ),
            (
                "full",
                Work(36000),
                Some(Limits {
                    primary: Some(Window {
                        remaining: 100,
                        ..week
                    }),
                    secondary: None,
                }),
            ),
        ] {
            let panel = Panel {
                absent: false,
                state,
                limits,
                connector: match label {
                    "review" => Some(Connector::Review),
                    "missing" => Some(Connector::Incomplete),
                    "disabled" => Some(Connector::Disabled),
                    "busy" | "absent" => None,
                    _ => Some(Connector::Ready),
                },
                received: label != "first",
                loading: label == "busy",
                since: Some(now - Duration::from_millis(if label == "typing" { 400 } else { 130 })),
            };
            r.export(
                &dir.join(format!("{dpi}-{label}.bmp")),
                &Frame {
                    tab: Tab::Codex,
                    size: render::PANEL,
                    now,
                    codex: panel,
                    ..frame(&music, View::Panel)
                },
            )?;
        }
        let mut m = TabMotion::new(Tab::System);
        m.select(Tab::Codex);
        for i in 0..=8 {
            let t = i as f32 / 8.;
            let size = (500., 160. + 22. * (1. - (1. - t).powi(3)));
            r.export(
                &dir.join(format!("{dpi}-step{i}.bmp")),
                &Frame {
                    tab: Tab::Codex,
                    size,
                    now,
                    tab_motion: Some(&m),
                    prior_tab: Some(Tab::System),
                    page_reveal: t,
                    codex: Panel {
                        state: Work(83),
                        limits: single,
                        ..Default::default()
                    },
                    ..frame(&music, View::Panel)
                },
            )?;
            m.advance(crate::tab_motion::TRAVEL / 8.);
        }
        for (label, kind) in [("order", Action::TabOrder), ("slot", Action::TabSlot(4))] {
            let mut menu = crate::submenu::Menu::new(kind);
            menu.set_rows(crate::app::extras::Preferences::default().rows(kind));
            r.export(
                &dir.join(format!("{dpi}-{label}.bmp")),
                &Frame {
                    submenu: Some((&menu, 1.0)),
                    size: (render::PANEL.0, menu.height()),
                    ..frame(&music, View::Panel)
                },
            )?;
        }
    }
    Ok(())
}

// Focused export for the small notification sequence, without the full gallery.
pub fn menu_export(dir: &Path, label: &str, menu: &crate::submenu::Menu) -> Result<()> {
    let music = sample_music();
    for dpi in [96, 120, 144, 192] {
        let mut renderer = Renderer::new(dpi)?;
        if menu.kind == Action::Palette {
            if let Some(row) = menu.rows.iter().find(|r| r.highlighted) {
                if let crate::submenu::Target::Choice(id @ 120..=125) = row.target {
                    renderer.personalize(0, (id - 120) as u8, 0, Tab::ALL);
                }
            }
        }
        renderer.export(
            &dir.join(format!("{dpi}-{label}.bmp")),
            &Frame {
                tab: Tab::Home,
                submenu: Some((menu, 1.)),
                size: (render::PANEL.0, menu.height()),
                ..frame(&music, View::Panel)
            },
        )?;
    }
    Ok(())
}
pub fn battery_samples() -> Vec<system::peripherals::Battery> {
    use system::peripherals::{Battery, Kind::*};
    [
        (Mouse, "RS7", Some(80)),
        (Keyboard, "K552", Some(82)),
        (Audio, "Fones", Some(11)),
        (Other, "Controle", Some(0)),
        (Other, "Controle", Some(100)),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (kind, name, percent))| Battery {
        id: i as u64 + 1,
        name: name.into(),
        kind,
        percent,
    })
    .collect()
}

pub fn battery_previews(
    dir: &Path,
    measured: Option<&[system::peripherals::Battery]>,
) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let music = sample_music();
    let sample = battery_samples();
    let mut limits = sample[..2].to_vec();
    limits[0].percent = Some(0);
    limits[1].percent = Some(100);
    let mut sleep = sample[..2].to_vec();
    sleep[1].percent = None;
    let mut threshold = sample[..2].to_vec();
    threshold[0].percent = Some(19);
    threshold[1].percent = Some(20);
    for dpi in [96, 120, 144, 192] {
        let mut r = Renderer::new(dpi)?;
        if measured.is_none() {
            use crate::notifications::{Alert, Showing};
            for (label, kind, name, level) in [
                ("aviso-mouse", sample[0].kind, "RS7", 19),
                ("aviso-teclado", sample[1].kind, "Teclado do escritório", 8),
                (
                    "aviso-fones",
                    sample[2].kind,
                    "Fones Bluetooth com cancelamento de ruído",
                    0,
                ),
            ] {
                let alert = Showing {
                    item: Alert::battery(kind, name, level),
                    started: Instant::now(),
                };
                r.export(
                    &dir.join(format!("{dpi}-{label}.bmp")),
                    &Frame {
                        alert: Some(&alert),
                        now: alert.started + Duration::from_secs(1),
                        ..frame(&music, View::Notice)
                    },
                )?;
            }
        }
        for (label, levels) in [
            ("limite", &threshold[..]),
            ("dupla", &sample[..2]),
            ("repouso", &sleep[..]),
            ("varios", &sample[..]),
            ("extremos", &limits[..]),
            ("unico", &sample[2..3]),
            ("vazio", &sample[..0]),
            ("sem-audio", &sample[..2]),
            ("hover", &sample[..2]),
            ("medidos", measured.unwrap_or_default()),
        ] {
            if measured.is_some() != (label == "medidos") {
                continue;
            }
            let mut f = frame(&music, View::Panel);
            f.tab = Tab::Home;
            f.size = render::size(f.view, f.tab);
            f.batteries = levels;
            if label == "hover" {
                f.hover = Some(Action::Batteries);
            }
            if label == "sem-audio" {
                f.volume.available = false;
                f.mic.available = false;
            }
            r.export(&dir.join(format!("{dpi}-{label}.bmp")), &f)?;
        }
    }
    Ok(())
}

pub fn activity_previews(dir: &Path) -> Result<()> {
    use crate::{
        activity::Badge::*,
        notifications::{Alert, History, Kind, Local, Showing, Status},
    };
    std::fs::create_dir_all(dir)?;
    let music = sample_music();
    for dpi in [96, 120, 144] {
        let mut r = Renderer::new(dpi)?;
        let path = |label: &str| dir.join(format!("{dpi}-{label}.bmp"));
        let mut traffic = crate::submenu::Menu::new(Action::Traffic);
        let weather = crate::weather::Watch::demo();
        let loading = crate::weather::Watch::demo_pending(true);
        let offline = crate::weather::Watch::demo_pending(false);
        for (name, tab, data) in [
            ("home", Tab::Home, None),
            ("home-weather", Tab::Home, Some(&weather)),
            ("music", Tab::Music, None),
            ("weather", Tab::Weather, Some(&weather)),
            ("climate", Tab::Weather, None),
            ("loading", Tab::Weather, Some(&loading)),
            ("offline", Tab::Weather, Some(&offline)),
        ] {
            r.export(
                &path(name),
                &Frame {
                    weather: data,
                    tab,
                    size: render::size(View::Panel, tab),
                    ..frame(&music, View::Panel)
                },
            )?;
        }
        for (name, action) in [
            ("watch", Action::Stopwatch),
            ("duration", Action::DurationPicker),
            ("focus", Action::FocusPicker),
        ] {
            for step in (0..=100).step_by(if dpi == 96 { 5 } else { 10 }) {
                if dpi != 96 && !matches!(step, 0 | 30 | 70 | 100) {
                    continue;
                }
                let mut f = frame(&music, View::Panel);
                f.tab = Tab::Timers;
                f.size = render::PANEL;
                f.hover = Some(action);
                f.timers.emphasis = render::TimerPanel::blend(
                    [0.; 3],
                    render::TimerPanel::emphasis(f.hover),
                    step as f32 / 100.,
                );
                r.export(&path(&format!("tool-{name}-{step}")), &f)?;
            }
        }
        use crate::weather::Condition;
        for (label, condition) in [
            ("sun", Condition::Clear),
            ("rain", Condition::Rain),
            ("cloud", Condition::Overcast),
            ("storm", Condition::Thunderstorm),
            ("drizzle", Condition::Drizzle),
            ("snow", Condition::Snow),
            ("fog", Condition::Fog),
        ] {
            let sky = crate::weather::Watch::demo_sky(condition);
            for stage in [50, 70, 100] {
                let mut motion = TabMotion::new(Tab::Timers);
                motion.select(Tab::Weather);
                motion.advance(crate::tab_motion::TRAVEL * stage as f32 / 100.);
                r.export(
                    &path(&format!("sky-{label}-{stage}")),
                    &Frame {
                        tab: Tab::Weather,
                        prior_tab: (stage < 100).then_some(Tab::Timers),
                        tab_motion: Some(&motion),
                        page_reveal: stage as f32 / 100.,
                        weather: Some(&sky),
                        size: render::PANEL,
                        ..frame(&music, View::Panel)
                    },
                )?;
            }
        }
        for (name, accent, pressed) in [
            ("music-hover", 0, false),
            ("music-pressed", 0, true),
            ("music-silver", 5, false),
        ] {
            r.personalize(0, accent, 0, Tab::ALL);
            r.export(
                &path(name),
                &Frame {
                    tab: Tab::Music,
                    hover: Some(Action::Toggle),
                    pressed: pressed.then_some(Action::Toggle),
                    size: render::size(View::Panel, Tab::Music),
                    ..frame(&music, View::Panel)
                },
            )?;
        }
        r.personalize(0, 0, 0, Tab::ALL);
        for (name, elapsed, limit, focus, paused) in [
            ("time", 0, 0, false, false),
            ("focus-active", 573, 1500, true, false),
            ("paused", 63, 300, false, true),
            ("stopwatch", 359999, 0, false, false),
            ("stopwatch-ones", 40271, 0, false, false),
            ("stopwatch-round", 72000, 0, false, false),
            ("finished", 0, 0, false, false),
        ] {
            let mut sample = frame(&music, View::Panel);
            sample.tab = Tab::Timers;
            sample.size = render::PANEL;
            sample.timers.focus = focus;
            sample.timers.finished = name == "finished";
            if elapsed > 0 {
                sample
                    .timers
                    .timer
                    .start(sample.now, (limit > 0).then(|| Duration::from_secs(limit)));
                sample.now += Duration::from_secs(elapsed);
                if paused {
                    sample.timers.timer.pause(sample.now);
                }
            }
            r.export(&path(name), &sample)?;
        }
        for (label, level, muted, age) in [
            ("low", 0.2, false, 130),
            ("mid", 0.52, true, 65),
            ("mute", 0.52, true, 130),
        ] {
            let volume = Volume {
                level,
                muted,
                available: true,
            };
            let transition = muted.then_some((0., Duration::from_millis(age)));
            for tab in [Tab::Home, Tab::System, Tab::Music] {
                r.export(
                    &path(&format!("audio-{tab:?}-{label}")),
                    &Frame {
                        tab,
                        size: render::size(View::Panel, tab),
                        volume,
                        mic: volume,
                        media_volume: volume,
                        media_width: 1.,
                        mute_motion: [transition; 3],
                        ..frame(&music, View::Panel)
                    },
                )?;
            }
        }
        for level in [0, 52, 100] {
            let volume = Volume {
                level: level as f32 / 100.,
                available: true,
                muted: false,
            };
            r.export(
                &path(&format!("home-{level}")),
                &Frame {
                    volume,
                    mic: volume,
                    hover: Some(Action::MicVolume),
                    tab: Tab::Home,
                    size: render::size(View::Panel, Tab::Home),
                    ..frame(&music, View::Panel)
                },
            )?;
        }
        if dpi == 96 {
            // Replay the real page and resize clocks separately, without desktop input.
            let now = Instant::now();
            let metrics = sample_metrics(now);
            let codex = crate::app::codex_panel::Panel {
                limits: Some(crate::codex::Limits {
                    primary: Some(crate::codex::Window {
                        minutes: 10080,
                        remaining: 87,
                        reset: None,
                    }),
                    secondary: None,
                }),
                ..Default::default()
            };
            for from in Tab::ALL {
                let to = Tab::ALL[(from.index() + 1) % Tab::ALL.len()];
                let mut selection = TabMotion::new(from);
                selection.select(to);
                let dt = crate::tab_motion::TRAVEL / 12.;
                for i in 0..=12 {
                    let age = dt * i as f32;
                    let size = tab_resize_pose(
                        render::size(View::Panel, from),
                        to,
                        (age / crate::app::TAB_RESIZE.as_secs_f32()).min(1.),
                    );
                    r.export(
                        &path(&format!("tour-{}-{i:02}", from.index())),
                        &Frame {
                            prior_tab: Some(from),
                            tab: to,
                            tab_motion: Some(&selection),
                            size,
                            page_reveal: i as f32 / 12.,
                            metrics: Some(&metrics),
                            codex,
                            weather: Some(&weather),
                            now,
                            ..frame(&music, View::Panel)
                        },
                    )?;
                    selection.advance(dt);
                }
            }
        }
        for pct in [0, 30, 50, 70, 100] {
            let mut motion = TabMotion::new(Tab::Timers);
            motion.select(Tab::Weather);
            let page = pct as f32 / 100.;
            motion.advance(crate::tab_motion::TRAVEL * page);
            r.export(
                &path(&format!("transition-{pct}")),
                &Frame {
                    tab: Tab::Weather,
                    weather: Some(&weather),
                    prior_tab: Some(Tab::Timers),
                    page_reveal: page,
                    tab_motion: Some(&motion),
                    size: render::PANEL,
                    ..frame(&music, View::Panel)
                },
            )?;
        }
        let mut calendar = crate::submenu::Menu::new(Action::Calendar);
        let mut sample = crate::clock::calendar::Calendar::new(Date {
            year: 2026,
            month: 12,
            day: 18,
            weekday: 5,
        });
        sample.import("BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:20261218T090000\nSUMMARY:Revisão\nEND:VEVENT\nBEGIN:VEVENT\nDTSTART:20261218T153000\nSUMMARY:Treino de corrida\nEND:VEVENT\nEND:VCALENDAR");
        calendar.calendar = Some(sample);
        r.export(
            &path("calendar"),
            &Frame {
                tab: Tab::Home,
                submenu: Some((&calendar, 1.)),
                size: (render::PANEL.0, calendar.height()),
                ..frame(&music, View::Panel)
            },
        )?;
        for (name, secs, percent) in [
            ("timer", 158, Some(48)),
            ("timer-ones", 40271, None),
            ("timer-max", 359999, None),
        ] {
            r.export(
                &path(name),
                &Frame {
                    badge: Some(Timer(secs, percent, true)),
                    ..frame(&music, View::Compact)
                },
            )?;
        }
        traffic.traffic = system::traffic::Traffic::demo();
        r.export(
            &path("traffic"),
            &Frame {
                submenu: Some((&traffic, 1.)),
                size: (render::PANEL.0, traffic.height()),
                ..frame(&music, View::Panel)
            },
        )?;
        let mut history = History::default();
        let mut time = Reading::now().0;
        time.hour = 16;
        for (minute, kind) in [
            (24, Kind::Complete),
            (29, Kind::Message),
            (29, Kind::Message),
            (37, Kind::Attention),
        ] {
            time.minute = minute;
            history.record(&Alert::demo(kind), time);
        }
        let mut menu = crate::submenu::Menu::new(Action::AlertHistory);
        menu.set_rows(crate::app::menus::history_rows(&history, Status::Events));
        r.export(
            &path("history"),
            &Frame {
                submenu: Some((&menu, 1.)),
                size: (render::PANEL.0, menu.height()),
                ..frame(&music, View::Panel)
            },
        )?;
        for i in 0..3 {
            let mut order = Tab::ALL;
            order.rotate_left(i as usize);
            r.personalize(i, i, i, order);
            r.export(
                &path(&format!("clock{i}")),
                &Frame {
                    tab: Tab::Home,
                    size: render::size(View::Panel, Tab::Home),
                    ..frame(&music, View::Panel)
                },
            )?;
            r.export(
                &path(&format!("bars{i}")),
                &Frame {
                    compact_bars: Some([3., 7., 14., 11., 18., 9., 13., 5., 7.]),
                    ..frame(&music, View::Compact)
                },
            )?;
        }
        for i in 0..6 {
            r.personalize(0, i, 0, Tab::ALL);
            r.export(&path(&format!("system{i}")), &frame(&music, View::Panel))?;
            if i == 3 {
                for (state, pressed) in [("hover", None), ("pressed", Some(Action::Wifi))] {
                    r.export(
                        &path(&format!("wifi-{state}")),
                        &Frame {
                            hover: Some(Action::Wifi),
                            pressed,
                            ..frame(&music, View::Panel)
                        },
                    )?;
                }
            }
        }
        r.personalize(0, 0, 0, Tab::ALL);
        for (label, badge) in [
            ("work", Work(109)),
            ("ask", Question(241)),
            ("ask-long", Question(359999)),
            ("reply", Question(u64::MAX)),
            ("steam", Transfer(true, Some(73))),
            ("web", Transfer(false, Some(52))),
            ("unknown", Transfer(false, None)),
        ] {
            r.export(
                &path(label),
                &Frame {
                    badge: Some(badge),
                    ..frame(&music, View::Compact)
                },
            )?;
        }
        for (label, item) in [
            (
                "summary",
                Alert::local(
                    Local::Game,
                    "38:17  ·  124 FPS  ·  Minecraft",
                    "1% low 87  ·  Pico CPU 77° GPU 68°",
                ),
            ),
            (
                "bt",
                Alert::local(
                    Local::Bluetooth,
                    "Fones Bluetooth",
                    "Conectado   ·   84% de bateria",
                ),
            ),
            (
                "heat",
                Alert::local(Local::Heat, "Temperatura alta", "GPU 86 °C"),
            ),
            (
                "vol0",
                Alert::local(Local::Volume(0, true, 40), "Mudo", "60"),
            ),
            (
                "vol52",
                Alert::local(Local::Volume(52, false, 40), "Volume", "10"),
            ),
            (
                "vol100",
                Alert::local(Local::Volume(100, false, 40), "Volume", "40"),
            ),
            (
                "done",
                Alert::local(Local::Download, "Navegador", "Download concluído"),
            ),
        ] {
            let alert = Showing {
                item,
                started: Instant::now(),
            };
            r.export(
                &path(label),
                &Frame {
                    alert: Some(&alert),
                    now: alert.started + Duration::from_secs(1),
                    ..frame(&music, View::Notice)
                },
            )?;
        }
        let mut metrics = sample_metrics(Instant::now());
        for (name, mic) in [
            ("mic-active", system::mic::Indicator::InUse),
            ("mic-muted", system::mic::Indicator::Muted),
        ] {
            r.export(
                &path(name),
                &Frame {
                    mic_indicator: Some(mic),
                    badge: Some(Work(89)),
                    ..frame(&music, View::Compact)
                },
            )?;
        }
        let both = [Some(68), Some(54)];
        for (label, badge, temperatures) in [
            ("fixed", None, both),
            ("fixed-cpu", None, [Some(50), None]),
            ("fixed-gpu", None, [None, Some(37)]),
            ("fixed-none", None, [None; 2]),
            ("fixed-work", Some(Work(109)), both),
            ("fixed-ask", Some(Question(241)), both),
            ("fixed-steam", Some(Transfer(true, Some(88))), both),
            ("fixed-max", Some(Work(3600)), [Some(100), Some(105)]),
            ("fixed-four", Some(Work(3600)), [Some(100), Some(105)]),
        ] {
            let mut capsule = crate::app::extras::Capsule::default();
            let mut fixed = sample_metrics(Instant::now());
            fixed.snapshot.temperatures = temperatures;
            fixed.snapshot.sampled = Some(Instant::now());
            if label == "fixed-max" {
                let at = Instant::now();
                fixed.snapshot.cpu = Metric::Available { value: 100., at };
                fixed.snapshot.gpu = fixed.snapshot.cpu;
                fixed.snapshot.vram = fixed.snapshot.ram;
            } else if label == "fixed-four" {
                capsule.visible[2] = false;
                fixed.snapshot.ram = Metric::Available {
                    value: Memory {
                        used: 123_456_000_000,
                        total: Some(128 * 1024 * 1024 * 1024),
                    },
                    at: Instant::now(),
                };
            }
            r.export(
                &path(label),
                &Frame {
                    capsule,
                    metrics: Some(&fixed),
                    metrics_compact: true,
                    size: capsule.size(),
                    badge,
                    ..frame(&music, View::Compact)
                },
            )?;
        }
        metrics.snapshot.temperatures = both;
        metrics.snapshot.sampled = Some(Instant::now());
        let now = Instant::now();
        use crate::activity::Reaction as Effect;
        if dpi == 96 {
            for i in 0..18 {
                r.export(
                    &path(&format!("cloud-{i}")),
                    &Frame {
                        metrics: Some(&metrics),
                        metrics_compact: true,
                        size: render::PINNED,
                        badge: Some(Work(109)),
                        now: now + Duration::from_secs_f32(i as f32 / (18. * 0.72)),
                        ..frame(&music, View::Compact)
                    },
                )?;
            }
        }
        for ms in [0, 80, 160, 240, 320, 400] {
            let tick = now + Duration::from_millis(ms);
            r.export(
                &path(&format!("tick-{ms}")),
                &Frame {
                    badge: Some(Reaction(Effect::Download, now)),
                    now: tick,
                    ..frame(&music, View::Compact)
                },
            )?;
            let demo = Showing {
                item: Alert::demo(Kind::Complete),
                started: now,
            };
            r.export(
                &path(&format!("tick-notice-{ms}")),
                &Frame {
                    alert: Some(&demo),
                    now: tick,
                    ..frame(&music, View::Notice)
                },
            )?;
        }
        for (label, reaction) in [
            ("message", Effect::Message),
            ("download", Effect::Download),
            ("ended", Effect::Ended),
            ("complete", Effect::Complete),
        ] {
            r.export(
                &path(label),
                &Frame {
                    metrics: Some(&metrics),
                    metrics_compact: true,
                    size: render::PINNED,
                    badge: Some(Reaction(reaction, now)),
                    now: now + Duration::from_millis(240),
                    ..frame(&music, View::Compact)
                },
            )?;
        }
        for (label, visible, badge) in [
            ("custom", [true, false, true, true, false], None),
            ("single", [false, false, true, false, false], Some(Work(87))),
            (
                "custom-work",
                [true, false, true, true, true],
                Some(Question(210)),
            ),
        ] {
            let capsule = crate::app::extras::Capsule {
                order: [2, 3, 0, 4, 1],
                visible,
                ..Default::default()
            };
            r.export(
                &path(label),
                &Frame {
                    capsule,
                    metrics: Some(&metrics),
                    metrics_compact: true,
                    size: capsule.size(),
                    badge,
                    ..frame(&music, View::Compact)
                },
            )?;
        }
        for (kind, label) in [
            (Action::Settings, "settings"),
            (Action::Capsule, "capsule"),
            (Action::MetricOrder, "metric-order"),
            (Action::Activities, "activities"),
            (Action::Palette, "palette"),
            (Action::AudioStyle, "audio"),
            (Action::TabOrder, "order"),
        ] {
            let mut menu = crate::submenu::Menu::new(kind);
            menu.set_rows(crate::app::extras::Preferences::default().rows(kind));
            r.export(
                &path(label),
                &Frame {
                    submenu: Some((&menu, 1.0)),
                    size: (render::PANEL.0, menu.height()),
                    ..frame(&music, View::Panel)
                },
            )?;
        }

        metrics.snapshot.sampled = Some(Instant::now());
        metrics.snapshot.temperatures = [None, Some(37)];
        r.export(
            &path("temperature-unavailable"),
            &Frame {
                metrics: Some(&metrics),
                tab: Tab::Performance,
                size: render::PERFORMANCE_PANEL,
                hover: Some(Action::MetricInfo(0)),
                ..frame(&music, View::Panel)
            },
        )?;
        metrics.snapshot.temperatures = both;
        metrics.game_line = Some("Minecraft  ·  38:17  ·  Média 124 FPS  ·  1% low 87".into());
        r.export(
            &path("performance"),
            &Frame {
                metrics: Some(&metrics),
                tab: Tab::Performance,
                size: render::PERFORMANCE_PANEL,
                ..frame(&music, View::Panel)
            },
        )?;
        r.export(
            &path("performance-hint"),
            &Frame {
                tab: Tab::Performance,
                metrics: Some(&metrics),
                size: render::PERFORMANCE_PANEL,
                hover: Some(Action::Select(Tab::Weather)),
                hint: true,
                ..frame(&music, View::Panel)
            },
        )?;
        metrics.charts = true;
        metrics.game_line = None;
        metrics.history.clear();
        let now = Instant::now();
        metrics.snapshot.sampled = Some(now);
        for i in 0..=60 {
            let t = i as f32;
            let mut v = [
                46. + 12. * (t * 0.5).sin() + 8. * (t * 1.8).cos(),
                87. + 8. * (t * 0.24).sin(),
                65. - (60. - t) * 0.4,
                124. + 14. * (t * 0.37).sin(),
                68. + 7. * (t * 0.25).cos(),
                54. + (t * 0.36).cos() * 5.,
            ]
            .map(Some);
            if (18..24).contains(&i) {
                v[3] = None;
            } else if i == 60 {
                v = metrics.snapshot.values(now);
            }
            metrics
                .history
                .push_back((now - Duration::from_secs(60 - i), v));
        }
        for name in ["charts", "charts-empty"] {
            r.export(
                &path(name),
                &Frame {
                    metrics: Some(&metrics),
                    tab: Tab::Performance,
                    size: render::PERFORMANCE_PANEL,
                    now,
                    ..frame(&music, View::Panel)
                },
            )?;
            metrics = Default::default();
            metrics.charts = true;
        }
    }
    Ok(())
}
pub fn edge_previews(dir: &Path) -> Result<()> {
    use crate::app::{edge_notice_pose, EDGE_NOTICE_CLOSE_MS, EDGE_NOTICE_OPEN_MS};
    use crate::notifications::{installed_icon, Alert, Kind, Showing, Source};
    std::fs::create_dir_all(dir)?;
    let music = sample_music();
    let mut item = Alert::demo(Kind::Message);
    item.icon = installed_icon(&Source::Whatsapp);
    let alert = Showing {
        item,
        started: Instant::now(),
    };
    for dpi in [96, 120, 144] {
        let mut renderer = Renderer::new(dpi)?;
        for (open, stage, ms) in [
            (true, "in", EDGE_NOTICE_OPEN_MS),
            (false, "out", EDGE_NOTICE_CLOSE_MS),
        ] {
            for step in 0..=20 {
                let p = step as f32 / 20.0;
                let (size, reveal) = edge_notice_pose(open, p);
                let now = alert.started
                    + if open {
                        Duration::from_millis(ms).mul_f32(p)
                    } else {
                        alert.item.duration()
                    };
                renderer.export(
                    &dir.join(format!("borda-{dpi}-{stage}-{step:02}.bmp")),
                    &Frame {
                        size,
                        reveal,
                        now,
                        edge_notice: true,
                        alert: Some(&alert),
                        ..frame(&music, View::Notice)
                    },
                )?;
            }
        }
        if dpi == 96 {
            for step in 0..=180 {
                let now = alert.started + alert.item.duration().mul_f32(step as f32 / 180.0);
                renderer.export(
                    &dir.join(format!("borda-tempo-{step:03}.bmp")),
                    &Frame {
                        now,
                        edge_notice: true,
                        alert: Some(&alert),
                        ..frame(&music, View::Notice)
                    },
                )?;
            }
        }
    }
    println!("Prévia do aviso a partir da borda em 96, 120 e 144 DPI, com dados de teste.");
    Ok(())
}

pub fn alert_previews(dir: &Path) -> Result<()> {
    use crate::notifications::{installed_icon, Alert, Kind, Showing, Source};
    std::fs::create_dir_all(dir)?;
    let icons = [
        installed_icon(&Source::Whatsapp),
        installed_icon(&Source::Codex),
    ];
    let music = sample_music();
    for (dpi, suffix) in [(96, ""), (120, "-125"), (144, "-150")] {
        let mut renderer = Renderer::new(dpi)?;
        renderer.solid = false;
        for (name, kind) in [
            ("whatsapp", Kind::Message),
            ("grupo", Kind::Message),
            ("previa", Kind::Message),
            ("codex", Kind::Complete),
            ("atencao", Kind::Attention),
            ("neutro", Kind::Other),
            ("sem-icone", Kind::Other),
        ] {
            let mut item = Alert::demo(kind);
            if name == "sem-icone" {
                item.source = Source::identify("demo.chat", "Telegram").unwrap();
            } else {
                item.icon = icons[usize::from(item.source == Source::Codex)].clone();
            }
            if name == "grupo" {
                item.count = 5;
            }
            if name == "previa" {
                item.detail = "Marina · Chego em dez minutos. Te encontro na entrada?".into();
            }
            let started = Instant::now();
            let now = started + item.duration().mul_f32(0.32);
            let alert = Showing { item, started };
            let sample = Frame {
                alert: Some(&alert),
                now,
                ..frame(&music, View::Notice)
            };
            renderer.export(&dir.join(format!("alerta-{name}{suffix}.bmp")), &sample)?;
            if name == "whatsapp" || (dpi == 96 && matches!(name, "atencao" | "codex")) {
                for (stage, open) in [("in", true), ("out", false)] {
                    for step in 0..=20 {
                        let p = step as f32 / 20.0;
                        let (size, reveal) = animation_pose(View::Notice, Tab::System, open, p);
                        let now = if open {
                            started + Duration::from_secs_f32(0.19 * p)
                        } else {
                            started + alert.item.duration()
                        };
                        renderer.export(
                            &dir.join(format!("alerta-{name}-{stage}-{step:02}{suffix}.bmp")),
                            &Frame {
                                size,
                                reveal,
                                now,
                                ..sample
                            },
                        )?;
                    }
                }
                if name == "whatsapp" {
                    for i in 0..=180 {
                        let now = started + alert.item.duration().mul_f32(i as f32 / 180.0);
                        renderer.export(
                            &dir.join(format!("contagem-{i:03}{suffix}.bmp")),
                            &Frame { now, ..sample },
                        )?;
                    }
                }
                for i in 0..=20 {
                    let now = started + alert.item.duration().mul_f32(i as f32 / 20.0);
                    renderer.export(
                        &dir.join(format!("alerta-{name}-tempo-{i:02}{suffix}.bmp")),
                        &Frame { now, ..sample },
                    )?;
                }
            }
        }
    }
    Ok(())
}

pub fn previews(dir: &Path) -> Result<()> {
    alert_previews(dir)?;
    std::fs::create_dir_all(dir)?;
    let music = sample_music();
    performance_previews(dir, &music)?;
    menu_previews(dir, &music)?;
    let mut renderer = Renderer::new(96)?;
    renderer.solid = false;
    renderer.export(
        &dir.join("compacta-repouso.bmp"),
        &frame(&Music::default(), View::Compact),
    )?;
    renderer.export(
        &dir.join("compacta-sem-hora.bmp"),
        &Frame {
            clock: None,
            ..frame(&music, View::Compact)
        },
    )?;
    for (view, name) in [
        (View::Compact, "compacta"),
        (View::Panel, "sistema"),
        (View::Notice, "aviso"),
    ] {
        renderer.export(&dir.join(format!("{name}.bmp")), &frame(&music, view))?;
    }
    let mut media = frame(&music, View::Panel);
    let paused = Music {
        playing: false,
        ..music.clone()
    };
    playback_bar_previews(dir, &music, &paused)?;
    renderer.export(
        &dir.join("compacta-pausada.bmp"),
        &Frame {
            compact_bars: Some(crate::playback_bars::DOTS),
            ..frame(&paused, View::Compact)
        },
    )?;
    media.tab = Tab::Music;
    media.size = render::size(View::Panel, Tab::Music);
    renderer.export(&dir.join("midia.bmp"), &media)?;
    renderer.export(
        &dir.join("midia-pausada.bmp"),
        &Frame {
            music: &paused,
            media_width: 1.0,
            media_volume: Volume::default(),
            ..media
        },
    )?;
    let home = Frame {
        tab: Tab::Home,
        size: render::size(View::Panel, Tab::Home),
        ..frame(&music, View::Panel)
    };
    renderer.export(&dir.join("principal.bmp"), &home)?;
    renderer.export(
        &dir.join("principal-sem-audio.bmp"),
        &Frame {
            volume: Volume::default(),
            mic: Volume::default(),
            ..home
        },
    )?;
    let december = Frame {
        clock: Some(Reading {
            date: Date {
                year: 2026,
                month: 12,
                day: 11,
                weekday: 5,
            },
            hour: 20,
            minute: 1,
        }),
        volume: Volume {
            level: 0.91,
            ..home.volume
        },
        mic: Volume {
            level: 0.98,
            ..home.mic
        },
        ..home
    };
    let mut scaled = Renderer::new(144)?;
    scaled.solid = false;
    for (suffix, renderer) in [("", &mut renderer), ("-150", &mut scaled)] {
        renderer.export(
            &dir.join(format!("principal-dezembro{suffix}.bmp")),
            &december,
        )?;
    }
    let previous = Date {
        year: 2026,
        month: 12,
        day: 31,
        weekday: 4,
    };
    let next = previous.adjacent(true);
    for (name, start, end) in [("data", previous, next), ("data-reverso", next, previous)] {
        for step in 0..=12 {
            let progress = step as f32 / 12.0;
            let transition = Frame {
                clock: Some(Reading {
                    date: end,
                    hour: 0,
                    minute: 0,
                }),
                date_motion: Some((start, progress)),
                ..home
            };
            renderer.export(&dir.join(format!("{name}-{step:02}.bmp")), &transition)?;
            scaled.export(&dir.join(format!("{name}-{step:02}-150.bmp")), &transition)?;
        }
    }
    for (direction, from, to) in [
        ("musica-principal", Tab::Home, Tab::Music),
        ("musica", Tab::System, Tab::Music),
        ("sistema", Tab::Music, Tab::System),
        ("principal", Tab::System, Tab::Home),
    ] {
        let mut tab_motion = TabMotion::new(from);
        tab_motion.select(to);
        for step in 0..=45 {
            renderer.export(
                &dir.join(format!("tab_motion-{direction}-{step:02}.bmp")),
                &Frame {
                    tab: to,
                    tab_motion: Some(&tab_motion),
                    hover: Some(Action::Select(to)),
                    pressed: (step < 5).then_some(Action::Select(to)),
                    size: render::size(View::Panel, to),
                    ..frame(&music, View::Panel)
                },
            )?;
            tab_motion.advance(0.02);
        }
        let mut tab_motion = TabMotion::new(from);
        tab_motion.select(to);
        for step in 0_u8..=12 {
            let progress = f32::from(step) / 12.0;
            let size = tab_resize_pose(render::size(View::Panel, from), to, progress);
            let page_reveal =
                progress * crate::app::TAB_RESIZE.as_secs_f32() / crate::tab_motion::TRAVEL;
            let transition = Frame {
                tab: to,
                size,
                tab_motion: Some(&tab_motion),
                prior_tab: Some(from),
                page_reveal,
                ..december
            };
            for (suffix, renderer) in [("", &mut renderer), ("-150", &mut scaled)] {
                renderer.export(
                    &dir.join(format!("trocar-{direction}-{step:02}{suffix}.bmp")),
                    &transition,
                )?;
            }
            tab_motion.advance(crate::app::TAB_RESIZE.as_secs_f32() / 12.0);
        }
    }
    renderer.export(
        &dir.join("midia-hover.bmp"),
        &Frame {
            media_width: 1.0,
            ..media
        },
    )?;
    let long = Music {
        title: "Uma faixa com título comprido que precisa caber antes dos controles".into(),
        artist: "Intérprete e colaboradores com um nome extenso".into(),
        cover: None,
        progress: None,
        ..music.clone()
    };
    for (name, sample) in [
        ("Principal", &home),
        ("Musica", &media),
        ("Sistema", &frame(&music, View::Panel)),
    ] {
        for tab in Tab::ALL {
            renderer.export(
                &dir.join(format!("dica-{name}-{}.bmp", tab.index())),
                &Frame {
                    hover: Some(Action::Select(tab)),
                    hint: true,
                    ..*sample
                },
            )?;
        }
    }
    for (name, action) in [
        ("titulo", Action::TrackInfo(false)),
        ("artista", Action::TrackInfo(true)),
    ] {
        renderer.export(
            &dir.join(format!("dica-{name}.bmp")),
            &Frame {
                music: &long,
                hover: Some(action),
                hint: true,
                ..media
            },
        )?;
    }
    renderer.export(
        &dir.join("sem-titulo.bmp"),
        &Frame {
            music: &Music {
                title: String::new(),
                ..music.clone()
            },
            ..media
        },
    )?;
    for open in [true, false] {
        for step in 0..=20 {
            let p = step as f32 / 20.0;
            for (name, sample) in [
                ("principal", &home),
                ("musica", &media),
                ("sistema", &frame(&music, View::Panel)),
                ("aviso", &frame(&long, View::Notice)),
            ] {
                let (size, reveal) = animation_pose(sample.view, sample.tab, open, p);
                renderer.export(
                    &dir.join(format!(
                        "{}-{name}-{step:02}.bmp",
                        if open { "abrir" } else { "fechar" }
                    )),
                    &Frame {
                        size,
                        reveal,
                        page_reveal: reveal,
                        ..*sample
                    },
                )?;
            }
        }
    }
    renderer.export(
        &dir.join("midia-longa.bmp"),
        &Frame {
            music: &long,
            ..media
        },
    )?;
    renderer.export(
        &dir.join("midia-ausente.bmp"),
        &Frame {
            music: &Music::default(),
            ..media
        },
    )?;
    for (name, opacity) in [(65, 0.65), (72, 0.72), (75, 0.75), (80, 0.80)] {
        renderer.panel_opacity = opacity;
        renderer.export(&dir.join(format!("opacidade-{name}.bmp")), &home)?;
    }
    renderer.panel_opacity = 0.75;
    let mut scaled125 = Renderer::new(120)?;
    scaled125.solid = false;
    scaled125.export(&dir.join("principal-125.bmp"), &home)?;
    scaled125.export(&dir.join("midia-125.bmp"), &media)?;
    scaled125.export(&dir.join("sistema-125.bmp"), &frame(&music, View::Panel))?;
    let mut system = frame(&music, View::Panel);
    renderer.export(
        &dir.join("sistema-hover.bmp"),
        &Frame {
            hover: Some(Action::Output),
            hint: true,
            pressed: Some(Action::Wifi),
            output: "Alto-falantes (Dispositivo de áudio de alta definição)",
            ..system
        },
    )?;
    renderer.export(
        &dir.join("radio-ativo.bmp"),
        &Frame {
            hover: Some(Action::Wifi),
            hint: true,
            connections: Connections {
                wifi: RadioStatus::On,
                bluetooth: RadioStatus::On,
            },
            ..system
        },
    )?;
    for value in [0, 1, 2, 5, 10, 15, 20, 25, 52, 100] {
        system.volume.level = value as f32 / 100.0;
        renderer.export(&dir.join(format!("volume-{value}.bmp")), &system)?;
        renderer.export(
            &dir.join(format!("ajuste-{value}.bmp")),
            &Frame {
                dragging: Some(Action::Volume),
                ..system
            },
        )?;
        renderer.export(
            &dir.join(format!("mic-{value}.bmp")),
            &Frame {
                dragging: Some(Action::MicVolume),
                mic: system.volume,
                ..home
            },
        )?;
    }
    let mut bars = [Liquid::at(0.18), Liquid::at(0.8), Liquid::at(0.18)];
    system.volume.level = 1.0;
    system.mic.level = 0.0;
    media.media_volume.level = 1.0;
    for index in 0..30 {
        system.liquid = Some(bars);
        system.dragging = (index < 7).then_some(Action::Volume);
        renderer.export(&dir.join(format!("slosh-{index:02}.bmp")), &system)?;
        renderer.export(
            &dir.join(format!("slosh-midia-{index:02}.bmp")),
            &Frame {
                liquid: Some(bars),
                media_width: 1.0,
                ..media
            },
        )?;
        for (bar, level) in bars.iter_mut().zip([1.0, 0.0, 1.0]) {
            bar.advance(level, 1.0 / 60.0);
        }
    }
    system.volume.available = false;
    system.liquid = None;
    system.mic.level = 0.66;
    system.connections = Connections {
        wifi: RadioStatus::Off,
        bluetooth: RadioStatus::Unknown,
    };
    system.output = "";
    system.hover = Some(Action::Bluetooth);
    renderer.export(&dir.join("sistema-indisponivel.bmp"), &system)?;
    system.radio_failed = true;
    renderer.export(&dir.join("sistema-erro.bmp"), &system)?;
    for open in [true, false] {
        for progress in [0, 25, 50, 75, 100] {
            let (size, reveal) =
                animation_pose(View::Panel, Tab::Home, open, progress as f32 / 100.0);
            let transition = Frame {
                tab: Tab::Home,
                size,
                reveal,
                page_reveal: reveal,
                ..december
            };
            let name = if open { "abrir" } else { "recolher" };
            renderer.export(&dir.join(format!("{name}-{progress:03}.bmp")), &transition)?;
            scaled.export(
                &dir.join(format!("{name}-{progress:03}-150.bmp")),
                &transition,
            )?;
        }
    }
    let changed_music = Music {
        title: "Depois do horizonte".into(),
        artist: "Lua".into(),
        cover: music.cover.as_ref().map(|art| {
            let mut pixels = art.pixels.clone();
            for px in pixels.chunks_exact_mut(4) {
                px.swap(0, 2);
            }
            std::sync::Arc::new(Cover {
                pixels,
                width: art.width,
                height: art.height,
            })
        }),
        ..music.clone()
    };
    let mut volume_motion = Liquid::at(0.58);
    for i in 0..=4 {
        let elapsed = Duration::from_micros(i * 52_500);
        renderer.export(
            &dir.join(format!("faixa-{i}.bmp")),
            &Frame {
                music: &changed_music,
                track_motion: Some((&music, elapsed)),
                ..media
            },
        )?;
        renderer.export(
            &dir.join(format!("pausa-{i}.bmp")),
            &Frame {
                music: &paused,
                track_motion: Some((&music, Duration::from_millis(i * 40))),
                ..media
            },
        )?;
        renderer.export(
            &dir.join(format!("minuto-{i}.bmp")),
            &Frame {
                clock_motion: Some((
                    Reading {
                        minute: 7,
                        ..home.clock.unwrap()
                    },
                    Duration::from_millis(i * 40),
                )),
                ..home
            },
        )?;
        let f = i as f32 * 0.25;
        for (open, label) in [(true, "abrir"), (false, "recolher")] {
            let (size, reveal) = animation_pose(View::Panel, Tab::Music, open, f);
            renderer.export(
                &dir.join(format!("movimento-midia-{label}-{i}.bmp")),
                &Frame {
                    size,
                    reveal,
                    page_reveal: reveal,
                    ..media
                },
            )?;
        }
        renderer.export(
            &dir.join(format!("volume-midia-{i}.bmp")),
            &Frame {
                media_width: 1.0 - (1.0 - f).powi(3),
                liquid: Some([Liquid::at(0.65), Liquid::at(0.4), volume_motion]),
                ..media
            },
        )?;
        for _ in 0..4 {
            volume_motion.advance(0.82, 0.016);
        }
    }
    for step in 0..=4 {
        let age = Duration::from_millis(step * 39);
        renderer.export(
            &dir.join(format!("radio-{step}.bmp")),
            &Frame {
                radio_motion: Some((
                    Connections {
                        wifi: RadioStatus::Off,
                        bluetooth: RadioStatus::Off,
                    },
                    age,
                )),
                ..frame(&music, View::Panel)
            },
        )?;
        renderer.export(
            &dir.join(format!("mudo-{step}.bmp")),
            &Frame {
                volume: Volume {
                    muted: true,
                    ..home.volume
                },
                mute_motion: [Some((0., age)), None, None],
                ..home
            },
        )?;
    }
    for reverse in [false, true] {
        let (size, reveal) = reversal_pose(Tab::Home, reverse);
        renderer.export(
            &dir.join(format!("inversao-{}.bmp", u8::from(reverse))),
            &Frame {
                size,
                reveal,
                page_reveal: reveal,
                ..home
            },
        )?;
    }
    renderer.solid = true;
    renderer.export(&dir.join("alto-contraste.bmp"), &home)?;
    renderer.solid = false;
    for (open, name) in [(true, "aviso-entrando"), (false, "aviso-saindo")] {
        let (size, reveal) = animation_pose(View::Notice, Tab::System, open, 0.35);
        renderer.export(
            &dir.join(format!("{name}.bmp")),
            &Frame {
                size,
                reveal,
                ..frame(&music, View::Notice)
            },
        )?;
    }
    scaled.export(&dir.join("principal-150.bmp"), &home)?;
    scaled.export(&dir.join("compacta-150.bmp"), &frame(&music, View::Compact))?;
    scaled.export(
        &dir.join("midia-150.bmp"),
        &Frame {
            music: &long,
            ..media
        },
    )?;
    scaled.export(&dir.join("sistema-150.bmp"), &frame(&music, View::Panel))?;
    let mut tab_motion = TabMotion::new(Tab::Music);
    tab_motion.select(Tab::System);
    for _ in 0..14 {
        tab_motion.advance(0.02);
    }
    scaled.export(
        &dir.join("tab_motion-centro-150.bmp"),
        &Frame {
            tab_motion: Some(&tab_motion),
            ..frame(&music, View::Panel)
        },
    )?;
    println!(
        "Exportações Direct2D da própria Ilha, 96, 120 e 144 DPI. Nenhum fundo de tela foi lido."
    );
    Ok(())
}

fn playback_bar_previews(dir: &Path, playing: &Music, paused: &Music) -> Result<()> {
    use crate::playback_bars::PlaybackBars;
    let start = Instant::now();
    let tick = Duration::from_millis(33);
    let mut renderer = Renderer::new(96)?;
    renderer.solid = false;
    let mut bars = PlaybackBars::default();
    for index in 0..=30 {
        let now = start + tick * index;
        let active = !(13..20).contains(&index);
        let music = if active { playing } else { paused };
        bars.update(now, active, || None);
        renderer.export(
            &dir.join(format!("barrinhas-{index:02}.bmp")),
            &Frame {
                compact_bars: Some(bars.heights),
                ..frame(music, View::Compact)
            },
        )?;
    }
    Ok(())
}

fn menu_previews(dir: &Path, music: &Music) -> Result<()> {
    use crate::submenu::{DeviceIcon, Hit, Menu, Row, Target};
    for (dpi, suffix) in [(96, ""), (120, "-125"), (144, "-150")] {
        let mut renderer = Renderer::new(dpi)?;
        renderer.solid = false;
        for (kind, file) in [
            (Action::Input, "entrada"),
            (Action::Output, "saida"),
            (Action::Mixer, "mixer"),
            (Action::Wifi, "wifi"),
            (Action::Bluetooth, "bluetooth"),
            (Action::Alerts, "avisos"),
        ] {
            let mut menu = Menu::new(kind);
            let rows = match kind {
                Action::Input | Action::Output => {
                    let examples = if kind == Action::Input {
                        [
                            ("Arranjo de microfones", DeviceIcon::Mic),
                            ("Microfone de headset USB", DeviceIcon::Headphones),
                            (
                                "Interface USB de áudio com entrada estéreo e nome comprido",
                                DeviceIcon::Mic,
                            ),
                        ]
                    } else {
                        [
                            (
                                "Alto-falantes (Áudio de alta definição)",
                                DeviceIcon::Speaker,
                            ),
                            ("Headset sem fio para jogos", DeviceIcon::Headphones),
                            ("Monitor externo HDMI", DeviceIcon::Display),
                        ]
                    };
                    examples
                        .into_iter()
                        .enumerate()
                        .map(|(i, (label, icon))| {
                            let mut row = Row::new(
                                Target::Device(i.to_string()),
                                label,
                                if i == 0 { "Padrão de multimídia" } else { "" },
                            );
                            row.highlighted = i == 0;
                            row.device_icon = icon;
                            row
                        })
                        .collect()
                }
                Action::Mixer => [
                    (
                        "Spotify",
                        "Alto-falantes (Áudio de alta definição)",
                        0.52,
                        false,
                    ),
                    ("Mozilla Firefox", "Headset sem fio para jogos", 1.0, false),
                    (
                        "Sons do sistema",
                        "Alto-falantes (Áudio de alta definição)",
                        0.0,
                        false,
                    ),
                    ("Sons do sistema", "Monitor externo HDMI", 0.33, true),
                    (
                        "Aplicativo com título bem comprido para verificar elipse",
                        "Monitor externo HDMI",
                        0.09,
                        false,
                    ),
                    ("Editor de vídeo", "Monitor externo HDMI", 0.7, false),
                ]
                .into_iter()
                .enumerate()
                .map(|(i, (label, detail, level, muted))| {
                    let mut row = Row::new(
                        Target::Session((detail.into(), i.to_string())),
                        label,
                        detail,
                    );
                    row.volume = Volume {
                        level,
                        muted,
                        available: true,
                    };
                    row
                })
                .collect(),
                Action::Alerts => crate::app::menus::notification_rows(
                    crate::notifications::Options::default(),
                    crate::notifications::Status::Off,
                ),
                Action::Wifi => vec![
                    Row::new(Target::Info, "Conectado", "Rede de teste"),
                    Row::new(Target::Radio, "Desativar Wi-Fi", ""),
                ],
                Action::Bluetooth => {
                    let mut device = Row::new(
                        Target::Info,
                        "Teclado de teste",
                        "Conectado   ·   84% de bateria",
                    );
                    device.highlighted = true;
                    device.battery = Some(84);
                    vec![
                        Row::new(Target::Info, "Ativado", ""),
                        Row::new(Target::Radio, "Desativar Bluetooth", ""),
                        device,
                        Row::new(Target::Info, "Fones de teste", "Pareado"),
                        Row::new(Target::Refresh, "Atualizar dispositivos", ""),
                    ]
                }
                _ => unreachable!(),
            };
            menu.set_rows(rows);
            menu.hover = Some(if kind == Action::Mixer {
                Hit::Mute(0)
            } else if kind == Action::Alerts {
                Hit::Row(0)
            } else {
                Hit::Row(1)
            });
            let save = |renderer: &mut Renderer, name: &str, menu: &Menu, p: f32, height: f32| {
                renderer.export(
                    &dir.join(format!("menu-{name}{suffix}.bmp")),
                    &Frame {
                        submenu: Some((menu, p)),
                        size: (render::PANEL.0, height),
                        ..frame(music, View::Panel)
                    },
                )
            };
            save(&mut renderer, file, &menu, 1.0, menu.height())?;
            if kind == Action::Alerts {
                menu.hover = None;
                menu.set_rows(crate::app::menus::notification_rows(
                    crate::notifications::Options {
                        enabled: true,
                        ..Default::default()
                    },
                    crate::notifications::Status::Poll,
                ));
                save(&mut renderer, "avisos-ativos", &menu, 1.0, menu.height())?;
                use crate::notifications::{Catalog, Options, Rules, Source};
                let mut catalog = Catalog::default();
                for app in ["Discord", "Spotify", "Steam", "Telegram"] {
                    catalog.observe(Source::identify(app, app).unwrap());
                }
                let mut apps = Menu::new(Action::AlertApps);
                let mut opts = Options {
                    enabled: true,
                    ..Default::default()
                };
                let mut rules = Rules::default();
                rules.set(&mut opts, "Discord", false);
                apps.set_rows(crate::app::menus::app_rows(
                    &catalog,
                    opts,
                    &rules,
                    catalog.recent.as_deref(),
                    false,
                ));
                save(&mut renderer, "aplicativos", &apps, 1.0, apps.height())?;
                renderer.export(
                    &dir.join(format!("sistema-avisos-ativos{suffix}.bmp")),
                    &Frame {
                        alerts_active: true,
                        ..frame(music, View::Panel)
                    },
                )?;
            }
            if matches!(kind, Action::Mixer | Action::Input) {
                let prior = menu.hover;
                menu.hover = Some(if kind == Action::Mixer {
                    Hit::Detail(0)
                } else {
                    Hit::Row(2)
                });
                save(
                    &mut renderer,
                    &format!("{file}-nome"),
                    &menu,
                    1.0,
                    menu.height(),
                )?;
                menu.hover = prior;
            }
            if kind == Action::Bluetooth && dpi == 96 {
                menu.set_rows(vec![
                    Row::new(Target::Info, "Desativado", ""),
                    Row::new(Target::Radio, "Ativar Bluetooth", ""),
                    Row::new(Target::Info, "Fones de teste", "Pareado"),
                    Row::new(Target::Refresh, "Atualizar dispositivos", ""),
                ]);
                save(
                    &mut renderer,
                    "bluetooth-desativado",
                    &menu,
                    1.0,
                    menu.height(),
                )?;
                menu.set_rows(vec![
                    Row::new(Target::Info, "Indisponível", ""),
                    Row::new(
                        Target::Info,
                        "Lista indisponível",
                        "O Windows não forneceu os dispositivos",
                    ),
                    Row::new(Target::Refresh, "Atualizar dispositivos", ""),
                ]);
                save(
                    &mut renderer,
                    "bluetooth-indisponivel",
                    &menu,
                    1.0,
                    menu.height(),
                )?;
            }
            if kind == Action::Mixer && dpi == 96 {
                let h = render::size(View::Panel, Tab::System).1;
                for (name, part) in [("inicio", 0.0), ("meio", 0.60), ("fim", 1.0)] {
                    save(
                        &mut renderer,
                        &format!("mixer-{name}"),
                        &menu,
                        part,
                        h + (menu.height() - h) * part,
                    )?;
                }
                menu.scroll = menu.max_scroll();
                save(&mut renderer, "mixer-rolado", &menu, 1.0, menu.height())?;
            }
        }
    }
    Ok(())
}

fn sample_metrics(now: Instant) -> Display {
    let mut snapshot = Snapshot {
        cpu: Metric::Available {
            value: 46.0,
            at: now,
        },
        gpu: Metric::Available {
            value: 87.0,
            at: now,
        },
        ram: Metric::Available {
            value: Memory {
                used: 10_382_000_000,
                total: Some(16_000_000_000),
            },
            at: now,
        },
        vram: Metric::Available {
            value: Memory {
                used: 6_144_000_000,
                total: Some(8_000_000_000),
            },
            at: now,
        },
        fps: Metric::Available {
            value: 124.0,
            at: now,
        },
        ..Snapshot::default()
    };
    for i in 0..40 {
        let at = now - Duration::from_millis((39 - i) * 250);
        snapshot.trend.push_back((
            at,
            114.0 + 10.0 * (i as f32 * 0.7).cos() + 4.0 * (i as f32 * 0.3).sin(),
        ));
    }
    let mut metrics = Display::default();
    metrics.update(snapshot, now, false);
    metrics
}

fn performance_previews(dir: &Path, music: &Music) -> Result<()> {
    let now = Instant::now();
    let mut metrics = sample_metrics(now);
    for (dpi, suffix) in [(96, ""), (120, "-125"), (144, "-150")] {
        let mut renderer = Renderer::new(dpi)?;
        renderer.solid = false;
        let render = |renderer: &mut Renderer,
                      name: &str,
                      view: View,
                      size,
                      reveal,
                      metrics: &Display,
                      compact| {
            renderer.export(
                &dir.join(format!("desempenho-{name}{suffix}.bmp")),
                &Frame {
                    now,
                    tab: Tab::Performance,
                    metrics: Some(metrics),
                    metrics_compact: compact,
                    size,
                    reveal,
                    page_reveal: 1.0,
                    ..frame(music, view)
                },
            )
        };
        metrics.pinned = false;
        render(
            &mut renderer,
            "aberto",
            View::Panel,
            render::PERFORMANCE_PANEL,
            1.0,
            &metrics,
            false,
        )?;
        metrics.pinned = true;
        render(
            &mut renderer,
            "fixado",
            View::Panel,
            render::PERFORMANCE_PANEL,
            1.0,
            &metrics,
            true,
        )?;
        render(
            &mut renderer,
            "compacto",
            View::Compact,
            render::PINNED,
            0.0,
            &metrics,
            true,
        )?;
        for i in 0..=4 {
            let p = i as f32 * 0.25;
            let (size, reveal) = crate::app::pinned_pose(p);
            render(
                &mut renderer,
                &format!("movimento-{i}"),
                View::Panel,
                size,
                reveal,
                &metrics,
                true,
            )?;
        }
        metrics.pinned = false;
        render(
            &mut renderer,
            "normal",
            View::Compact,
            render::COMPACT,
            0.0,
            &metrics,
            false,
        )?;
        let mut unavailable = Display::default();
        unavailable.update(
            Snapshot {
                cpu: Metric::Available {
                    value: 0.0,
                    at: now,
                },
                gpu: Metric::Available {
                    value: 100.0,
                    at: now,
                },
                ram: Metric::Available {
                    value: Memory {
                        used: 0,
                        total: None,
                    },
                    at: now,
                },
                vram: Metric::Available {
                    value: Memory {
                        used: 8_000_000_000,
                        total: Some(8_000_000_000),
                    },
                    at: now,
                },
                fps: Metric::Unavailable("Nenhum quadro exibido recebido do PresentMon"),
                ..Snapshot::default()
            },
            now,
            false,
        );
        render(
            &mut renderer,
            "limites",
            View::Panel,
            render::PERFORMANCE_PANEL,
            1.0,
            &unavailable,
            false,
        )?;
    }
    Ok(())
}

fn verify_platform(hwnd: HWND) -> Result<()> {
    unsafe {
        let foreground = GetForegroundWindow();
        require(
            GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WINDOW_STYLE.0 == WINDOW_STYLE.0,
            "Estilos Win32 divergentes.",
        )?;
        require(
            !IsWindowVisible(hwnd).as_bool(),
            "A janela deveria nascer oculta.",
        )?;
        require(
            SendMessageW(hwnd, WM_MOUSEACTIVATE, None, None).0 == MA_NOACTIVATE as isize,
            "Clique pode ativar.",
        )?;
        let music = sample_music();
        for dpi in [96, 144] {
            let mut renderer = Renderer::new(dpi)?;
            for (view, tab) in [
                (View::Compact, Tab::System),
                (View::Panel, Tab::Home),
                (View::Panel, Tab::System),
                (View::Panel, Tab::Music),
                (View::Notice, Tab::Music),
            ] {
                let (center, top) = (400, 0);
                let size = render::size(view, tab);
                let style = WINDOW_STYLE.0
                    | if view == View::Notice {
                        WS_EX_TRANSPARENT.0
                    } else {
                        0
                    };
                SetWindowLongW(hwnd, GWL_EXSTYLE, style as i32);
                let extent = renderer.present(
                    hwnd,
                    center,
                    top,
                    &Frame {
                        tab,
                        size,
                        ..frame(&music, view)
                    },
                )?;
                set_visible(hwnd, true)?;
                require(
                    IsWindowVisible(hwnd).as_bool(),
                    "Janela deveria estar visível.",
                )?;
                let mut bounds = RECT::default();
                GetWindowRect(hwnd, &mut bounds)?;
                require(
                    bounds.left == center - extent.cx / 2
                        && bounds.top == top
                        && bounds.right - bounds.left == extent.cx
                        && bounds.bottom - bounds.top == extent.cy,
                    "Geometria física divergente.",
                )?;
                require(
                    renderer.contains(size.0 * 0.5, 0.5) && !renderer.contains(0.5, size.1 - 0.5),
                    "Área da forma não corresponde ao encaixe.",
                )?;
                if view == View::Compact {
                    for x in [9.0, size.0 - 9.0] {
                        require(
                            renderer.contains(x, 0.5) && !renderer.contains(x, size.1 * 0.5),
                            "Os cantos superiores precisam se alargar junto ao topo.",
                        )?;
                    }
                }
                set_visible(hwnd, false)?;
                require(!IsWindowVisible(hwnd).as_bool(), "Janela deveria recolher.")?;
                require(
                    GetForegroundWindow() == foreground,
                    "O primeiro plano mudou no desktop isolado.",
                )?;
            }
            for open in [true, false] {
                for progress in [0.0, 0.2, 0.4, 0.6, 0.8, 1.0] {
                    let (size, reveal) = animation_pose(View::Panel, Tab::Home, open, progress);
                    let extent = renderer.present(
                        hwnd,
                        400,
                        0,
                        &Frame {
                            tab: Tab::Home,
                            size,
                            reveal,
                            page_reveal: reveal,
                            ..frame(&music, View::Panel)
                        },
                    )?;
                    let mut area = RECT::default();
                    GetWindowRect(hwnd, &mut area)?;
                    require(
                        area.top == 0 && area.left == 400 - extent.cx / 2,
                        "A transição perdeu o alinhamento do topo.",
                    )?;
                }
            }
        }
        println!("Desktop isolado: compacto, Principal, Sistema, Mídia, aviso e transições centralizados, y=0, a 96 e 144 DPI. Show/hide, MA_NOACTIVATE e primeiro plano estável.");
        let mut renderer = Renderer::new(96)?;
        let now = Instant::now();
        let metrics = sample_metrics(now);
        for tab in Tab::ALL {
            let frame = Frame {
                metrics: Some(&metrics),
                now,
                tab,
                size: render::size(View::Panel, tab),
                ..frame(&music, View::Panel)
            };
            let mut durations = Vec::with_capacity(240);
            for index in 0..260 {
                let at = Instant::now();
                renderer.present(hwnd, 400, 0, &frame)?;
                if index >= 20 {
                    durations.push(at.elapsed().as_secs_f64() * 1000.0);
                }
            }
            durations.sort_by(f64::total_cmp);
            println!(
                "{tab:?}: 240 envios à janela oculta, mediana {:.3} ms, p95 {:.3} ms.",
                durations[119], durations[227]
            );
        }
    }
    Ok(())
}

pub(crate) fn isolated(test: impl FnOnce() -> Result<()> + Send + 'static) -> Result<()> {
    unsafe {
        let name = HSTRING::from(format!("IlhaTeste-{}", std::process::id()));
        let desktop = CreateDesktopW(
            &name,
            PCWSTR::null(),
            None,
            DESKTOP_CONTROL_FLAGS(0),
            DESKTOP_CREATEWINDOW.0
                | DESKTOP_CREATEMENU.0
                | DESKTOP_READOBJECTS.0
                | DESKTOP_WRITEOBJECTS.0,
            None,
        )?;
        // The test never switches the input desktop.
        let handle = desktop.0 as usize;
        let worker = std::thread::spawn(move || {
            SetThreadDesktop(HDESK(handle as *mut _))?;
            RoInitialize(RO_INIT_MULTITHREADED)?;
            let result = test();
            RoUninitialize();
            result
        });
        let result = worker.join().unwrap_or_else(|_| {
            Err(Error::new(
                HRESULT(0x80004005u32 as i32),
                "A prova de janela foi interrompida.",
            ))
        });
        let _ = CloseDesktop(desktop);
        result
    }
}

pub fn window() -> Result<()> {
    isolated(|| unsafe {
        let hwnd = create_window()?;
        let result = verify_platform(hwnd).and_then(|_| verify_translucent_window(hwnd));
        let _ = DestroyWindow(hwnd);
        result
    })
}

unsafe fn verify_translucent_window(hwnd: HWND) -> Result<()> {
    unsafe extern "system" fn scene(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        use windows::Win32::Graphics::Gdi::*;
        if message == WM_PAINT {
            let mut paint = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut paint);
            let mut client = RECT::default();
            let _ = GetClientRect(hwnd, &mut client);
            for (i, tone) in [0xfefefe, 0x241912, 0xac7020, 0x4540d6]
                .into_iter()
                .enumerate()
            {
                let brush = CreateSolidBrush(COLORREF(tone));
                let left = client.right * i as i32 / 4;
                let right = client.right * (i + 1) as i32 / 4;
                FillRect(
                    hdc,
                    &RECT {
                        left,
                        right,
                        ..client
                    },
                    brush,
                );
                let _ = DeleteObject(brush.into());
            }
            let _ = SetBkMode(hdc, TRANSPARENT);
            let mut label = [84u16, 69, 83, 84, 69];
            let _ = DrawTextW(
                hdc,
                &mut label,
                &mut client,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            let _ = EndPaint(hwnd, &paint);
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, message, wp, lp)
    }
    let class = windows::core::w!("IlhaTesteMaterial");
    let instance = windows::Win32::System::LibraryLoader::GetModuleHandleW(None)?;
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(scene),
        hInstance: instance.into(),
        lpszClassName: class,
        ..Default::default()
    });
    let background = CreateWindowExW(
        WS_EX_NOACTIVATE,
        class,
        PCWSTR::null(),
        WS_POPUP,
        100,
        0,
        600,
        226,
        None,
        None,
        None,
        None,
    )?;
    let result = (|| {
        let foreground = GetForegroundWindow();
        let mut renderer = Renderer::new(96)?;
        renderer.solid = false;
        let music = sample_music();
        let frame = Frame {
            tab: Tab::Home,
            size: render::size(View::Panel, Tab::Home),
            ..frame(&music, View::Panel)
        };
        let _ = ShowWindow(background, SW_SHOWNOACTIVATE);
        let _ = InvalidateRect(Some(background), None, false);
        let _ = UpdateWindow(background);
        renderer.present(hwnd, 400, 0, &frame)?;
        set_visible(hwnd, true)?;
        let mut before = RECT::default();
        GetWindowRect(hwnd, &mut before)?;
        for x in [100, 155, 65] {
            SetWindowPos(
                background,
                Some(HWND_BOTTOM),
                x,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE,
            )?;
            let mut after = RECT::default();
            GetWindowRect(hwnd, &mut after)?;
            require(
                before == after && GetForegroundWindow() == foreground,
                "O fundo deslocou ou ativou a Ilha.",
            )?;
            require(
                IsWindowVisible(background).as_bool()
                    && GetWindow(hwnd, GW_HWNDNEXT)? == background,
                "A cena de teste perdeu a ordem das janelas.",
            )?;
        }
        set_visible(hwnd, false)?;
        println!("A janela de teste deslocou-se sob a Ilha parada, em desktop isolado, sem leitura de pixels da tela.");
        Ok(())
    })();
    let _ = DestroyWindow(background);
    result
}

pub fn idle(view: View, performance: bool) -> Result<()> {
    isolated(move || unsafe { crate::app::run_window(Some(view), false, performance) })
}

#[test]
#[ignore = "Medição local de desenho Direct2D, sem janela"]
fn measure_panels() -> Result<()> {
    use crate::codex::{Limits, Window};
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let measure = || -> Result<()> {
        let music = sample_music();
        let now = Instant::now();
        let weather = crate::weather::Watch::demo();
        let metrics = sample_metrics(now);
        let mut r = Renderer::new(96)?;
        let sample = battery_samples();
        for (i, tab) in Tab::ALL.into_iter().chain([Tab::Home]).enumerate() {
            let batteries = if i == Tab::ALL.len() {
                &sample[..2]
            } else {
                &[]
            };
            let mut f = Frame {
                batteries,
                tab,
                size: render::size(View::Panel, tab),
                weather: Some(&weather),
                metrics: Some(&metrics),
                codex: crate::app::codex_panel::Panel {
                    limits: Some(Limits {
                        primary: Some(Window {
                            remaining: 87,
                            minutes: 10080,
                            reset: None,
                        }),
                        secondary: None,
                    }),
                    ..Default::default()
                },
                ..frame(&music, View::Panel)
            };
            let mut times = Vec::with_capacity(240);
            for i in 0..260 {
                f.now = now + Duration::from_millis(i * 8);
                let start = Instant::now();
                r.draw(&f)?;
                if i >= 20 {
                    times.push(start.elapsed().as_micros());
                }
            }
            times.sort_unstable();
            println!(
                "{tab:?} 96 DPI ({} baterias) p50 {} us p95 {} us",
                batteries.len(),
                times[119],
                times[227]
            );
        }
        Ok(())
    };
    let result = measure();
    unsafe {
        RoUninitialize();
    }
    result
}
