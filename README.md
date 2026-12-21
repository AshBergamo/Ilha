# Obsidiana

[Português brasileiro](README.pt-BR.md) · [Release notes](https://github.com/AshBergamo/Ilha/blob/e6d366c04943084f660c4055016868fe886504e33d9c5b0582c93a11c9edbddd/CHANGELOG.md) · [Test results](https://github.com/AshBergamo/Ilha/blob/v0.23.0-beta.1/docs/validation.md) · [Contribute](https://github.com/AshBergamo/Ilha/blob/e6d366c04943084f660c4055016868fe886504e33d9c5b0582c93a11c9edbddd/CONTRIBUTING.md)

A small Windows overlay for audio, media, device batteries, performance, timers and alerts. Hover at the center of the top edge to open it. Move away to get your workspace back.

> **How it was built**
>
> AI wrote **100% of the original first-party code** and produced the original project documentation. The human behind Obsidiana conceived the product, directed and controlled the AI, evaluated its work and made the product decisions. This describes the original implementation. Third-party work retains its own credits and licenses. Human and AI-assisted contributions are welcome.

![Home with volume, microphone, two battery readings and calendar](docs/images/home-en.png)

*Native renderer export with fictional data at 150% scale. The computer in this example has no detected Codex installation.*

## Try the Windows x64 beta

**[Obsidiana v0.23.0-beta.1](https://github.com/AshBergamo/Ilha/releases/tag/v0.23.0-beta.1) is a prerelease.** The target is Windows 10 build 17763 or later and Windows 11 on x64. See the [validation matrix](https://github.com/AshBergamo/Ilha/blob/v0.23.0-beta.1/docs/validation.md) for tested configurations. No Rust toolchain, Codex account or hardware monitoring utility is required to use the app.

1. Open [GitHub Releases](https://github.com/AshBergamo/Ilha/releases) with an account that has repository access. Choose the installer or portable ZIP under **Assets** and check it against a trusted copy of the SHA-256 manifest. This beta is unsigned. Keep Windows and antivirus protection enabled.
2. Quit any previous copy from its tray menu. Run `Obsidiana-0.23.0-beta.1-x64-Setup.exe` as a regular user. Startup at sign-in is optional. Alternatively extract the **entire** portable ZIP into a new folder and launch `Obsidiana.exe`.
3. Point at the top center. **Ctrl + Alt + I** reveals the overlay when Windows permits it. Check the tray for the assigned shortcut if another app reserved it. J and K are alternatives. Exclusive fullscreen and captured cursors may limit access.
4. Open **System → Settings**, or use the tray menu if you hid System. Choose **Tab visibility** or **Preferences and activity**. The language follows Windows by default and can be set to English or Brazilian Portuguese.

![Preferences for resource use, language, displays, updates and local diagnostics](docs/images/options-en.png)

## What appears on your PC

| Area | What to expect |
|---|---|
| Home and System | Adjust output, microphone and app volume. Rename detected peripherals locally. A fresh reading below 20% can trigger one alert until charge recovers. Some devices never report a percentage. |
| Music | Control Spotify or another session published by Windows. Artwork, duration and seeking depend on the player. |
| Performance | Pin a compact strip and pick metrics. Missing temperatures and FPS stay unavailable. Automatic mode favors economy on battery, during a game or with mirrored panels. |
| Codex | Automatic visibility checks the installed desktop package, even when closed. Activity requires approved hooks. Limit information depends on the local account. Always show and Hide override detection. |
| Timers and weather | Run a countdown or focus session. Select a Brazilian city for the optional forecast. The calendar can read a local `agenda.ics`. |
| Displays and alerts | Use the primary display, choose one, follow the foreground window or show compact copies on all displays. Hover to move the interactive panel. An alert appears once. Its destination can be set separately. |

**Settings → Integrations** opens local, bilingual setup and removal guides for [Codex](https://github.com/AshBergamo/Ilha/blob/v0.23.0-beta.1/integracoes/codex.html), [browser downloads](https://github.com/AshBergamo/Ilha/blob/v0.23.0-beta.1/integracoes/downloads.html), [CPU temperature](https://github.com/AshBergamo/Ilha/blob/v0.23.0-beta.1/integracoes/cpu.html), [FPS](https://github.com/AshBergamo/Ilha/blob/v0.23.0-beta.1/integracoes/fps.html) and [media](https://github.com/AshBergamo/Ilha/blob/v0.23.0-beta.1/integracoes/media.html). You choose which steps to run. Core Temp is external. An optional PresentMon tool needs compatible frame events. No driver or privileged helper is installed by Obsidiana.

## Data, updates and removal

- No screen or window capture is used for rendering. Windows notification access is off on a fresh profile. Enable it under **System → Alerts** and review app rules and previews. A temporary alert lets clicks pass through.
- The profile lives in `%LOCALAPPDATA%\IlhaPessoal` and is shared by portable and installed copies. A previous settings file is kept during migration. One instance runs per login session.
- Weather sends the chosen city and its resolved coordinates to Open-Meteo. Update checks use the GitHub Releases API without credentials. Stable is the default. Choose Off to stop checks or Beta to include previews. The private feed may be unavailable. Download and installation each require confirmation. An unsigned build cannot authorize an in-app install.
- Diagnostics show a local summary. After confirmation a browser opens a GitHub draft with the displayed values. Review it before submitting. Issues may become public. See [Security](https://github.com/AshBergamo/Ilha/blob/v0.23.0-beta.1/SECURITY.md).
- Before removing or moving a copy, remove any connectors you enabled using its guides. Quit from the tray. Use **Installed apps** for Setup, or remove the portable folder you extracted. The profile stays on disk. Developer links refer to the source tree. For recovery, see [installation and rollback](https://github.com/AshBergamo/Ilha/blob/v0.23.0-beta.1/installer/README.md).

## Build from source

Use Git, stable Rust for `x86_64-pc-windows-msvc`, Visual Studio C++ build tools and a Windows SDK. Use the [tagged source](https://github.com/AshBergamo/Ilha/tree/v0.23.0-beta.1) to build this beta. From PowerShell in a new working directory, run the following commands.

```powershell
git clone --branch v0.23.0-beta.1 --depth 1 https://github.com/AshBergamo/Ilha.git Obsidiana
Set-Location Obsidiana
cargo build --release --locked
cargo test --locked
.\target\release\ilha.exe
```

The last command starts the interactive development build. To ship the icon, version information, connectors and local guides, use [the package script](https://github.com/AshBergamo/Ilha/blob/v0.23.0-beta.1/installer/README.md). For a non-interactive review see [validation](https://github.com/AshBergamo/Ilha/blob/v0.23.0-beta.1/docs/ai/VALIDATION.md). Start development with [AGENTS.md](https://github.com/AshBergamo/Ilha/blob/e6d366c04943084f660c4055016868fe886504e33d9c5b0582c93a11c9edbddd/AGENTS.md) and [the module map](https://github.com/AshBergamo/Ilha/blob/v0.23.0-beta.1/docs/ai/PROJECT_MAP.md).

## License

Original code is under the [GNU GPL version 3 only](https://github.com/AshBergamo/Ilha/blob/v0.23.0-beta.1/LICENSE). Include corresponding source when sharing packages. See [third-party notices](https://github.com/AshBergamo/Ilha/blob/v0.23.0-beta.1/NOTICE.md) for fonts, libraries, data and optional components.
