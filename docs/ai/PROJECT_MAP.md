# Smallest useful reading set

Paths are relative to [src](../../src). Run each filter as `cargo test --locked FILTER` on Windows.

| Task | Start here | Adjacent code | Filter |
|---|---|---|---|
| Windows messages, focus, fullscreen, tray | app.rs, model.rs | diagnostics.rs, accessibility.rs | model:: |
| Current profile and migration | app/settings.rs | app/extras.rs, app/startup.rs | app::settings |
| Tabs, hiding, restoring, preferences | navigation.rs | model.rs, app/preferences.rs, tab_motion.rs, app/menus.rs | navigation:: |
| Layout and clicks | [Design](../../DESIGN.md) | render.rs, render/submenu.rs, submenu.rs, accessibility.rs | submenu:: |
| [Output, input, mixer, media](../modules/audio.md) | system.rs, system/mic.rs | sessions.rs, media.rs, render/audio_icons.rs | media:: |
| [Notifications](../modules/notifications.md) | notifications.rs | app.rs, app/menus.rs | notifications:: |
| [Peripheral batteries](../modules/batteries.md) | system/peripherals.rs | system/bt.rs, system/peripherals/receivers.rs, app/battery_names.rs | peripherals:: |
| [Performance, CPU, FPS](../modules/performance.md) | performance.rs | performance/game.rs, performance/fps.rs, render/performance.rs | performance:: |
| [Codex, browser](../modules/codex.md) | codex.rs, activity.rs | app/codex_panel.rs, ../integracoes | codex:: |
| Clock, calendar, weather, focus | clock.rs, clock/calendar.rs | weather.rs, app/tools.rs, app/timer.rs | clock:: |
| Language, dates, units and preferences | i18n.rs, app/options.rs | clock.rs, app/menus.rs, accessibility.rs | i18n:: |
| Display placement, routing and mirrors | app/displays.rs | app.rs, app/options.rs | app::displays |
| Release channel and verification | [Distribution](../modules/distribution.md) | updates.rs, http.rs, app/release.rs | updates:: |
| Local support preview and consent | app/release.rs | submenu.rs, i18n.rs, app/menus.rs | app::release |
| Packaging, privacy, CI | [Architecture](../../ARCHITECTURE.md) | ../installer, ../scripts, ../.github | app::settings |

A filter matching zero tests is not a pass. Search test names locally with `cargo test --locked -- --list`.
