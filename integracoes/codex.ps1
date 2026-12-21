#requires -Version 7.2
using namespace System.Text.Json
using namespace System.Text.Json.Nodes
param([switch]$Remover, [switch]$Conferir, [string]$Pasta, [string]$Executavel)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (!$Pasta) { $Pasta = if ($env:CODEX_HOME) { $env:CODEX_HOME } else { Join-Path $HOME '.codex' } }
$dir = Get-Item -LiteralPath $Pasta
if (!$dir.PSIsContainer) { throw 'Expected an existing Codex directory.' }
$path = Join-Path $dir.FullName 'hooks.json'
if (!$Executavel) { $Executavel = "$PSScriptRoot\..\Obsidiana.exe" }
$exe = (Resolve-Path -LiteralPath $Executavel).Path
if ($exe -notmatch '^[a-zA-Z]:\\' -or $exe -match '[%!"&|<>\x00-\x1f]') { throw 'Unsupported executable path.' }
$legacy = '"' + $exe + '" --evento-codex'
$command = if ($exe -match '^[a-zA-Z]:[\\a-zA-Z0-9_.-]+$') { $exe + ' --evento-codex' } else { "& '" + $exe.Replace("'","''") + "' --evento-codex" }

# Reject ambiguous keys before constructing a mutable tree. Do not coerce dates or numbers.
function Test-UniqueJsonFields([JsonElement]$Value) {
    if ($Value.ValueKind -eq [JsonValueKind]::Object) {
        $keys = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
        foreach ($member in $Value.EnumerateObject()) {
            if (!$keys.Add($member.Name)) { throw 'Ambiguous JSON keys. No changes made.' }
            Test-UniqueJsonFields $member.Value
        }
    } elseif ($Value.ValueKind -eq [JsonValueKind]::Array) {
        foreach ($item in $Value.EnumerateArray()) { Test-UniqueJsonFields $item }
    }
}
function Read-HookBytes {
    $info = Get-Item -LiteralPath $path -Force
    if ($info.Length -gt 1MB -or $info.Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw 'Expected a regular hooks.json up to 1 MiB.'
    }
    return ,([IO.File]::ReadAllBytes($path))
}
$utf8 = [Text.UTF8Encoding]::new($false, $true)
$original = $null
$config = [JsonObject]::new()
if (Test-Path -LiteralPath $path) {
    $original = Read-HookBytes
    $doc = [JsonDocument]::Parse($utf8.GetString($original).TrimStart([char]0xfeff))
    try {
        Test-UniqueJsonFields $doc.RootElement
        $config = [JsonNode]::Parse($doc.RootElement.GetRawText())
    } finally { $doc.Dispose() }
    if ($config -isnot [JsonObject]) { throw 'Expected a JSON object.' }
}
if (!$config.ContainsKey('hooks')) { $config['hooks'] = [JsonObject]::new() }
$hooks = $config['hooks']
if ($hooks -isnot [JsonObject]) { throw 'Expected a hooks object.' }
$changed = $false
foreach ($name in 'UserPromptSubmit','PermissionRequest','PreToolUse','PostToolUse','PreModelRequest','Stop','Interrupt') {
    if (!$hooks.ContainsKey($name)) {
        if ($Remover) { continue }
        $hooks[$name] = [JsonArray]::new()
    }
    $items = $hooks[$name]
    if ($items -isnot [JsonArray]) { throw "Expected an array for $name." }
    $found = $false
    for ($i = $items.Count - 1; $i -ge 0; $i--) {
        $group = $items[$i]
        if ($group -isnot [JsonObject] -or $group['hooks'] -isnot [JsonArray]) { throw "Invalid hook group in $name." }
        $entries = $group['hooks']
        if ($entries.Count -ne 1 -or $entries[0] -isnot [JsonObject]) { continue }
        $entry = $entries[0]
        if ([string]$entry['type'] -cne 'command' -or [string]$entry['command'] -notin @($command,$legacy)) { continue }
        $found = $true
        if ($Remover) {
            $items.RemoveAt($i)
            $changed = $true
        } elseif ([string]$entry['command'] -cne $command) {
            $entry['command'] = [JsonValue]::Create($command)
            $changed = $true
        }
    }
    if ($Remover) {
        if ($found -and !$items.Count) { [void]$hooks.Remove($name) }
    } elseif (!$found) {
        $new = [ordered]@{hooks=@([ordered]@{type='command';command=$command;timeout=3})}
        if ($name -eq 'PreToolUse') { $new.matcher='(^|__)request_user_input(_async)?$' }
        $items.Add([JsonNode]::Parse(($new | ConvertTo-Json -Depth 5)))
        $changed = $true
    }
}
$json = $config.ToJsonString([JsonSerializerOptions]@{WriteIndented=$true})
$doc = [JsonDocument]::Parse($json)
try { Test-UniqueJsonFields $doc.RootElement } finally { $doc.Dispose() }
$bytes = $utf8.GetBytes($json)
if ($bytes.Length -gt 1MB) { throw 'Updated hooks would exceed 1 MiB.' }
if ($Conferir) { Write-Output "Dry run. Command: $command. Changes: $changed"; return }
if (!$changed) { return }
$tmp = Join-Path $dir.FullName ([guid]::NewGuid().ToString()+'.tmp')
$stream = [IO.File]::Open($tmp,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write)
try {
    try {
        $stream.Write($bytes,0,$bytes.Length)
        $stream.Flush($true)
    } finally { $stream.Dispose() }
    if ($null -eq $original) {
        [IO.File]::Move($tmp,$path)
    } else {
        if (![Collections.StructuralComparisons]::StructuralEqualityComparer.Equals($original,(Read-HookBytes))) {
            throw 'hooks.json changed. Check it before retrying.'
        }
        $backup = $path+'.ilha-'+[guid]::NewGuid().ToString()+'.bak'
        [IO.File]::Replace($tmp,$path,$backup)
        Write-Output "Private backup: $backup"
    }
} finally { [IO.File]::Delete($tmp) }
Write-Output 'Restart Codex and review the changed hooks before enabling them.'
