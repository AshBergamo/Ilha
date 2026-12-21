#requires -Version 7.2
[CmdletBinding()]
param([switch]$Offline, [switch]$IsolatedWindows)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path -Parent $PSScriptRoot
function Invoke-Checked([string]$Command, [string[]]$Arguments) {
    & $Command @Arguments | Out-Host
    if ($LASTEXITCODE) { throw "$Command $Arguments failed ($LASTEXITCODE)." }
}

Push-Location -LiteralPath $root
try {
    if (!$IsWindows) { throw 'Use a Windows x64 MSVC toolchain.' }
    $flags = @('--locked')
    if ($Offline) { $flags += '--offline' }
    if (Test-Path -LiteralPath .git) {
        Invoke-Checked git @('diff','--check')
        Invoke-Checked git @('diff','--cached','--check')
        $paths = @(git -c core.quotepath=false ls-files --cached --others --exclude-standard)
        if ($LASTEXITCODE) { throw 'Could not list source files.' }
        foreach ($file in $paths) {
            if ($file -match '(^|/)(release|dist|target|\.tooling|\.codex-project-memory|\.env[^/]*|hooks\.json|settings[^/]*\.txt|perifericos[^/]*\.txt|br\.obsidiana\.ilha\.json)(/|$)|\.(exe|zip|msi|sys|dmp|pdb|log|pfx|pem|key|bmp|etl)$') {
                throw "Local data or build output in source list: $file"
            }
            if ($file -match '\.(png|ttf|ico)$' -or !(Test-Path -LiteralPath $file -PathType Leaf)) { continue }
            $text = [IO.File]::ReadAllText((Join-Path $root $file))
            if ($text -match '(?i)[a-z]:[\\/]+Users[\\/]|-----BEGIN [A-Z ]*PRIVATE KEY-----|github_pat_[a-z0-9_]{30}|gh[pousr]_[a-z0-9]{30}|sk-[a-z0-9_-]{30}') {
                throw "Possible private content in $file. Inspect locally."
            }
            if ($file.EndsWith('.md')) {
                foreach ($m in [regex]::Matches($text,'\]\((?!https?://|#)([^)#]+)(?:#[^)]*)?\)')) {
                    $link = $m.Groups[1].Value
                    $dest = [IO.Path]::GetFullPath($link, [IO.Path]::GetDirectoryName((Join-Path $root $file)))
                    if ([IO.Path]::GetRelativePath($root,$dest).StartsWith('..') -or !(Test-Path -LiteralPath $dest)) {
                        throw "Missing or external source link in $file to $link"
                    }
                }
            }
        }
        Write-Output "Source list and local Markdown links checked ($($paths.Count) paths)."
    }
    $catalog = Get-Content -Raw -LiteralPath src/i18n.rs
    $labels = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach ($m in [regex]::Matches($catalog,'(?m)^\s*"([^"]+)"\s*=>')) {
        if (!$labels.Add($m.Groups[1].Value)) { throw "Duplicate label at $($m.Index)." }
    }
    $used = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach ($source in Get-ChildItem src -Recurse -Filter '*.rs' -File) {
        foreach ($m in [regex]::Matches([IO.File]::ReadAllText($source.FullName),'\btr\(\s*"([^"]+)"')) {
            if (!$labels.Contains($m.Groups[1].Value)) { throw "Missing translation in $($source.Name) at $($m.Index)." }
            [void]$used.Add($m.Groups[1].Value)
        }
    }
    if (!$used.Count) { throw 'No UI strings found.' }
    Write-Output "Checked $($used.Count) direct UI labels in the English catalog."
    Invoke-Checked cargo @('fmt','--all','--','--check')
    Invoke-Checked cargo (@('clippy','--all-targets','--all-features') + $flags + @('--','-D','warnings'))
    Invoke-Checked cargo (@('test') + $flags)
    Invoke-Checked node @('integracoes/teste-navegador.cjs')
    & "$PSScriptRoot/test-connectors.ps1"
    Invoke-Checked cargo (@('build','--release') + $flags)
    if ($IsolatedWindows) {
        $metadata = cargo metadata --format-version 1 --no-deps @flags | ConvertFrom-Json
        if ($LASTEXITCODE) { throw 'Cargo metadata failed.' }
        $exe = Join-Path $metadata.target_directory 'release\ilha.exe'
        foreach ($flag in '--test-displays','--diagnostico-menus','--diagnostico-atividades','--diagnostico-janela','--diagnostico-integrado') {
            Invoke-Checked $exe @($flag)
        }
    }
} finally {
    Pop-Location
}
