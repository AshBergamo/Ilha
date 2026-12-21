#requires -Version 7.2
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path $PSScriptRoot -Parent
$work = Join-Path $(if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root target }) ('connector-' + [guid]::NewGuid().ToString('N'))
$dir = Join-Path $work "fake profile's folder"
[void][IO.Directory]::CreateDirectory($dir)
$exe = Join-Path $dir 'Obsidiana.exe'
[IO.File]::WriteAllText($exe,'fixture')
$script = Join-Path $root 'integracoes/codex.ps1'
$file = Join-Path $dir 'hooks.json'
$opts = @{ Pasta=$dir; Executavel=$exe }
& $script @opts -Conferir | Out-Null
if (Test-Path -LiteralPath $file) { throw 'Dry run wrote to disk.' }
foreach ($bad in '[]','[{"hooks":{}}]','null','{}{}','{"Hooks":{}}','{"hooks":{"Stop":{} }}','{"hooks":{"Stop":[],"Stop":[]}}','{"hooks":{"Stop":null}}','{"hooks":{"Stop":[null]}}','{"hooks":{"x":"a","X":"b"}}','{"hooks":false}',(' '*1MB+'{}')) {
    [IO.File]::WriteAllText($file,$bad)
    $rejected = $false
    try { & $script @opts -Conferir | Out-Null } catch { $rejected = $true }
    if (!$rejected -or [IO.File]::ReadAllText($file) -cne $bad) { throw "Invalid input accepted. Length $($bad.Length)" }
}
$valid = '{"timestamp":"2023-12-21T10:01:00-03:00","num":123456789012345678901234567890,"hooks":{"Start":[],"Stop":[{"hooks":[{"type":"command","command":"test only"}]}]}}'
[IO.File]::WriteAllText($file,$valid)
& $script @opts | Out-Null
$first = [IO.File]::ReadAllText($file)
$doc = [Text.Json.Nodes.JsonNode]::Parse($first)
if ($doc['hooks'].Count -ne 8 -or $doc['hooks']['Stop'].Count -ne 2 -or !$first.Contains('123456789012345678901234567890') -or !$first.Contains('2023-12-21T10:01:00-03:00')) { throw 'Lost foreign hook metadata.' }
if (!$doc['hooks']['Stop'][1]['hooks'][0]['command'].ToString().Contains("profile''s folder")) { throw 'Broken PowerShell quoting.' }
& $script @opts | Out-Null
if ([IO.File]::ReadAllText($file) -cne $first -or @(Get-ChildItem -LiteralPath $dir -Filter *.bak).Count -ne 1) { throw 'Installation not idempotent.' }
& $script @opts -Remover | Out-Null
if ([Text.Json.Nodes.JsonNode]::Parse([IO.File]::ReadAllText($file)).ToJsonString() -cne $valid) { throw 'Removal changed third-party values.' }
Write-Output 'Codex fixture passed. Invalid and ambiguous JSON, size bound, foreign values, backup, idempotence and removal.'

# Replace registry operations with a dictionary local to this script. Use real files only in the fixture.
$mock = @{}
$chrome = 'HKCU:\Software\Google\Chrome\NativeMessagingHosts\br.obsidiana.ilha'
$edge = 'HKCU:\Software\Microsoft\Edge\NativeMessagingHosts\br.obsidiana.ilha'
$folder = [IO.Directory]::CreateDirectory((Join-Path $dir 'integracoes')).FullName
$browser = Join-Path $folder 'navegador.ps1'
$manifest = Join-Path $folder 'br.obsidiana.ilha.json'
Copy-Item -LiteralPath (Join-Path $root 'integracoes/navegador.ps1') -Destination $browser
function Test-Path([string]$LiteralPath, [string]$PathType) {
    if ($LiteralPath.StartsWith('HKCU:')) { return $mock.ContainsKey($LiteralPath) }
    return [IO.File]::Exists($LiteralPath)
}
function Get-Item([string]$LiteralPath,[switch]$Force) {
    if (!$LiteralPath.StartsWith('HKCU:')) { return [IO.FileInfo]::new($LiteralPath) }
    $entry = [pscustomobject]@{ Data = $mock[$LiteralPath] }
    Add-Member -InputObject $entry -MemberType ScriptMethod -Name GetValue -Value {param($n) $this.Data[$n]}
    return $entry
}
function New-Item([string]$Path,[switch]$Force) { $mock[$Path] = @{} }
function Set-Item([string]$LiteralPath,[string]$Value) { $mock[$LiteralPath][''] = $Value }
function Remove-ItemProperty([string]$LiteralPath,[string]$Name) {
    if ($Name -cne '(default)') { throw 'Only the owned default value may be removed.' }
    $mock[$LiteralPath].Remove('')
}
$mock[$chrome] = @{''='another-copy'; extra='keep'}
foreach ($mode in 'owner','manifest') {
    if ($mode -eq 'manifest') {
        $mock[$chrome].Remove('')
        [IO.File]::WriteAllText($manifest, 'unrelated')
    }
    foreach ($option in @(@{Conferir=$true},@{Remover=$true},@{})) {
        $blocked = $false
        try { & $browser @option | Out-Null } catch { $blocked = $true }
        if (!$blocked) { throw "Ignored $mode conflict." }
    }
}
if ([IO.File]::ReadAllText($manifest) -cne 'unrelated') { throw 'Altered foreign manifest.' }
[IO.File]::Delete($manifest)
$preview = & $browser -Conferir
if (!$preview.Contains('\u0027')) { throw 'Manifest escaping differs from Windows PowerShell.' }
if ([IO.File]::Exists($manifest) -or $mock[$chrome].ContainsKey('')) { throw 'Dry run changed fixture.' }
& $browser | Out-Null
& $browser | Out-Null
& $browser -Navegador Edge | Out-Null
if ($mock[$chrome][''] -ne $manifest -or $mock[$edge][''] -ne $manifest) { throw 'Registration failed.' }
& $browser -Remover | Out-Null
if (!$mock[$chrome].ContainsKey('extra') -or $mock[$chrome].ContainsKey('') -or ![IO.File]::Exists($manifest)) { throw 'Lost shared manifest or unrelated value.' }
& $browser -Navegador Edge -Remover | Out-Null
if ([IO.File]::Exists($manifest)) { throw 'Owned manifest was left behind.' }
Write-Output 'Browser fixture passed. Simulated registry, conflicting ownership, shared manifest, dry run and removal.'
