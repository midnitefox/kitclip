# Package the public Windows executable for Kitclip's in-app updater.
# Signing is local. Only the public RSA blob belongs in the repository.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$OutputDirectory,
    [string]$CertificateName = 'Kitclip Windows Update'
)
$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
$source = Get-Item -LiteralPath (Join-Path $project 'dist\Kitclip.exe')
$dest = (Get-Item -LiteralPath $OutputDirectory).FullName
$payload = Join-Path $dest 'Kitclip-Windows-x64.update'
$version = (Select-String -LiteralPath (Join-Path $project 'Cargo.toml') -Pattern '^version = "(\d+\.\d+\.\d+)"$').Matches[0].Groups[1].Value
$info = $source.VersionInfo
if (!$version -or "$($info.FileMajorPart).$($info.FileMinorPart).$($info.FileBuildPart)" -ne $version -or $info.ProductName -ne 'Kitclip') {
    throw 'Unexpected Kitclip version or executable'
}
if ((Test-Path -LiteralPath $payload) -or (Test-Path -LiteralPath "$payload.sig")) { throw 'Update already exists' }
$cert = @(Get-ChildItem Cert:\CurrentUser\My | Where-Object FriendlyName -eq $CertificateName)
if ($cert.Count -ne 1 -or !$cert[0].HasPrivateKey) { throw 'Expected one Kitclip update certificate' }

function Get-KitclipPublicBlob([Security.Cryptography.RSA]$Public) {
    $parts = $Public.ExportParameters($false)
    $stream = [IO.MemoryStream]::new()
    $writer = [IO.BinaryWriter]::new($stream)
    try {
        foreach ($value in 0x31415352, $Public.KeySize, $parts.Exponent.Length, $parts.Modulus.Length, 0, 0) {
            $writer.Write([int]$value)
        }
        $writer.Write($parts.Exponent)
        $writer.Write($parts.Modulus)
        return ,$stream.ToArray()
    } finally { $writer.Dispose() }
}

$public = [Security.Cryptography.X509Certificates.RSACertificateExtensions]::GetRSAPublicKey($cert[0])
try {
    $pin = [IO.File]::ReadAllBytes((Join-Path $project 'src\updater\kitclip-rsa.pub'))
    if ([Convert]::ToBase64String($pin) -cne [Convert]::ToBase64String((Get-KitclipPublicBlob $public))) {
        throw 'Wrong signing identity'
    }
    Copy-Item -LiteralPath $source.FullName -Destination $payload
    $hash = (Get-FileHash -LiteralPath $payload -Algorithm SHA256).Hash.ToLowerInvariant()
    $message = [Text.Encoding]::UTF8.GetBytes("Kitclip Windows x64`nv$version`n$hash`n")
    $algo = [Security.Cryptography.HashAlgorithmName]::SHA256
    $pad = [Security.Cryptography.RSASignaturePadding]::Pkcs1
    $signer = [Security.Cryptography.X509Certificates.RSACertificateExtensions]::GetRSAPrivateKey($cert[0])
    try { $sig = $signer.SignData($message, $algo, $pad) } finally { $signer.Dispose() }
    if (!$public.VerifyData($message, $sig, $algo, $pad)) { throw 'Signature did not verify' }
    [IO.File]::WriteAllBytes("$payload.sig", $sig)
    Write-Host "Verified Kitclip v$version Windows update"
} finally { $public.Dispose() }
