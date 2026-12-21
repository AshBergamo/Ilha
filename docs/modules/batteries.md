# Peripheral batteries

1. [peripherals.rs](../../src/system/peripherals.rs) owns snapshots, low-battery state and timing. The normal interval is 60 s from a response. A visible list missing a mouse or keyboard reading may retry after 15 s. Invalidate on device changes. Never re-read on each paint.
2. Prefer the percentage from Windows. [Bluetooth](../../src/system/bt.rs) can recover profile data for a connected container. [Receivers](../../src/system/peripherals/receivers.rs) targets verified devices only. Avoid sending vendor-specific reports to hardware identified solely by a common USB ID. To add a device, document how to distinguish the interface, provide known response fixtures and reject malformed lengths, unrelated messages and out-of-range values.
3. [Aliases](../../src/app/battery_names.rs) are local to this app. Keep stable IDs across the home list, Bluetooth and notifications. Explicit rename is the only reason to focus the editor.
4. Keep zero distinct from an absent or expired measurement. The lowest fresh value **below 20%** wins. Notify once per device until a confirmed reading of at least 20%. Disconnection or missing data cannot rearm it. Preserve suppression during focus and interaction. The app owns display timing.

Run `cargo test --locked peripherals::`, `cargo test --locked battery_names` and the activities diagnostic. A connected Bluetooth device need not expose charge.
