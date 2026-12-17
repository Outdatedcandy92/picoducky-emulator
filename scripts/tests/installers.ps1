$ErrorActionPreference = 'Stop'
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$work = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid().ToString())
$savedLocalAppData = $env:LOCALAPPDATA
$savedAppData = $env:APPDATA
$savedPath = $env:Path
$savedUserPath = [Environment]::GetEnvironmentVariable('Path', 'User')
$savedArch = $env:PROCESSOR_ARCHITECTURE
$savedWowArch = $env:PROCESSOR_ARCHITEW6432
$script:mode = 'ok'
$script:requests = @()
$script:count = 0
$script:fixture = Join-Path $work 'payload'

function Assert($condition, $message) {
    if (-not $condition) { throw $message }
}
function Pass($message) {
    $script:count++
    Write-Output "ok $script:count - $message"
}
function Invoke-RestMethod($Uri) {
    Assert ($Uri -eq 'https://api.github.com/repos/Outdatedcandy92/picoducky-emulator/releases/latest') 'Unexpected API URL'
    if ($script:mode -eq 'no-release') { throw 'No releases found' }
    return @{ tag_name = 'v0.2.0' }
}
function Invoke-WebRequest($Uri, $OutFile, [switch]$UseBasicParsing) {
    $script:requests += $Uri
    Assert ($Uri -like 'https://github.com/Outdatedcandy92/picoducky-emulator/releases/download/v0.2.0/*') 'Unexpected asset URL'
    if ($script:mode -eq 'download-failure') { throw 'Download failed' }
    if ($Uri.EndsWith('.sha256')) {
        $hash = (Get-FileHash -LiteralPath $script:fixture -Algorithm SHA256).Hash
        if ($script:mode -eq 'invalid-checksum') { $hash = 'invalid' }
        [IO.File]::WriteAllText($OutFile, "$hash  picoducky-emu-x86_64-pc-windows-msvc.exe")
    } elseif ($script:mode -eq 'corrupt') {
        [IO.File]::WriteAllText($OutFile, 'corrupt')
    } else {
        Copy-Item -LiteralPath $script:fixture -Destination $OutFile
    }
}

try {
    New-Item -ItemType Directory -Path "$work\home with spaces" | Out-Null
    $env:LOCALAPPDATA = "$work\home with spaces\Local"
    $env:APPDATA = "$work\home with spaces\Roaming"
    $env:PROCESSOR_ARCHITECTURE = 'AMD64'
    $env:PROCESSOR_ARCHITEW6432 = $null
    [Environment]::SetEnvironmentVariable('Path', '', 'User')
    [IO.File]::WriteAllText($script:fixture, 'fake emulator')
    $installDir = Join-Path $env:LOCALAPPDATA 'Programs\PicoDuckyEmulator'
    $dest = Join-Path $installDir 'picoducky-emu.exe'
    $installer = Join-Path $root 'scripts\install.ps1'
    $uninstaller = Join-Path $root 'scripts\uninstall.ps1'

    & $installer
    Assert ((Get-Content -LiteralPath $dest -Raw) -eq 'fake emulator') 'Wrong installed binary'
    Assert ($installDir -in ($env:Path -split ';')) 'Current PATH missing installation'
    Assert ($installDir -in ([Environment]::GetEnvironmentVariable('Path', 'User') -split ';')) 'User PATH missing installation'
    Pass 'install with spaces in the path and an empty user PATH'
    & $installer
    $entries = @([Environment]::GetEnvironmentVariable('Path', 'User') -split ';' | Where-Object { $_ -eq $installDir })
    Assert ($entries.Count -eq 1) 'Duplicate PATH entry'
    Pass 'reinstall without duplicate PATH entries'

    foreach ($failure in @('corrupt', 'invalid-checksum', 'download-failure', 'no-release')) {
        $script:mode = $failure
        $failed = $false
        try { & $installer } catch { $failed = $true }
        Assert $failed "Expected failure: $failure"
        Assert ((Get-Content -LiteralPath $dest -Raw) -eq 'fake emulator') 'Existing binary changed on failure'
        Pass "$failure preserves the installed executable"
    }
    $script:mode = 'ok'
    $env:PROCESSOR_ARCHITECTURE = 'ARM64'
    $failed = $false
    try { & $installer } catch { $failed = $true }
    Assert $failed 'Unsupported architecture accepted'
    $env:PROCESSOR_ARCHITECTURE = 'AMD64'
    Pass 'unsupported architecture is rejected'

    New-Item -ItemType Directory -Path "$env:APPDATA\PicoDuckyEmulator" | Out-Null
    [IO.File]::WriteAllText("$env:APPDATA\PicoDuckyEmulator\flash.bin", 'saved flash')
    [IO.File]::WriteAllText("$installDir\other-file", 'keep')
    & $uninstaller
    Assert (-not (Test-Path -LiteralPath $dest)) 'Executable remains'
    Assert (Test-Path -LiteralPath "$env:APPDATA\PicoDuckyEmulator\flash.bin") 'Saved flash was deleted'
    Assert (Test-Path -LiteralPath "$installDir\other-file") 'Neighboring file was deleted'
    Assert ($installDir -notin ([Environment]::GetEnvironmentVariable('Path', 'User') -split ';')) 'User PATH entry remains'
    Assert ($installDir -notin ($env:Path -split ';')) 'Current PATH entry remains'
    Pass 'uninstall preserves data and neighboring files and removes PATH entries'
    & $uninstaller
    Pass 'uninstall is repeatable'
    New-Item -ItemType Directory -Path $dest | Out-Null
    $failed = $false
    try { & $uninstaller } catch { $failed = $true }
    Assert $failed 'Uninstaller accepted a directory'
    Assert (Test-Path -LiteralPath $dest -PathType Container) 'Directory was removed'
    Pass 'uninstaller refuses a directory'
    Write-Output "$script:count installer checks passed"
} finally {
    [Environment]::SetEnvironmentVariable('Path', $savedUserPath, 'User')
    $env:LOCALAPPDATA = $savedLocalAppData
    $env:APPDATA = $savedAppData
    $env:Path = $savedPath
    $env:PROCESSOR_ARCHITECTURE = $savedArch
    $env:PROCESSOR_ARCHITEW6432 = $savedWowArch
    if (Test-Path -LiteralPath $work) { Remove-Item -LiteralPath $work -Recurse -Force }
}
