# Obsidiana

[Português brasileiro](README.pt-BR.md) · [Release notes](CHANGELOG.md) · [Test results](docs/validation.md) · [Contribute](CONTRIBUTING.md) · [Report a bug or suggest a feature](https://github.com/AshBergamo/Ilha/issues/new/choose)

A small Windows overlay for audio, media, device batteries, performance, timers and alerts. Hover at the center of the top edge to open it. Move away to get your workspace back.

> **How it was built**
>
> AI wrote **100% of the original first-party code** and produced the original project documentation. The human behind Obsidiana conceived the product, directed and controlled the AI, evaluated its work and made the product decisions. This describes the original implementation. Third-party work retains its own credits and licenses. Human and AI-assisted contributions are welcome.

![Home with volume, microphone, two battery readings and calendar](docs/images/home-en.png)

*Native renderer export with fictional data at 150% scale. The computer in this example has no detected Codex installation.*

## Install on Windows x64

**Obsidiana 1.0.0 is unsigned.** Windows may show an unknown publisher warning or block the app. Keep SmartScreen and antivirus protection enabled. Stop if a security tool blocks the file or the checksum differs. Updates require manual installation.

The target is Windows 10 build 17763 or later and Windows 11 on x64. See the [validation matrix](docs/validation.md) for tested configurations. No Rust toolchain, Codex account or hardware monitor is required.

**CPU temperature (optional).** Neither the installer nor the portable ZIP includes Core Temp. If **Performance** already shows a CPU temperature, you’re all set. If it shows `—`, you can install [Core Temp from ALCPU](https://www.alcpu.com/CoreTemp/) separately and keep it running with shared memory enabled. On supported single-socket systems, Obsidiana shows the hottest core reported by Core Temp.

1. Open [official releases](https://github.com/AshBergamo/Ilha/releases). If 1.0.0 has no release with attached files, it is still in preparation. The [unsigned beta](https://github.com/AshBergamo/Ilha/releases/tag/v0.23.0-beta.1) is a separate prerelease.
2. In **Assets**, choose the x64 installer or portable ZIP. Before opening it, compare its SHA-256 with the matching filename in that version’s `-SHA256.txt` file. In PowerShell, run the following command in the download folder, substituting the actual filename. A match verifies integrity against that list. It cannot verify publisher identity.

   ```powershell
   Get-FileHash -Algorithm SHA256 -LiteralPath ".\Obsidiana-1.0.0-x64-Setup.exe" | Select-Object -ExpandProperty Hash
   ```

3. Quit any running copy from the tray and back up `%LOCALAPPDATA%\IlhaPessoal`. Run Setup as a regular user. Startup at sign-in is optional. For the portable version, extract the **entire ZIP** to a new folder and open `Obsidiana.exe`.
4. Point at the top center. **Ctrl + Alt + I** reveals the overlay when Windows permits it. Check the tray for the assigned shortcut if another app reserved it. J and K are alternatives. Exclusive fullscreen and captured cursors may limit access.
5. Open **System → Settings**, or use the tray menu if you hid System. Choose **Tab visibility** or **Preferences and activity**. The language follows Windows by default and can be set to English or Brazilian Portuguese.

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

**Settings → Integrations** opens local, bilingual setup and removal guides for [Codex](integracoes/codex.html), [browser downloads](integracoes/downloads.html), [CPU temperature](integracoes/cpu.html), [FPS](integracoes/fps.html) and [media](integracoes/media.html). You choose which steps to run. An optional PresentMon tool needs compatible frame events. No driver or privileged helper is installed by Obsidiana.

## Data, updates and removal

- No screen or window capture is used for rendering. Windows notification access is off on a fresh profile. Enable it under **System → Alerts** and review app rules and previews. A temporary alert lets clicks pass through.
- The profile lives in `%LOCALAPPDATA%\IlhaPessoal` and is shared by portable and installed copies. A previous settings file is kept during migration. One instance runs per login session.
- Weather sends the selected city and coordinates to Open-Meteo. **Settings → Preferences and activity → Updates** checks GitHub Releases without credentials. Stable is the default. Choose Off to stop checks or Beta to include previews. Version 1.0.0 can notify you and link to a release. Download and install it manually using the steps above.
- Diagnostics show a local summary. After confirmation a browser opens a GitHub draft with the displayed values. Review it before submitting. Issues may become public. See [Security](SECURITY.md).
- Before removing or moving a copy, remove any connectors you enabled using its guides. Quit from the tray. Use **Installed apps** for Setup, or remove the portable folder you extracted. The profile stays on disk. Developer links refer to the source tree. For recovery, see [installation and rollback](installer/README.md).

## Build from source

Use Git, stable Rust for `x86_64-pc-windows-msvc`, Visual Studio C++ build tools and a Windows SDK. These commands build the current main branch. To reproduce a published version, check out its exact tag before building.

```powershell
git clone --branch main https://github.com/AshBergamo/Ilha.git Obsidiana
Set-Location Obsidiana
cargo build --release --locked
cargo test --locked
.\target\release\ilha.exe
```

The last command starts the interactive development build. To ship the icon, version information, connectors and local guides, use [the package script](installer/README.md). For a non-interactive review see [validation](docs/ai/VALIDATION.md). Start development with [AGENTS.md](AGENTS.md) and [the module map](docs/ai/PROJECT_MAP.md).

## License

Original code is under the [GNU GPL version 3 only](LICENSE). Include corresponding source when sharing packages. See [third-party notices](NOTICE.md) for fonts, libraries, data and optional components.
