# Notifications

Prefer Windows change events. When registration fails, wait 750 ms after each completed scan. For scans taking at least 40 ms, wait 1250 ms instead if there has been no new allowed alert in the last 10 seconds. This saves idle work at the cost of up to 500 ms of extra waiting for the first alert. The wait excludes the scan itself. Permission revocation stops the worker.

[notifications.rs](../../src/notifications.rs) owns permission state, app rules, queue and session history. [app.rs](../../src/app.rs) arbitrates automatic notices, quiet time, fullscreen, timers and focus. [Menus](../../src/app/menus.rs) uses the same targets for hit testing and accessibility.

Access is optional. Never infer permission from an enabled per-app toggle. Preserve rules across migration. With previews disabled do not expose message text. A local alert such as low battery is independent of Windows notification permission. The compact temporary surface must let clicks through, restore pin state and avoid activation. Keep a visible alert's timing continuous across repeated arrivals.

Try `cargo test --locked notifications::` plus isolated `--diagnostico-menus` and `--diagnostico-atividades`. Include revocation with a nonempty queue, a normal playing window, a hidden shell, fast arrivals and reduced motion. No live messages or desktop recordings in test evidence.
