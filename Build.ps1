# Build a local Windows release with the MSVC toolchain.
$ErrorActionPreference = 'Stop'
$oldPath = $env:Path
$oldFlags = $env:CARGO_ENCODED_RUSTFLAGS
Push-Location -LiteralPath $PSScriptRoot
try {
    # Keep source locations in compiler diagnostics independent of the build machine.
    $flags = @()
    if ($oldFlags) { $flags += $oldFlags.Split([char]31) }
    elseif ($env:RUSTFLAGS) { $flags += ($env:RUSTFLAGS -split '\s+' | Where-Object { $_ }) }
    foreach ($mapping in @("--remap-path-prefix=$env:USERPROFILE=/builder", "--remap-path-prefix=$PSScriptRoot=.")) {
        if ($mapping -notin $flags) { $flags += $mapping }
    }
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    if (-not (Get-Command cargo.exe -ErrorAction SilentlyContinue)) {
        $cargo = Get-Item "$env:USERPROFILE\.rustup\toolchains\*-x86_64-pc-windows-msvc\bin\cargo.exe" -ErrorAction SilentlyContinue |
            Sort-Object LastWriteTime -Descending | Select-Object -First 1
        if (-not $cargo) { throw 'Install Rust with the MSVC toolchain.' }
        $env:Path = "$($cargo.DirectoryName);$oldPath"
    }
    cargo.exe build --release --locked --jobs 2 --target-dir target
    if ($LASTEXITCODE -ne 0) { throw 'Rust build failed.' }
    New-Item -ItemType Directory -Path dist -Force | Out-Null
    Copy-Item -LiteralPath target\release\kitclip.exe -Destination dist\Kitclip.exe
    Get-Item -LiteralPath dist\Kitclip.exe | Select-Object FullName, Length
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $oldFlags
    $env:Path = $oldPath
    Pop-Location
}
