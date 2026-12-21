# Installing and recovering Obsidiana

The x64 package runs under a standard Windows account. Setup installs to `%LOCALAPPDATA%\Programs\Obsidiana`, creates a Start menu shortcut and offers startup at sign-in. The portable ZIP needs its full directory. Do not extract it over a Setup installation. Both use one session mutex and the same `%LOCALAPPDATA%\IlhaPessoal` profile.

## Upgrade, repair or roll back

1. Keep a known-good installer and the corresponding source. Before testing a pre-release, close the app and back up the whole profile to a private location. A running timer, session history and game summary are transient.
2. Use the tray to quit the current copy. If replacing a portable copy, first disable its startup option and remove connectors registered to its path. Setup preserves a pre-existing startup value. An existing folder must be empty or carry the expected installation marker. Never invent or edit the marker to bypass this check.
3. Start the new Setup under the same account. If interrupted, quit the app and retry the same trusted installer. It can replace missing or damaged payload files in its marked directory. If the directory is unrecognized, preserve it for inspection and choose a clean installation after resolving the conflict.
4. On failure, quit the candidate and uninstall it from **Installed apps**. Reinstall the prior known-good package or open the original portable folder. Older versions can use the retained earlier settings file. If necessary, back up the current profile separately before restoring your private backup with the app closed.
5. Before uninstalling, follow the [Codex](../integracoes/codex.html) and [browser](../integracoes/downloads.html) removal instructions for any connectors you registered. Uninstall removes Setup-owned files and the matching login command. It leaves your profile, third-party programs and unrelated files alone.

Startup can be enabled after testing from **Settings → Preferences and activity → Activity**. A conflicting entry belongs to a different copy. Resolve it in that copy. No automatic profile deletion or unattended rollback is performed.

## Build packages from source

Install PowerShell 7.2+, stable Rust MSVC x64, Visual Studio C++ build tools, a Windows SDK with x64 `rc.exe` and [Inno Setup 6.3+](https://jrsoftware.org/isdl.php) with the Brazilian Portuguese translation. Run at the repository root.

```powershell
pwsh -File scripts/check.ps1
pwsh -File scripts/package.ps1 -TestInstall
```

If Inno is outside its default x86 Program Files directory, supply `-Compiler 'D:\Tools\Inno Setup 6\ISCC.exe'`. For cached dependencies use `-Offline`. The default output is `dist`. Use `-Output` for a fresh directory on each repeat. Packaging refuses to overwrite an existing artifact. Optional `-PresentMon` accepts only the original [2.6.1 console x64 executable](https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.1) with the pinned SHA-256. The accepted digest is `809c339627136cb618b1c702a330045614d90bed42a9a4c74f0d817d8142845a`. Do not include another binary in its place.

The script uses Cargo.lock, embeds an icon and a version resource, selects the [static C runtime](https://doc.rust-lang.org/reference/linkage.html#static-and-dynamic-c-runtimes), checks the x64 executable and builds a portable ZIP, a per-user installer and a SHA-256 manifest. Output is unsigned unless a separate controlled release process signs it. Verify a downloaded file with `Get-FileHash -Algorithm SHA256` and compare it with an independently trusted manifest.

`-TestInstall` compiles a separate fixture installer locked to a new build subdirectory. It rejects a foreign directory, installs the staged payload, repairs a damaged guide, compares all shipped files and removes the installation while preserving an unrelated marker file. It disables login, shortcuts, app launch and uninstall registration. These production behaviors require a disposable Windows account for verification.

## Packaging decision

[Inno Setup](https://jrsoftware.org/ishelp/topic_setup_privilegesrequired.htm) fits the current standard-user Win32 app, optional login and filesystem-based connectors. [WiX](https://docs.firegiant.com/wix/) remains an option for managed MSI deployments. [MSIX](https://learn.microsoft.com/en-us/windows/msix/package/signing-package-overview) would require a trusted package signature and a new validation pass for package identity, connector paths, startup and notification access. Only Inno was built for this candidate.
