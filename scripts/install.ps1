$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
    throw 'This installer is for native Windows. Use install.sh on macOS/Linux.'
}
$arch = [Environment]::GetEnvironmentVariable('PROCESSOR_ARCHITEW6432')
if (-not $arch) { $arch = $env:PROCESSOR_ARCHITECTURE }
if ($arch -ne 'AMD64') { throw "Unsupported Windows architecture: $arch (requires x64)." }

$repo = 'https://github.com/Outdatedcandy92/picoducky-emulator'
$asset = 'picoducky-emu-x86_64-pc-windows-msvc.exe'
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\PicoDuckyEmulator'
$dest = Join-Path $installDir 'picoducky-emu.exe'
$work = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid().ToString())
$staged = $null

try {
    New-Item -ItemType Directory -Path $work | Out-Null
    $release = Invoke-RestMethod -Uri 'https://api.github.com/repos/Outdatedcandy92/picoducky-emulator/releases/latest'
    $tag = $release.tag_name
    if ($tag -notmatch '^v[A-Za-z0-9._-]+$') { throw 'No valid published release found.' }
    $url = "$repo/releases/download/$tag/$asset"
    Write-Output "Downloading $tag for Windows x64"
    Invoke-WebRequest -UseBasicParsing -Uri "$url.sha256" -OutFile "$work\checksum"
    Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile "$work\$asset"
    $expected = ((Get-Content -LiteralPath "$work\checksum" -Raw).Trim() -split '\s+')[0]
    if ($expected -notmatch '^[0-9a-fA-F]{64}$') { throw 'Invalid SHA-256 checksum.' }
    $actual = (Get-FileHash -LiteralPath "$work\$asset" -Algorithm SHA256).Hash
    if ($expected -ne $actual) { throw 'SHA-256 mismatch; nothing installed.' }

    New-Item -ItemType Directory -Path $installDir -Force | Out-Null
    if (Test-Path -LiteralPath $dest) {
        $existing = Get-Item -LiteralPath $dest -Force
        if ($existing.PSIsContainer -or ($existing.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Refusing to replace directory or link: $dest"
        }
    }
    $staged = Join-Path $installDir ([Guid]::NewGuid().ToString() + '.tmp')
    Copy-Item -LiteralPath "$work\$asset" -Destination $staged
    Move-Item -LiteralPath $staged -Destination $dest -Force
    $staged = $null

    $userPath = [string][Environment]::GetEnvironmentVariable('Path', 'User')
    if ($installDir -notin ($userPath -split ';')) {
        $newPath = ($userPath.TrimEnd(';') + ";$installDir").TrimStart(';')
        [Environment]::SetEnvironmentVariable('Path', $newPath, 'User')
    }
    if ($installDir -notin ($env:Path -split ';')) { $env:Path += ";$installDir" }
    Write-Output "Installed $dest"
    Write-Output 'Start it with: picoducky-emu'
    Write-Output 'Real USB requires usbip-win2: https://github.com/vadimgrn/usbip-win2/releases'
} finally {
    if ($staged -and (Test-Path -LiteralPath $staged)) { Remove-Item -LiteralPath $staged }
    if (Test-Path -LiteralPath $work) { Remove-Item -LiteralPath $work -Recurse -Force }
}
