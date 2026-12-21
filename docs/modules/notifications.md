# Notifications

[notifications.rs](../../src/notifications.rs) owns permission state, app rules, queue and session history. [app.rs](../../src/app.rs) arbitrates automatic notices, quiet time, fullscreen, timers and focus. [Menus](../../src/app/menus.rs) uses the same targets for hit testing and accessibility.

Access is optional. Never infer permission from an enabled per-app toggle. Preserve rules across migration. With previews disabled do not expose message text. A local alert such as low battery is independent of Windows notification permission. The compact temporary surface must let clicks through, restore pin state and avoid activation. Keep a visible alert's timing continuous across repeated arrivals.

Try `cargo test --locked notifications::` plus isolated `--diagnostico-menus` and `--diagnostico-atividades`. Include revocation with a nonempty queue, a normal playing window, a hidden shell, fast arrivals and reduced motion. No live messages or desktop recordings in test evidence.
