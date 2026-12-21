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
