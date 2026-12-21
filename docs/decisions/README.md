# Decisions that survive a new checkout

1. Keep the overlay native. Draw the shell, text and controls with Direct2D/DirectWrite. Earlier attempts to refract live windows introduced privacy, availability and cadence problems. Use normal alpha compositing. Never acquire desktop or application frames to style the overlay.
2. Keep sensor readers outside the app. An earlier privileged approach conflicted with endpoint protection. Read values shared by a compatible monitor. Do not create privileged services, ship drivers, weaken protection or advise exclusions.
3. Preserve user attention. Maintain no-activation and click-through for notices. Only explicit text entry may focus its editor. Hide for fullscreen by comparing bounds, independent of game classification. Require game evidence before recording a summary.
4. Separate profile identity from presentation. Keep existing IDs, mutex, native host, profile directory and login name. New visibility modes are resolved after user sorting. Missing integrations may return without resetting preferences.
5. Treat absence as normal. Cache peripheral observations with bounded retries. An unknown level stays unknown. Wait for confirmed recovery before sending another low-battery alert.
6. Automate validation without making contributors depend on a particular agent, proprietary services, live hardware or private history. Repeat isolated maintenance trials before the first Beta and after major architecture changes. Keep the tasks and thresholds constant when improving the project after a failed trial.
