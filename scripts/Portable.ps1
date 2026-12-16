# Assemble a portable Windows x64 build from pinned upstream releases.
# Run after Build.ps1. Downloaded binaries are cached outside of source control.
[CmdletBinding()]
param([switch]$ToolsOnly, [string]$OutputDirectory)
$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
$cache = Join-Path $project 'target\native-cache'
$stage = Join-Path $project 'dist\Kitclip Portable'
$tools = Join-Path $stage 'bin'
$licenses = Join-Path $stage 'licenses'
if (-not $OutputDirectory) { $OutputDirectory = Join-Path $project 'dist' }
if (-not $ToolsOnly) { New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null }
$archive = [IO.Path]::GetFullPath((Join-Path $OutputDirectory 'Kitclip-Windows-x64.7z'))
$seven = (Get-Command 7z.exe -ErrorAction Stop).Source
New-Item -ItemType Directory -Path $cache,$tools,$licenses -Force | Out-Null

function Save-KitclipTool([string]$File, [string]$Source, [string]$Sha256) {
    if (-not (Test-Path -LiteralPath $File)) {
        $partial = "$File.partial"
        curl.exe --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --retry 2 --connect-timeout 15 --limit-rate 6M --max-time 300 --output $partial $Source
        if ($LASTEXITCODE -ne 0) { throw "Download failed for $File" }
        if ($Sha256 -and ((Get-FileHash -LiteralPath $partial -Algorithm SHA256).Hash -ne $Sha256)) {
            throw "Unexpected hash for $File"
        }
        Move-Item -LiteralPath $partial -Destination $File
    } elseif ($Sha256 -and ((Get-FileHash -LiteralPath $File -Algorithm SHA256).Hash -ne $Sha256)) {
        throw "Unexpected cached file for $File"
    }
    Write-Output ("Ready  " + [IO.Path]::GetFileName($File))
}

$ff = Join-Path $cache 'ffmpeg-9.1-essentials_build.7z'
Save-KitclipTool $ff 'https://www.gyan.dev/ffmpeg/builds/packages/ffmpeg-9.1-essentials_build.7z' '835b9a733445ba7a56a37a26cf7bde84e2f3ce7da2a8ec984276bb2abb1b922c'
$ffroot = Join-Path $cache 'ffmpeg-9.1-essentials_build'
if (-not (Test-Path -LiteralPath (Join-Path $ffroot 'bin\ffprobe.exe'))) {
    & $seven x $ff "-o$cache" '-mmt=1' '-y' '-bso0' '-bsp0' '-ir!ffmpeg.exe' '-ir!ffprobe.exe' '-ir!LICENSE' '-ir!README.txt'
    if ($LASTEXITCODE -ne 0) { throw 'FFmpeg extraction failed.' }
}
foreach ($file in 'ffmpeg.exe','ffprobe.exe') {
    $dst = Join-Path $tools $file
    $src = Join-Path $ffroot "bin\$file"
    if (-not (Test-Path -LiteralPath $dst)) { Copy-Item -LiteralPath $src -Destination $dst }
    elseif ((Get-Item -LiteralPath $src).Length -ne (Get-Item -LiteralPath $dst).Length) { throw "Check $dst before repackaging" }
}
Copy-Item -LiteralPath (Join-Path $ffroot 'LICENSE') -Destination (Join-Path $licenses 'FFmpeg.txt')
Copy-Item -LiteralPath (Join-Path $ffroot 'README.txt') -Destination (Join-Path $licenses 'FFmpeg-build.txt')
# A launched staging copy may have updated itself. Always package the pinned release.
$downloader = Join-Path $cache 'yt-dlp-2026.12.12.exe'
Save-KitclipTool $downloader 'https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/yt-dlp.exe' '4ecf269cf8d492df9a1e5c8b52658a2b531bb18cb7739045229707fa3d8c76b6'
Copy-Item -LiteralPath $downloader -Destination (Join-Path $tools 'yt-dlp.exe')
Save-KitclipTool (Join-Path $tools 'qjs.exe') 'https://github.com/quickjs-ng/quickjs/releases/download/v0.18.0/qjs-windows-x86_64.exe' 'ff03398d74ea6e6bd3a8e58058f7003225abcac229d7d57775b7aaae812a49c7'
Save-KitclipTool (Join-Path $licenses 'QuickJS-NG.txt') 'https://raw.githubusercontent.com/quickjs-ng/quickjs/v0.18.0/LICENSE' ''
Save-KitclipTool (Join-Path $licenses 'yt-dlp.txt') 'https://raw.githubusercontent.com/yt-dlp/yt-dlp/2026.12.12/LICENSE' ''
Save-KitclipTool (Join-Path $licenses 'yt-dlp-third-party.txt') 'https://raw.githubusercontent.com/yt-dlp/yt-dlp/2026.12.12/THIRD_PARTY_LICENSES.txt' ''
if ($ToolsOnly) { return }

Copy-Item -LiteralPath (Join-Path $project 'dist\Kitclip.exe') -Destination $stage
Set-Content -LiteralPath (Join-Path $stage 'portable.flag') -Value 'Keep preferences in the data folder.' -Encoding Ascii
Copy-Item -LiteralPath (Join-Path $project 'PORTABLE.txt') -Destination $stage
if (Test-Path -LiteralPath $archive) { throw "The output archive already exists at $archive." }
Push-Location -LiteralPath $stage
try {
    # Always include only known files. Never archive preferences or downloads.
    & $seven a -t7z '-mmt=1' '-mx=5' '-md=128m' '-ms=on' '-bsp0' $archive 'Kitclip.exe' 'PORTABLE.txt' 'portable.flag' 'bin\ffmpeg.exe' 'bin\ffprobe.exe' 'bin\qjs.exe' 'bin\yt-dlp.exe' 'licenses\FFmpeg.txt' 'licenses\FFmpeg-build.txt' 'licenses\yt-dlp.txt' 'licenses\yt-dlp-third-party.txt' 'licenses\QuickJS-NG.txt'
    if ($LASTEXITCODE -ne 0) { throw 'Packaging failed.' }
    & $seven t '-mmt=1' '-bsp0' $archive
    if ($LASTEXITCODE -ne 0) { throw 'Archive check failed.' }
} finally { Pop-Location }
Get-FileHash -LiteralPath $archive -Algorithm SHA256
