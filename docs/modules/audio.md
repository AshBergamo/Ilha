# Audio and media

Start with [system.rs](../../src/system.rs) for the render endpoint, [mic.rs](../../src/system/mic.rs) for capture endpoint volume, [sessions.rs](../../src/sessions.rs) for the mixer and [media.rs](../../src/media.rs) for GSMTC playback. Microphone level is endpoint state. Keep muted, zero, missing and stale distinct.

Do not change real volume, mute, device, radio or transport in unattended tests. Use fixture levels 0 / 52 / 100, a missing endpoint and a competing browser session. Never bind mixer commands to visible row numbers across refreshes. Keep the shared hit geometry and accessible values in sync. A missing duration or cover must not stop other controls.

Use `cargo test --locked media::` and the isolated activities and menu diagnostics. A fixture cannot verify Spotify on a specific machine.
