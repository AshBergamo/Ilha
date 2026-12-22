# Validation ladder

Use Windows x64 with a stable MSVC Rust toolchain, Windows SDK, C++ build tools and Node.js for the extension test. Start at the root. Only use `--offline` with a populated Cargo cache. Run `pwsh -File scripts/check.ps1` on PowerShell 7.2+. Add `-IsolatedWindows` if the session can create a separate Win32 desktop. No check should change the input desktop. A locked-down session may still allow pure tests.

For a focused, offline test try `cargo test --locked --offline navigation::` and verify the filter actually ran tests. For the full set the script covers the following commands plus checks for local paths, sensitive artifacts, Markdown links, connector ownership and missing direct translations.

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --locked
cargo build --release --locked
node integracoes/teste-navegador.cjs
git diff --check
```

A Windows test binary is a GUI executable. Wait for it in PowerShell and check the exit code. The following diagnostics use a separate Win32 desktop with test state. They do not validate a real notification, online account or physical device.

```powershell
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$exe = Join-Path $target 'release\ilha.exe'
foreach ($flag in '--test-displays','--diagnostico-menus','--diagnostico-atividades','--diagnostico-janela','--diagnostico-integrado') {
    & $exe $flag | Out-Host
    if ($LASTEXITCODE) { throw "$flag failed" }
}
& $exe --previews-portabilidade .\target\previews | Out-Host
if ($LASTEXITCODE) { throw 'PT export failed' }
& $exe --previews-portabilidade-en .\target\previews-en | Out-Host
if ($LASTEXITCODE) { throw 'EN export failed' }
```

Use new, empty output folders for the two preview commands. A build in a shared target can still run a stale binary if a build command failed. Stop on a nonzero status and compare version resources before packaging.

Review changed screens at 96, 120, 144 and 192 DPI. Check dynamic states, clipped labels, focus, keyboard access, hover, reduced motion and click-through. A still export proves layout only. Do not run `--ignored` as a group. Some tests explicitly require hardware or external software. Never change audio, radios, desktop focus, login, GPU settings or user data for an unattended test.

For packaging, run the [installer test](../../installer/README.md). For performance, report observation window, median/range and whether the overlay, optional helper and compositor were included. Compare a reproducible workload against a clean baseline. For contributions follow [risk and review](../../CONTRIBUTING.md).

## Check the packaged updater

Use a fresh output directory. Extract the ZIP completely into a separate `Portable` folder under that directory. Set the SDK path to an installed, Microsoft-signed x64 SignTool. This test reads the actual resources, checks Windows trust, rejects the wrong publisher, inspects the installation marker and tests cleanup without starting Setup. Use `signed` only for the trusted production pair. Windows can access certificate revocation services.

```powershell
$dir = 'dist/local'
$env:OBSID_APP = (Get-Item "$dir/Portable/Obsidiana.exe").FullName
$env:OBSID_SETUP = (Get-Item "$dir/*-x64-Setup.exe").FullName
$env:OBSID_SIGNTOOL = (Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" | Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1).FullName
$env:OBSID_SIGNATURE = 'unsigned'
cargo test --locked updates::tests::packaged_setup_identity_and_windows_trust -- --ignored --exact
if ($LASTEXITCODE) { throw 'Package verification failed' }
```

Only with permission to contact GitHub, run the following metadata check. Use `private` to expect inaccessible results from both channels and `public` after a visibility change. If the repository has only a prerelease, Stable should report no release. A successful metadata request cannot validate an installation.

```powershell
$env:OBSID_FEED = 'public'
cargo test --locked updates::tests::anonymous_release_channels -- --ignored --exact --nocapture
if ($LASTEXITCODE) { throw 'Unexpected update channel result' }
```

For unsigned 1.0.0, verify the manual offer, profile retention and rollback from the previous beta on a disposable account. Confirm that the app cannot authorize a download or launch. For a future signed release, test an older signed installation against a newer authorized release signed with the same certificate. Deny each prompt in turn, switch channels, cancel Setup once and finally complete an upgrade. Check the retained profile, startup path, restored app and uninstaller. Test the manual transition from an unsigned version as well.
