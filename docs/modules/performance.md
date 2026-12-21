# Performance

[performance.rs](../../src/performance.rs) owns demand, snapshots and freshness. [game.rs](../../src/performance/game.rs) reads published temperatures and classifies games. [fps.rs](../../src/performance/fps.rs) targets the foreground process. [service.rs](../../src/performance/fps/service.rs) adapts a compatible existing API. Helper availability does not prove that Windows permits frame events.

Treat partial data as normal. Avoid holding the other readings hostage when one provider stalls. No kernel readers, custom services or silent elevation. An unknown FPS or temperature is not zero. Keep temperature-only changes visible when pinned. Avoid polling optional sensors at animation rates. Never classify a game from fullscreen status alone.

For the [profile](../../src/app/options.rs), Automatic selects Power saver on battery, in fullscreen, during a tracked game or when multiple monitors are present. Otherwise it selects Balanced. Manual choices override the policy. Changing the display setting alone does not change the physical count. Use `cargo test --locked options::` for this contract.

Use `cargo test --locked performance::`. For measurements compare the same scene, duration, power settings, game, overlay state and displays. Include CPU, GPU, resident and private memory, DWM, frame times and 1% lows if measurable. Record unsupported cases. Renderer timing alone is not game cost.
