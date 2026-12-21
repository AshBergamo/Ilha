# Obsidiana · native design contract

The compact surface joins the top edge with inward upper corners. The open panel remains top-centred. Preserve the nearly black material, restrained blue accent, white level bars and frameless audio symbols. The home panel groups audio on the left, clock and calendar on the right. The upright geometric 700 clock and round colon use **21:08** as a typography fixture. Keep the active date legible and the adjacent dates subdued.

Use the actual [renderer](src/render.rs) and shared [menu geometry](src/submenu.rs). Content remains readable over dark, light and coloured windows. No fixed wallpaper, screen capture, web engine, permanent shimmer or busy animation. Prefer a single clear affordance per row and localized emphasis over outlines everywhere. Use existing icon geometry. The selected tab marker follows the current tab without a grey pre-highlight.

1. Export the affected states with simulated data. Label fixture, real Windows and hardware separately.
2. Compare alignment, spacing and hit targets. Check long text, incomplete data, 0/52/100% volume, 96/120/144/192 DPI and both languages. Verify the same geometry with UI Automation.
3. Check reversible animation while switching quickly. A monotonic clock controls progress. Stop drawing at rest. No frame capture for the glass effect.
4. Re-export, inspect and record defects fixed and checks pending. See [validation](docs/ai/VALIDATION.md).
