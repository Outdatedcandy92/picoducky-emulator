$ErrorActionPreference = 'Stop'
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
    throw 'This uninstaller is for native Windows. Use uninstall.sh on macOS/Linux.'
}
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\PicoDuckyEmulator'
$dest = Join-Path $installDir 'picoducky-emu.exe'
if (Test-Path -LiteralPath $dest) {
    if ((Get-Item -LiteralPath $dest -Force).PSIsContainer) {
        throw "Refusing to remove directory: $dest"
    }
    Remove-Item -LiteralPath $dest
}
if ((Test-Path -LiteralPath $installDir) -and
    -not (Get-ChildItem -LiteralPath $installDir -Force | Select-Object -First 1)) {
    [IO.Directory]::Delete($installDir)
}
$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
$newPath = (($userPath -split ';') | Where-Object { $_ -ne $installDir }) -join ';'
if ($newPath -ne $userPath) { [Environment]::SetEnvironmentVariable('Path', $newPath, 'User') }
$env:Path = (($env:Path -split ';') | Where-Object { $_ -ne $installDir }) -join ';'
Write-Output "Removed $dest (if installed)."
Write-Output "Saved firmware and files remain in $env:APPDATA\PicoDuckyEmulator."
Write-Output 'USB/IP dependencies were left unchanged.'
