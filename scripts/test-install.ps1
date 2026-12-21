#requires -Version 7.2
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Compiler,
    [Parameter(Mandatory)][string[]]$Flags,
    [Parameter(Mandatory)][string]$Work,
    [Parameter(Mandatory)][string]$Payload
)
$ErrorActionPreference = 'Stop'
$trial = [guid]::NewGuid().ToString('N')
$install = Join-Path $Work "fixture-$trial"
if (Test-Path -LiteralPath $install) { throw 'Fixture already exists.' }
if ($install -match "['{}]") { throw 'Unsupported Inno test directory.' }
& $Compiler @Flags "/DTrial=$trial" "/DTrialPath=$install" '/FFixtureSetup' installer/obsidiana.iss
if ($LASTEXITCODE) { throw 'Test installer compilation failed.' }
$setup = Join-Path $Work 'FixtureSetup.exe'
$uninstaller = Join-Path $install 'unins000.exe'
$sentinel = Join-Path $install 'user-owned.txt'
function Invoke-FixtureSetup([string]$Path, [string]$Options, [string]$Name, [bool]$Reject=$false) {
    $log = Join-Path $Work "$Name.log"
    $argsLine = '/VERYSILENT /SUPPRESSMSGBOXES /SP- /NORESTART /LOG="' + $log + '" ' + $Options
    $p = Start-Process -FilePath $Path -ArgumentList $argsLine -WindowStyle Hidden -PassThru -Wait
    if ($Reject) {
        if (!$p.ExitCode) { throw 'Accepted an unrelated directory.' }
        return
    }
    if ($p.ExitCode) { throw "Fixture $Name returned $($p.ExitCode). See $log" }
}
[void][IO.Directory]::CreateDirectory($install)
$marker = Join-Path $install 'obsidiana.install'
[IO.File]::WriteAllText($marker, 'unrelated')
Invoke-FixtureSetup $setup ('/DIR="' + $install + '"') 'foreign' $true
if ([IO.File]::ReadAllText($marker) -cne 'unrelated' -or (Test-Path -LiteralPath $uninstaller)) { throw 'Foreign folder was modified.' }
[IO.File]::Delete($marker)
Write-Output 'Fixture rejected a foreign directory without modifying it.'
foreach ($stage in 'install','repair') {
    Invoke-FixtureSetup $setup ('/DIR="' + $install + '"') $stage
    foreach ($file in Get-ChildItem -LiteralPath $Payload -File -Recurse) {
        $dest = Join-Path $install ([IO.Path]::GetRelativePath($Payload, $file.FullName))
        if ((Get-FileHash -LiteralPath $dest).Hash -ne (Get-FileHash -LiteralPath $file.FullName).Hash) {
            throw 'Payload hash mismatch'
        }
    }
    if (!(Test-Path -LiteralPath $uninstaller)) { throw 'Expected fixture uninstaller.' }
    if ($stage -eq 'install') {
        [IO.File]::WriteAllText($sentinel, 'preserve')
        [IO.File]::WriteAllText((Join-Path $install 'integracoes/guide.css'), 'simulate interrupted update')
    }
    Write-Output "Fixture $stage passed. Every shipped file matched."
}
Invoke-FixtureSetup $uninstaller '' 'uninstall'
if ([IO.File]::ReadAllText($sentinel) -ne 'preserve') { throw 'Uninstaller deleted user data.' }
$remaining = @(Get-ChildItem -LiteralPath $install -Recurse -File -Force | Where-Object FullName -ne $sentinel)
if ($remaining.Count) { throw "Unexpected installed files after removal: $($remaining.Name)" }
Write-Output 'Fixture uninstall passed. Only the user-owned marker remains.'
