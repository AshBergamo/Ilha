#requires -Version 7.2
[CmdletBinding()]
param(
    [string]$PresentMon,
    [string]$Compiler = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    [string]$Output,
    [ValidatePattern('\A[a-fA-F0-9]{40}\z')][string]$CertificateThumbprint,
    [ValidatePattern('\Ahttps://[A-Za-z0-9.-]+(/[A-Za-z0-9._~/-]*)?\z')][string]$TimestampUrl,
    [switch]$Offline,
    [switch]$TestInstall
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path -Parent $PSScriptRoot
function Assert-ObsidianaSignature([string]$File) {
    & $signTool verify /pa /all /tw $File
    if ($LASTEXITCODE) { throw 'Windows signature or timestamp verification failed.' }
    $signature = Get-AuthenticodeSignature -LiteralPath $File
    if ($signature.Status -ne 'Valid' -or !$signature.TimeStamperCertificate -or
        $signature.SignerCertificate.Thumbprint -ne $CertificateThumbprint) {
        throw 'Unexpected publisher or missing timestamp.'
    }
}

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
    $signing = $PSBoundParameters.ContainsKey('CertificateThumbprint') -or $PSBoundParameters.ContainsKey('TimestampUrl')
    if ($signing) {
        if (!$CertificateThumbprint -or !$TimestampUrl) { throw 'Specify both -CertificateThumbprint and -TimestampUrl.' }
        $signTool = Join-Path $rc.Directory.FullName 'signtool.exe'
        if (!(Test-Path -LiteralPath $signTool -PathType Leaf)) { throw 'Install SignTool from the Windows SDK.' }
        $cert = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert |
            Where-Object Thumbprint -eq $CertificateThumbprint
        $now = Get-Date
        if (!$cert -or !$cert.HasPrivateKey -or $now -lt $cert.NotBefore -or $now -ge $cert.NotAfter) {
            throw 'Current user has no valid matching code signing certificate with a private key.'
        }
        # /sha1 selects the certificate in the Windows store. Both digests use SHA-256.
        $signArgs = @('sign','/s','My','/sha1',$CertificateThumbprint,'/fd','SHA256','/tr',$TimestampUrl,'/td','SHA256')
    } else {
        Write-Warning 'Unsigned packages. Disclose the signing status in the installation instructions and release notes. Updates require manual installation.'
    }
    $options = @('--locked')
    if ($Offline) { $options += '--offline' }
    $metadata = cargo metadata --format-version 1 --no-deps @options | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Cargo metadata failed.' }
    $version = $metadata.packages[0].version
    if ($version -cnotmatch '^([0-9]+)\.([0-9]+)\.([0-9]+)(?:-(beta|rc)\.(0|[1-9][0-9]*))?$') {
        throw 'Expected a stable, beta.N or rc.N version.'
    }
    $revision = 65535
    if ($Matches[4]) {
        $revision = [int]$Matches[5]
        if ($revision -gt 32767) { throw 'Preview number exceeds 32767.' }
        if ($Matches[4] -eq 'rc') {
            if (!$revision) { throw 'Release candidate numbers start at 1.' }
            $revision += 32767
        }
    }
    $parts = @([int]$Matches[1],[int]$Matches[2],[int]$Matches[3],$revision)
    if ($parts.Where({ $_ -gt 65535 }).Count) { throw 'Version resource overflow.' }
    $name = "Obsidiana-$version-x64"
    $files = "$name-Setup.exe", "$name-Portable.zip", "$name-SHA256.txt"
    foreach ($file in $files) {
        if (Test-Path -LiteralPath (Join-Path $out $file)) { throw "Artifact exists. Select a fresh -Output directory ($file)." }
    }
    $work = Join-Path $metadata.target_directory ('package-' + [guid]::NewGuid().ToString('N'))
    $stage = Join-Path $work 'payload'
    [void][IO.Directory]::CreateDirectory($stage)
    $icon = Join-Path $root 'assets/obsidiana.ico'
    $res = Join-Path $work 'obsidiana.res'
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
    if ($signing) {
        & $signTool @signArgs $exe
        if ($LASTEXITCODE) { throw 'Application signing failed.' }
        Assert-ObsidianaSignature $exe
    }
    $manifest = @(
        'LICENSE', 'NOTICE.md', 'README.md', 'README.pt-BR.md', 'SECURITY.md', 'CHANGELOG.md',
        'docs/images/obsidiana-onyx.png',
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
    # Reuse the icon for both wizard layouts. Inno 6.3 supports 32-bit BMP.
    Add-Type -AssemblyName System.Drawing
    $mark = if ([Drawing.Icon].GetMember('ExtractIcon').Length) {
        [Drawing.Icon]::ExtractIcon($icon, 0, 256)
    } else {
        [Drawing.Icon]::new($icon, 128, 128)
    }
    if (!$mark) { throw 'Could not load the wizard icon.' }
    $side = $small = $graphics = $null
    try {
        $small = $mark.ToBitmap()
        $mid = [int]($small.Width / 2)
        if ($small.Width -ne $small.Height -or $small.Width -lt 128 -or
            $small.GetPixel($mid, $mid).A -ne 0 -or $small.GetPixel($mid, [int]($mid / 4)).A -lt 200) {
            throw 'Setup needs a large Onyx icon with an open center.'
        }
        $side = [Drawing.Bitmap]::new(328, 628)
        $graphics = [Drawing.Graphics]::FromImage($side)
        $graphics.Clear([Drawing.Color]::FromArgb(16, 19, 26))
        $graphics.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $graphics.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
        $graphics.DrawImage($small, 52, 202, 224, 224)
        $graphics.Flush()
        $side.Save((Join-Path $work 'welcome.bmp'), [Drawing.Imaging.ImageFormat]::Bmp)
        $small.Save((Join-Path $work 'header.bmp'), [Drawing.Imaging.ImageFormat]::Bmp)
    } finally {
        ${graphics}?.Dispose()
        ${side}?.Dispose()
        ${small}?.Dispose()
        $mark.Dispose()
    }
    $flags = @('/Q', "/DPayload=$stage", "/DIcon=$icon", "/DWizardDir=$work", "/DVersion=$version", "/DWinVersion=$($parts -join '.')", "/O$work")
    $production = @()
    if ($signing) {
        # Inno also signs the uninstaller. Never pass signing flags to the disposable fixture.
        $tool = '/SObsidianaPublisher=$q' + $signTool + '$q ' + ($signArgs -join ' ') + ' $f'
        $production = @('/DSignObsidiana', $tool)
    }
    & $Compiler @flags @production "/F$name-Setup" installer/obsidiana.iss
    if ($LASTEXITCODE) { throw 'Setup build failed.' }
    $setup = Join-Path $work $files[0]
    if ($signing) {
        Assert-ObsidianaSignature $exe
        Assert-ObsidianaSignature $setup
    }
    $setupInfo = (Get-Item -LiteralPath $setup).VersionInfo
    if ($setupInfo.ProductName.TrimEnd() -cne 'Obsidiana' -or $setupInfo.FileDescription.TrimEnd() -cne 'Obsidiana Setup') {
        throw 'Unexpected Setup identity.'
    }
    if ((Get-Item -LiteralPath $setup).Length -gt 32MB) { throw 'Setup exceeds the updater limit.' }
    foreach ($file in $exe, $setup) {
        $info = (Get-Item -LiteralPath $file).VersionInfo
        if ($info.ProductVersion.Trim() -cne $version -or $info.FileVersionRaw.ToString() -cne ($parts -join '.')) {
            throw 'Application or Setup version does not match the update channel.'
        }
    }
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
