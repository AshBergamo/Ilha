#requires -Version 5.1
param([ValidateSet('Chrome','Edge')][string]$Navegador='Chrome',[switch]$Remover,[switch]$Conferir)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$base = if ($Navegador -eq 'Edge') { 'Microsoft\Edge' } else { 'Google\Chrome' }
$key = "HKCU:\Software\$base\NativeMessagingHosts\br.obsidiana.ilha"
$exe = [IO.Path]::GetFullPath("$PSScriptRoot\..\Obsidiana.exe")
$file = Join-Path $PSScriptRoot 'br.obsidiana.ilha.json'
$config = [ordered]@{
    name = 'br.obsidiana.ilha'
    description = 'Obsidiana'
    path = $exe
    type = 'stdio'
    allowed_origins = @('chrome-extension://glhgabkphcdjdmnijngijfmpijicfdpi/')
}
# Stable representation on Windows PowerShell and PowerShell 7.
$json = if ($PSVersionTable.PSVersion.Major -ge 6) {
    $config | ConvertTo-Json -Compress -EscapeHandling EscapeHtml
} else {
    $config | ConvertTo-Json -Compress
}
if (!$Remover -and !(Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'Obsidiana.exe not found in the parent folder.' }
$registered = $false
if (Test-Path -LiteralPath $key) {
    $old = (Get-Item -LiteralPath $key).GetValue('')
    if ($null -ne $old -and $old -ne $file) { throw 'A different copy owns this host. Remove it from its original location first.' }
    $registered = $old -eq $file
}
$present = Test-Path -LiteralPath $file
if ($present) {
    $info = Get-Item -LiteralPath $file -Force
    if ($info.Attributes -band [IO.FileAttributes]::ReparsePoint -or $info.Length -gt 16384 -or [IO.File]::ReadAllText($file) -cne $json) {
        throw 'Unexpected host manifest. No changes made.'
    }
}
if ($Conferir) { Write-Output $json; return }
if ($Remover) {
    if ($registered) {
        $entry = Get-Item -LiteralPath $key
        if ($entry.GetValue('') -ne $file) { throw 'Registration changed.' }
        Remove-ItemProperty -LiteralPath $key -Name '(default)'
    }
    $other = if ($Navegador -eq 'Edge') { 'Google\Chrome' } else { 'Microsoft\Edge' }
    $otherKey = "HKCU:\Software\$other\NativeMessagingHosts\br.obsidiana.ilha"
    if ($present -and (!(Test-Path -LiteralPath $otherKey) -or (Get-Item -LiteralPath $otherKey).GetValue('') -ne $file)) {
        if ([IO.File]::ReadAllText($file) -ceq $json) { [IO.File]::Delete($file) }
    }
    return
}
if (!$present) {
    $stream = [IO.File]::Open($file,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write)
    try {
        $bytes = [Text.Encoding]::UTF8.GetBytes($json)
        $stream.Write($bytes,0,$bytes.Length)
    } finally { $stream.Dispose() }
}
if (!$registered) {
    if (!(Test-Path -LiteralPath $key)) { New-Item -Path $key -Force | Out-Null }
    if ($null -ne (Get-Item -LiteralPath $key).GetValue('')) { throw 'Registration changed.' }
    Set-Item -LiteralPath $key -Value $file
}
Write-Output 'Load the local navegador folder as an unpacked extension.'
