// Opt-in exports of the native renderer with a deterministic clock and local fixtures.
use super::*;

#[test]
#[ignore = "Synthetic review of the native renderer"]
fn replay() -> Result<()> {
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let res = run_review();
    unsafe {
        RoUninitialize();
    }
    res
}

fn run_review() -> Result<()> {
    use std::fmt::Write;
    use Tab::*;
    let out =
        std::path::PathBuf::from(std::env::var_os("ILHA_REVIEW").expect("empty output folder"));
    std::fs::create_dir(&out)?;
    let now = Instant::now();
    let music = sample_music();
    let date = Date {
        year: 2026,
        month: 12,
        day: 20,
        weekday: 0,
    };
    let today = Reading {
        date,
        hour: 10,
        minute: 53,
    };
    let metrics = sample_metrics(now);
    let weather = crate::weather::Watch::demo();
    let order = [Home, Music, Performance, Codex, System, Timers, Weather];
    let mut log = String::from("kind,action,frame,ms,left,right,a,b,height,progress,page,alpha\n");
    let fixture = |tab| Frame {
        tab,
        size: render::size(View::Panel, tab),
        clock: Some(today),
        volume: Volume {
            level: 1.,
            muted: false,
            available: true,
        },
        mic: Volume {
            level: 0.82,
            muted: false,
            available: true,
        },
        connections: Connections {
            wifi: RadioStatus::Unknown,
            bluetooth: RadioStatus::On,
        },
        output: "Alto-falantes (USB)",
        input: "Microfone (Realtek Audio)",
        alerts_active: true,
        metrics: Some(&metrics),
        ..frame(&music, View::Panel)
    };
    for dpi in [96, 120, 144] {
        let mut r = Renderer::new(dpi)?;
        r.solid = false;
        r.personalize(0, 0, 0, order);
        let path = |s: &str| out.join(format!("{dpi}-{s}.bmp"));
        for tab in order {
            let mut f = fixture(tab);
            if tab == Weather {
                f.weather = Some(&weather)
            }
            r.export(&path(&format!("tab-{tab:?}")), &f)?;
        }
        for tab in [Home, System, Music] {
            for p in [0, 1, 6, 20, 52, 99, 100] {
                let mut f = fixture(tab);
                f.volume.level = p as f32 / 100.;
                f.mic = f.volume;
                f.media_volume = f.volume;
                f.media_width = 1.;
                r.export(&path(&format!("value-{tab:?}-{p}")), &f)?;
            }
            for name in [
                "muted",
                "missing",
                "hover",
                "press",
                "hover-mic",
                "press-mic",
                "hover-slider",
                "drag",
            ] {
                let mut f = fixture(tab);
                f.volume.level = 0.52;
                f.volume.available = name != "missing";
                f.volume.muted = name == "muted";
                f.mic = f.volume;
                f.media_volume = f.volume;
                f.media_width = 1.;
                f.hover = match name {
                    "hover" | "press" => Some(Action::Mute),
                    "hover-mic" | "press-mic" => Some(Action::MicMute),
                    "hover-slider" | "drag" => Some(if tab == Music {
                        Action::MediaVolume
                    } else {
                        Action::Volume
                    }),
                    _ => None,
                };
                if name.starts_with("press") || name == "drag" {
                    f.pressed = f.hover
                }
                if name == "drag" {
                    f.dragging = f.hover;
                }
                r.export(&path(&format!("state-{tab:?}-{name}")), &f)?;
            }
        }
        for (key, tab, hover) in [
            ("output", System, Action::Volume),
            ("mic", Home, Action::MicVolume),
            ("media", Music, Action::MediaVolume),
        ] {
            for (mode, available) in [("100", true), ("off", false)] {
                let mut f = fixture(tab);
                let volume = Volume {
                    available,
                    level: 1.,
                    muted: true,
                };
                f.mic = volume;
                f.volume = volume;
                f.media_volume = volume;
                f.media_width = 1.;
                f.hover = Some(hover);
                r.export(&path(&format!("label-{key}-{mode}")), &f)?;
            }
        }
        for (i, day) in [
            date,
            Date {
                year: 2026,
                month: 12,
                day: 31,
                weekday: 4,
            },
            Date {
                year: 2027,
                month: 1,
                day: 1,
                weekday: 5,
            },
            Date {
                year: 2028,
                month: 2,
                day: 29,
                weekday: 2,
            },
            Date {
                year: 2026,
                month: 9,
                day: 28,
                weekday: 1,
            },
            Date {
                year: 2027,
                month: 3,
                day: 1,
                weekday: 1,
            },
            Date {
                year: 2028,
                month: 5,
                day: 1,
                weekday: 1,
            },
            Date {
                year: 2026,
                month: 12,
                day: 9,
                weekday: 3,
            },
        ]
        .into_iter()
        .enumerate()
        {
            for style in 0..3 {
                let mut f = fixture(Home);
                f.clock = Some(Reading { date: day, ..today });
                r.personalize(0, 0, style, order);
                r.export(&path(&format!("date-{i}-{style}")), &f)?;
            }
        }
        r.personalize(0, 0, 0, order);
        for (i, act) in [
            Action::Settings,
            Action::Output,
            Action::Input,
            Action::Wifi,
            Action::Bluetooth,
            Action::Mixer,
            Action::Alerts,
            Action::Calendar,
        ]
        .into_iter()
        .enumerate()
        {
            for j in 0..3 {
                let mut f = fixture(if act == Action::Calendar {
                    Home
                } else {
                    System
                });
                f.connections = Connections {
                    wifi: RadioStatus::Connected,
                    bluetooth: RadioStatus::Off,
                };
                f.hover = (j > 0).then_some(act);
                f.pressed = (j == 2).then_some(act);
                f.alerts_active = j != 0;
                r.export(&path(&format!("hit-{i}-{j}")), &f)?;
            }
        }
        for accent in 0..6 {
            r.personalize(0, accent, 0, order);
            let mut f = fixture(System);
            f.connections.wifi = RadioStatus::Connected;
            f.connections.bluetooth = RadioStatus::Off;
            f.volume.muted = true;
            f.mic.muted = true;
            r.export(&path(&format!("tone-{accent}")), &f)?;
        }
        r.personalize(0, 0, 0, order);
        for (scenario, device, mic) in [
            ("headset", "Fone USB", "Linha virtual"),
            ("hdmi", "Monitor HDMI", "Mic. integrado"),
            ("none", "", ""),
        ] {
            let mut f = fixture(System);
            let active = scenario == "headset";
            f.volume = Volume {
                available: scenario != "none",
                muted: active,
                level: 0.52,
            };
            f.mic = f.volume;
            f.output = device;
            f.input = mic;
            f.alerts_active = active;
            f.connections.wifi = RadioStatus::Connected;
            f.connections.bluetooth = RadioStatus::Off;
            r.personalize(
                0,
                0,
                0,
                if active {
                    order
                } else {
                    [Home, Music, Performance, System, Timers, Codex, Weather]
                },
            );
            r.export(&path(scenario), &f)?;
        }
        r.personalize(0, 0, 0, order);
        let dt = 1. / 60.;
        let travel = crate::tab_motion::TRAVEL;
        let resize = crate::app::TAB_RESIZE.as_secs_f32();
        let burst = |start| {
            std::iter::once((0, System))
                .chain((0..10).map(|i| (start + i, if i % 2 == 0 { Home } else { System })))
                .collect::<Vec<_>>()
        };
        for (name, route) in [
            ("burst30", burst(2)),
            ("burst60", burst(4)),
            ("retreat", vec![(0, System), (4, Home)]),
            ("next", vec![(0, Music)]),
            ("mid", vec![(0, Music), (5, System)]),
            ("short", vec![(0, Music), (3, Home)]),
            ("grow", vec![(0, Performance)]),
            ("round", vec![(0, Weather), (6, Home)]),
            ("far", vec![(0, Weather)]),
            ("back30", vec![(0, Weather), (3, Home)]),
            ("back70", vec![(0, Weather), (8, Home)]),
            ("third", vec![(0, Music), (3, System), (8, Performance)]),
            (
                "rapid",
                vec![
                    (0, System),
                    (4, Music),
                    (9, Timers),
                    (12, Weather),
                    (17, Home),
                ],
            ),
            ("size", vec![(0, Performance), (8, System), (15, Codex)]),
            (
                "limit",
                vec![
                    (0, System),
                    (4, Music),
                    (6, Weather),
                    (9, Performance),
                    (12, System),
                    (15, Codex),
                    (20, Home),
                ],
            ),
            (
                "growmax",
                vec![
                    (0, System),
                    (11, Performance),
                    (26, System),
                    (40, Music),
                    (52, System),
                    (69, Weather),
                ],
            ),
            (
                "charts",
                vec![
                    (0, Performance),
                    (18, System),
                    (26, Performance),
                    (31, System),
                    (35, Music),
                ],
            ),
            (
                "swaps",
                vec![
                    (0, System),
                    (3, Music),
                    (5, System),
                    (9, Performance),
                    (10, Music),
                    (11, Home),
                    (14, Music),
                    (16, Weather),
                    (17, Music),
                    (19, System),
                ],
            ),
        ] {
            if dpi != 96
                && !matches!(
                    name,
                    "rapid" | "growmax" | "charts" | "swaps" | "burst30" | "burst60" | "retreat"
                )
            {
                continue;
            }
            let mut data = sample_metrics(now);
            data.charts = name == "charts";
            let dt = if name == "burst30" { 1. / 30. } else { dt };
            let mut tab = match name {
                "burst30" | "burst60" => Performance,
                "retreat" => Music,
                _ => Home,
            };
            let mut prior = None;
            let mut marker = TabMotion::new(tab.slot(order));
            let mut size = render::size(View::Panel, tab);
            let mut from_size = size;
            let mut age: f32 = 0.;
            for i in 0..route.last().unwrap().0 + 25 {
                if let Some((_, to)) = route.iter().find(|(k, _)| *k == i) {
                    prior = Some(tab);
                    tab = *to;
                    from_size = size;
                    marker.redirect(dt, tab, order, size.1);
                    age = 0.;
                } else {
                    age += dt;
                    marker.advance(dt);
                    size = tab_resize_pose(from_size, tab, (age / resize).min(1.));
                    size.1 = marker.fit(size.1, order);
                }
                if !marker.moving() && age >= travel {
                    prior = None
                }
                let mut f = fixture(tab);
                f.now = now + Duration::from_secs_f32(dt * i as f32);
                f.tab_motion = Some(&marker);
                f.weather = Some(&weather);
                f.metrics = Some(&data);
                f.size = size;
                f.page_reveal = marker.progress();
                f.prior_tab = prior;
                f.hover = Some(Action::Select(tab));
                f.pressed = (age < 0.05).then_some(Action::Select(tab));
                let [l, h] = marker.edges();
                let p = marker.page();
                if dpi == 96 {
                    writeln!(
                        log,
                        "tabs,{name},{i},{},{l},{h},{},{},{},{},{},{}",
                        i as f32 * dt * 1000.,
                        tab.index(),
                        prior.map_or(99, Tab::index),
                        size.1,
                        f.page_reveal,
                        order[p.slot.index()].index(),
                        p.alpha
                    )
                    .unwrap();
                }
                r.export(&path(&format!("nav-{name}-{i:03}")), &f)?;
            }
        }
        let dec = Date {
            year: 2026,
            month: 12,
            day: 31,
            weekday: 4,
        };
        let sep = Date {
            year: 2026,
            month: 9,
            day: 30,
            weekday: 3,
        };
        for (name, prev, to) in [
            ("dec", dec, dec.adjacent(true)),
            ("inverse", dec.adjacent(true), dec),
            ("simple", date, date.adjacent(true)),
            ("jump", date, dec),
            ("month", sep, sep.adjacent(true)),
        ] {
            for i in 0..19 {
                let mut f = fixture(Home);
                let t = (dt * (i as f32) / crate::app::DATE_SWAP.as_secs_f32()).min(1.);
                f.clock = Some(Reading { date: to, ..today });
                f.date_motion = (t < 1.).then_some((prev, t));
                r.export(&path(&format!("day-{name}-{i:03}")), &f)?;
                if name == "dec" {
                    f.clock = Some(Reading {
                        date: to,
                        hour: 0,
                        minute: 0,
                    });
                    f.clock_motion = Some((
                        Reading {
                            date: prev,
                            hour: 23,
                            minute: 59,
                        },
                        Duration::from_secs_f32(i as f32 * dt),
                    ));
                    for style in 0..3 {
                        r.personalize(0, 0, style, order);
                        r.export(&path(&format!("night-{style}-{i:03}")), &f)?;
                    }
                    r.personalize(0, 0, 0, order);
                }
            }
        }
        if dpi != 96 {
            continue;
        }
        for (name, steps) in [
            ("up", vec![(0, 0.52)]),
            ("limit", vec![(0, 1.)]),
            ("reverse", vec![(0, 0.92), (3, 0.1), (11, 0.77), (16, 0.52)]),
            (
                "wheel",
                vec![
                    (0, 0.21),
                    (3, 0.26),
                    (7, 0.31),
                    (10, 0.26),
                    (12, 0.21),
                    (14, 0.16),
                ],
            ),
            ("drag", vec![(0, 1.), (3, 0.28), (24, 0.52)]),
        ] {
            let mut bars = [Liquid::at(0.), Liquid::at(1.), Liquid::at(0.)];
            let mut target = 0.;
            for i in 0..(steps.last().unwrap().0 + 54) {
                if let Some(p) = steps.iter().find(|(k, _)| *k == i) {
                    target = p.1;
                }
                let drag = name == "drag" && (3..24).contains(&i);
                if drag {
                    target = if i < 13 {
                        (i - 3) as f32 / 9.
                    } else {
                        1. - (i - 13) as f32 / 10.
                    };
                }
                for (b, t) in bars.iter_mut().zip([target, 1. - target, target]) {
                    if drag || name == "wheel" {
                        b.set_level(t);
                    } else if i != 0 {
                        b.advance(t, dt);
                    }
                }
                writeln!(
                    log,
                    "audio,{name},{i},{},0,0,{target},{},0,{},,",
                    i as f32 * dt * 1000.,
                    bars[0].level(),
                    (bars[0].level() - target).abs()
                )
                .unwrap();
                bars[0].interact(true, false, dt);
                let mut f = fixture(System);
                f.liquid = Some(bars);
                f.volume.level = target;
                f.mic.level = 1. - target;
                f.dragging = drag.then_some(Action::Volume);
                f.hover = Some(Action::Volume);
                r.export(&path(&format!("bar-{name}-{i:03}")), &f)?;
                if matches!(name, "limit" | "reverse") {
                    f.tab = Music;
                    f.size = render::size(View::Panel, Music);
                    f.media_volume.level = target;
                    bars[2].interact(true, false, 1.);
                    f.liquid = Some(bars);
                    f.media_width = 1.;
                    f.hover = Some(Action::MediaVolume);
                    r.export(&path(&format!("media-{name}-{i:03}")), &f)?;
                }
            }
        }
        let mut bars = [Liquid::at(0.52); 3];
        for i in 0..44 {
            let mut f = fixture(System);
            f.volume.level = 0.52;
            f.mic = f.volume;
            f.hover = match i {
                1..=3 | 7..=16 => Some(Action::Volume),
                17..=24 => Some(Action::MicVolume),
                25..=37 => Some(Action::MicMute),
                _ => None,
            };
            f.pressed = matches!(i,27..=28 | 31..=35).then_some(Action::MicMute);
            bars[0].interact(f.hover == Some(Action::Volume), false, dt);
            bars[1].interact(
                f.hover == Some(Action::MicVolume),
                f.pressed == Some(Action::MicMute),
                dt,
            );
            f.liquid = Some(bars);
            r.export(&path(&format!("hover-{i:03}")), &f)?;
        }
        for (tag, value, muted) in [
            ("0", 0, false),
            ("10", 10, false),
            ("52", 52, false),
            ("100", 100, false),
            ("muted", 52, true),
        ] {
            let mut f = fixture(Music);
            let mut bars = [Liquid::at(value as f32 / 100.); 3];
            f.media_volume = f.volume;
            f.media_volume.level = bars[2].level();
            f.media_volume.muted = muted;
            for i in 0..41 {
                let hover = matches!(i,1..=3|7..=18|22..=30);
                bars[2].interact(hover, false, dt);
                f.hover = hover.then_some(Action::MediaVolume);
                f.media_width = bars[2].emphasis.value();
                f.liquid = Some(bars);
                r.export(&path(&format!("wide-{tag}-{i:03}")), &f)?;
            }
        }
        use crate::submenu::{Hit, Menu, Row, Target};
        let mut menu = Menu::new(Action::Mixer);
        for i in 0..32 {
            let mut f = fixture(System);
            let row = |id: &str, level, muted| {
                let mut row = Row::new(Target::Session(("HDMI".into(), id.into())), id, "HDMI");
                row.volume = Volume {
                    available: true,
                    muted,
                    level,
                };
                row
            };
            let value = match i {
                0..=2 => 0.,
                3..=6 => 0.52,
                7..=14 => 1.,
                15..=20 => 1. - (i - 15) as f32 * 0.16,
                _ => 0.20,
            };
            menu.set_rows(vec![
                row("Música", value, false),
                row("Navegador", 0.65, i >= 10),
            ]);
            menu.hover = (10..=20).contains(&i).then_some(Hit::Level(0));
            menu.drag = (15..=20)
                .contains(&i)
                .then(|| ("HDMI".into(), "Música".into()));
            menu.advance_audio(dt, true);
            f.size = (render::PANEL.0, menu.height());
            f.submenu = Some((&menu, 1.));
            r.export(&path(&format!("mixer-{i:03}")), &f)?;
        }
        for (name, steps) in [("one", vec![0]), ("quick", vec![0, 2, 8, 13, 18])] {
            let mut age = 0.;
            let mut muted = false;
            let mut start = 0.;
            for i in 0..steps.last().unwrap() + 14 {
                if steps.contains(&i) {
                    start =
                        render::mute_fraction(muted, Some((start, Duration::from_secs_f32(age))));
                    muted = !muted;
                    age = 0.;
                }
                let mut f = fixture(Home);
                f.volume.level = 0.52;
                f.volume.muted = muted;
                f.mic.muted = muted;
                f.mute_motion = [Some((start, Duration::from_secs_f32(age))); 3];
                f.hover = Some(Action::MicMute);
                r.export(&path(&format!("mute-{name}-{i:03}")), &f)?;
                age += dt;
            }
        }
    }
    std::fs::write(out.join("estado.csv"), log)?;
    Ok(())
}
