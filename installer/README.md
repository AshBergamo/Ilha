# Installing and recovering Obsidiana

**The Obsidiana 1.0.0 app and installer are unsigned.** Windows may report an unknown publisher or block execution. Keep Windows security and antivirus protection enabled. Download only from [official releases](https://github.com/AshBergamo/Ilha/releases). Check the installer or ZIP before opening it. Replace the example with the exact file you downloaded.

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath ".\Obsidiana-1.0.0-x64-Portable.zip" | Select-Object -ExpandProperty Hash
```

Compare the result with the matching line in `Obsidiana-1.0.0-x64-SHA256.txt` from a trusted source. A matching hash checks integrity only. Stop if the hash differs, a security tool flags the file or Windows blocks it. This version links to the release page for manual updates. [Leia em português](../README.pt-BR.md#instalar-no-windows-x64).

The x64 package runs under a standard Windows account. Setup installs to `%LOCALAPPDATA%\Programs\Obsidiana`, creates a Start menu shortcut and offers startup at sign-in. The portable ZIP needs its full directory. Do not extract it over a Setup installation. Both use one session mutex and the same `%LOCALAPPDATA%\IlhaPessoal` profile.

## Upgrade, repair or roll back

1. Keep a known-good installer and the corresponding source. Before testing a pre-release, close the app and back up the whole profile to a private location. A running timer, session history and game summary are transient.
2. Use the tray to quit the current copy. If replacing a portable copy, first disable its startup option and remove connectors registered to its path. Setup preserves a pre-existing startup value. An existing folder must be empty or carry the expected installation marker. Never invent or edit the marker to bypass this check.
3. Start the new Setup under the same account. If interrupted, quit the app and retry the same trusted installer. It can replace missing or damaged payload files in its marked directory. If the directory is unrecognized, preserve it for inspection and choose a clean installation after resolving the conflict.
4. On failure, quit the candidate and uninstall it from **Installed apps**. Reinstall the prior known-good package or open the original portable folder. Older versions can use the retained earlier settings file. If necessary, back up the current profile separately before restoring your private backup with the app closed.
5. Before uninstalling, follow the [Codex](../integracoes/codex.html) and [browser](../integracoes/downloads.html) removal instructions for any connectors you registered. Uninstall removes Setup-owned files and the matching login command. It leaves your profile, third-party programs and unrelated files alone.

Startup can be enabled after testing from **Settings → Preferences and activity → Activity**. A conflicting entry belongs to a different copy. Resolve it in that copy. No automatic profile deletion or unattended rollback is performed.

## Build packages from source

The app, notification area and Setup share the Onyx icon from `assets/obsidiana.ico` in the source tree. Keep its transparent center and small images when replacing it. Cargo embeds the icon through the Windows SDK. Packaging takes the wizard images from the same file. The header uses a square image and the welcome and finish pages center the mark on a dark background.

Install PowerShell 7.2+, stable Rust MSVC x64, Visual Studio C++ build tools, a Windows SDK with x64 `rc.exe` and [Inno Setup 6.3+](https://jrsoftware.org/isdl.php) with the Brazilian Portuguese translation. Run at the repository root.

```powershell
pwsh -File scripts/check.ps1
pwsh -File scripts/package.ps1 -TestInstall
```

If Inno is outside its default x86 Program Files directory, supply `-Compiler 'D:\Tools\Inno Setup 6\ISCC.exe'`. For cached dependencies use `-Offline`. The default output is `dist`. Use `-Output` for a fresh directory on each repeat. Packaging refuses to overwrite an existing artifact. Optional `-PresentMon` accepts only the original [2.6.1 console x64 executable](https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.1) with the pinned SHA-256. The accepted digest is `809c339627136cb618b1c702a330045614d90bed42a9a4c74f0d817d8142845a`. Do not include another binary in its place.

The script uses Cargo.lock, embeds an icon and a version resource, selects the [static C runtime](https://doc.rust-lang.org/reference/linkage.html#static-and-dynamic-c-runtimes), checks the x64 executable and builds a portable ZIP, a per-user installer and a SHA-256 manifest. For the unsigned 1.0.0 package, omit both signing parameters. A portable copy always uses manual updates. A signed installation can check, ask to download, and ask again to launch Setup. Verify a downloaded file with `Get-FileHash -Algorithm SHA256` and compare it with an independently trusted manifest.

`-TestInstall` compiles a separate fixture installer locked to a new build subdirectory. It rejects a foreign directory, installs the staged payload, repairs a damaged guide, compares all shipped files and removes the installation while preserving an unrelated marker file. It disables login, shortcuts, app launch and uninstall registration. These production behaviors require a disposable Windows account for verification.

## Sign a release

This optional procedure is for future signed builds. For 1.0.0, use the unsigned build above. Signing requires a trusted Windows release machine and a reviewed commit. The [code signing policy](../docs/releases.md#code-signing-policy) applies. The built-in route uses a dedicated trusted code-signing certificate accessible to Windows in `CurrentUser\My`, a protected signing key, a provider-approved HTTPS RFC 3161 endpoint and [SignTool](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool) from the x64 Windows SDK. Keep the private key with its provider or hardware. Never save it in Git or give it to PR jobs. Do not install test trust roots.

```powershell
$thumb = Read-Host 'Public certificate thumbprint'
$tsa = Read-Host 'Provider HTTPS timestamp URL'
pwsh -File scripts/package.ps1 -CertificateThumbprint $thumb -TimestampUrl $tsa -TestInstall -Output dist/signed
if ($LASTEXITCODE) { throw 'Signing or packaging failed' }
```

Pass the same optional `-PresentMon` file as in the tested build. The thumbprint identifies the certificate in the store. The signature digest and timestamp digest are SHA-256. The script signs Obsidiana before creating the ZIP, then uses the [Inno signing hook](https://jrsoftware.org/ishelp/topic_setup_signtool.htm) for Setup and its uninstaller. It verifies the app and Setup before exporting files. The fixture installer stays unsigned. `-Offline` affects Cargo only. Signing still needs timestamping and Windows may consult revocation services. Failed signing requires a new build. Never distribute partially assembled files.

After building, run the [package identity check](../docs/ai/VALIDATION.md#check-the-packaged-updater) against the final files. Independently inspect the installed app and uninstaller on a disposable system. The first signed installation and any certificate change require a manual transition. Keep the prior copy and profile backup until tested.

## Packaging decision

[Inno Setup](https://jrsoftware.org/ishelp/topic_setup_privilegesrequired.htm) fits the current standard-user Win32 app, optional login and filesystem-based connectors. [WiX](https://docs.firegiant.com/wix/) remains an option for managed MSI deployments. [MSIX](https://learn.microsoft.com/en-us/windows/msix/package/signing-package-overview) would require a trusted package signature and a new validation pass for package identity, connector paths, startup and notification access. Only Inno was built for this candidate.
