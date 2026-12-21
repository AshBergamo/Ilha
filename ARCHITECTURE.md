# Inside Obsidiana

```text
main.rs → native host / hook (short lived) OR app::run
    Win32 window + messages → App → model / settings → Frame → Direct2D / DirectWrite
                       ↑       ↘ menu geometry → hit testing + UI Automation
   events and bounded workers   ↘ tray, local profile, explicit actions
```

One main UI thread owns the window, input, frame state and timers. Producers communicate via messages or channels. Do not block the window procedure on network requests or perform device discovery in a render pass. For the feature-specific code and tests see the [map](docs/ai/PROJECT_MAP.md).

### Storage and identity

- Runtime is an ordinary user process. The display name is Obsidiana. The Cargo binary target stays `ilha`. The package installs `Obsidiana.exe`.
- One instance per login session under `Local\IlhaPessoal-v1`. Keep the existing window identifiers for native messaging and old hooks. The optional HKCU Run value is `IlhaPessoal.Obsidiana`.
- Profile root is `%LOCALAPPDATA%\IlhaPessoal`. The v14 settings loader reads v13 and older profiles, retains older files and blocks saving when a current file is invalid. Aliases live separately in `perifericos-v1.txt`. An optional local `agenda.ics` stays private.
- Installer and repository do not own the profile. Never put a sample of a real profile in the source tree. A portable copy uses the same per-user preferences.

### Runtime boundaries

- [Navigation](src/navigation.rs) projects seven persistent tab IDs into a packed visible order. Every input, accessibility and rendering path uses the same layout. The closed shell checks for changes in Codex package presence after a 60-second cooldown.
- [Displays](src/app/displays.rs) owns placement. One interactive HWND and compact secondary HWNDs share one app model. Do not create per-monitor subscriptions. A failing mirror is isolated until the next configuration change. An alert temporarily borrows the interactive surface, then restores its home.
- [Options](src/app/options.rs) resolves language, display and work budgets. [i18n](src/i18n.rs) pairs Portuguese source strings with English labels and compile-checked formats. Never translate protocol names or user data. A direct label is `tr("...")`. Use `tr_format!` when values are inserted.
- [Distribution and support](docs/modules/distribution.md) use an allowlisted request and typed local diagnostic fields. Native prompts and shell actions must run after releasing the thread-local app borrow.

### Validation and changes

See [decisions](docs/decisions/README.md), [design](DESIGN.md), [validation](docs/ai/VALIDATION.md) and [adding a setting, integration or tab](docs/ai/START_HERE.md).
