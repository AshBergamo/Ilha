#requires -Version 7.2
[CmdletBinding()]
param(
    [string]$PresentMon,
    [string]$Compiler = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    [string]$Output,
    [switch]$Offline,
    [switch]$TestInstall
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path -Parent $PSScriptRoot
$oldFlags = $env:CARGO_ENCODED_RUSTFLAGS
Push-Location -LiteralPath $root
try {
    if (!$IsWindows) { throw 'Use Windows x64 with the MSVC toolchain.' }
    if (!$Output) { $Output = Join-Path $root 'dist' }
    $out = [IO.Directory]::CreateDirectory($Output).FullName
    if (!(Test-Path -LiteralPath $Compiler -PathType Leaf)) { throw 'Install Inno Setup 6.3+ or pass -Compiler.' }
    if ($PresentMon) {
        $expected = '809C339627136CB618B1C702A330045614D90BED42A9A4C74F0D817D8142845A'
        if ((Get-FileHash -LiteralPath $PresentMon).Hash -ne $expected) { throw 'Unexpected PresentMon digest' }
        $PresentMon = (Resolve-Path -LiteralPath $PresentMon).Path
    }
    $rc = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\rc.exe" |
        Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
    if (!$rc) { throw 'Install the Windows SDK (x64 resource compiler).' }
    $options = @('--locked')
    if ($Offline) { $options += '--offline' }
    $metadata = cargo metadata --format-version 1 --no-deps @options | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Cargo metadata failed.' }
    $version = $metadata.packages[0].version
    if ($version -notmatch '^(\d+)\.(\d+)\.(\d+)(?:-beta\.(\d+))?$') { throw 'Expected SemVer stable or beta.N' }
    $parts = @([int]$Matches[1],[int]$Matches[2],[int]$Matches[3],$(if ($Matches[4]) {[int]$Matches[4]} else {65535}))
    if ($version.EndsWith('-beta.65535')) { throw 'The fourth component 65535 is reserved for stable releases.' }
    if ($parts.Where({ $_ -gt 65535 })) { throw 'Version resource overflow.' }
    $name = "Obsidiana-$version-x64"
    $files = "$name-Setup.exe", "$name-Portable.zip", "$name-SHA256.txt"
    foreach ($file in $files) {
        if (Test-Path -LiteralPath (Join-Path $out $file)) { throw "Artifact exists. Select a fresh -Output directory ($file)." }
    }
    $work = Join-Path $metadata.target_directory ('package-' + [guid]::NewGuid().ToString('N'))
    $stage = Join-Path $work 'payload'
    [void][IO.Directory]::CreateDirectory($stage)
    $icon = Join-Path $work 'obsidiana.ico'
    $res = Join-Path $work 'obsidiana.res'
    $iconTool = Join-Path $work 'icon.exe'
    rustc --edition 2021 installer/icon.rs -o $iconTool
    if ($LASTEXITCODE) { throw 'Icon build failed.' }
    & $iconTool $icon
    if ($LASTEXITCODE) { throw 'Icon export failed.' }
    $header = "#define VERSION_NUM $($parts -join ',')`n#define VERSION_STR `"$version\0`""
    $resource = Join-Path $work 'obsidiana.rc'
    [IO.File]::WriteAllText($resource, $header + "`n" + (Get-Content installer/obsidiana.rc -Raw), [Text.Encoding]::ASCII)
    & $rc.FullName /nologo /i $work /fo $res $resource
    if ($LASTEXITCODE) { throw 'Windows resource build failed.' }
    $cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
    $rustup = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $HOME '.rustup' }
    $env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$env:USERPROFILE=/home/build",
        "--remap-path-prefix=$cargo=/cargo", "--remap-path-prefix=$rustup=/rustup",
        "--remap-path-prefix=$root=/src", '-Ctarget-feature=+crt-static',
        '-Clink-arg=/PDBALTPATH:%_PDB%') -join [char]31
    $target = 'x86_64-pc-windows-msvc'
    cargo rustc --release --bin ilha --jobs 3 --target $target @options -- "-Clink-arg=$res"
    if ($LASTEXITCODE) { throw 'Release build failed.' }
    $exe = Join-Path $stage 'Obsidiana.exe'
    Copy-Item -LiteralPath (Join-Path $metadata.target_directory "$target\release\ilha.exe") -Destination $exe
    $pe = [IO.File]::ReadAllBytes($exe)
    $offset = [BitConverter]::ToInt32($pe, 60)
    if ([BitConverter]::ToUInt16($pe, $offset + 4) -ne 0x8664) { throw 'Unexpected PE target.' }
    if ((Get-Item -LiteralPath $exe).VersionInfo.ProductVersion -ne $version) { throw 'Missing or stale application version.' }
    foreach ($encoding in [Text.Encoding]::ASCII, [Text.Encoding]::Unicode) {
        if ($encoding.GetString($pe) -match '(?i)[A-Z]:[\\/]Users[\\/]|\\\.tooling\\|VCRUNTIME140(?:_1)?\.dll|MSVCP140\.dll') {
            throw 'Local path or external VC runtime in the executable.'
        }
    }
    $manifest = @(
        'LICENSE', 'NOTICE.md', 'README.md', 'README.pt-BR.md', 'SECURITY.md', 'CHANGELOG.md',
        'installer/README.md', 'docs/images/home-en.png', 'docs/images/options-en.png',
        'docs/images/home-pt-BR.png', 'docs/images/options-pt-BR.png',
        'licenses/windows-rs-MIT.txt', 'licenses/icon-references.txt', 'assets/Geist-OFL.txt', 'assets/Figtree-OFL.txt',
        'integracoes/navegador.ps1', 'integracoes/codex.ps1',
        'integracoes/navegador/worker.js','integracoes/navegador/manifest.json',
        'integracoes/guide.css','integracoes/codex.html','integracoes/cpu.html',
        'integracoes/fps.html','integracoes/downloads.html','integracoes/media.html'
    )
    $manifest += 'licenses/PresentMon-MIT.txt'
    if ($PresentMon) {
        $bundled = Join-Path $stage 'PresentMon-2.6.1-x64.exe'
        Copy-Item -LiteralPath $PresentMon -Destination $bundled
        if ((Get-FileHash -LiteralPath $bundled).Hash -ne $expected) { throw 'Staged PresentMon digest mismatch' }
    }
    foreach ($file in $manifest) {
        $dest = Join-Path $stage $file
        [void][IO.Directory]::CreateDirectory((Split-Path $dest))
        Copy-Item -LiteralPath $file -Destination $dest
    }
    $flags = @('/Q', "/DPayload=$stage", "/DIcon=$icon", "/DVersion=$version", "/DWinVersion=$($parts -join '.')", "/O$work")
    & $Compiler @flags "/F$name-Setup" installer/obsidiana.iss
    if ($LASTEXITCODE) { throw 'Setup build failed.' }
    $zip = Join-Path $work $files[1]
    [IO.Compression.ZipFile]::CreateFromDirectory($stage, $zip)
    if ($TestInstall) {
        & "$PSScriptRoot/test-install.ps1" -Compiler $Compiler -Flags $flags -Work $work -Payload $stage
    }
    $lines = foreach ($file in $files[0..1]) {
        $path = Join-Path $work $file
        [IO.File]::Copy($path, (Join-Path $out $file), $false)
        "$((Get-FileHash -LiteralPath $path).Hash.ToLowerInvariant())  $file"
    }
    $lines | Set-Content -LiteralPath (Join-Path $out $files[2]) -Encoding ascii
    $lines
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $oldFlags
    Pop-Location
}
