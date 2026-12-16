<#
.SYNOPSIS
  Creates the free, self-signed code-signing certificate for Uranium Remote
  ("Engr. Arward Daren Nebrea"). Run once on the PC that builds releases.

.DESCRIPTION
  - The private key is created in the current user's certificate store and is
    marked non-exportable, so it cannot be copied off this PC. It is never
    written to disk as a file and never committed to Git.
  - The public certificate is exported to Uranium-Remote-Publisher.cer so a
    customer can choose to trust your signature (see docs/SETUP.md).
  - A self-signed signature shows your name in the file's Digital Signatures
    tab, but Windows still treats it as an unknown publisher on PCs that have
    not imported the .cer file, so SmartScreen can still warn.

.PARAMETER TrustOnThisPC
  Also trust the certificate on this PC (Trusted Root + Trusted Publishers for
  the current user). Windows shows a security prompt you must accept.
#>
[CmdletBinding()]
param(
  [switch]$TrustOnThisPC,
  [string]$OutDir
)
$ErrorActionPreference = 'Stop'
# $PSScriptRoot is empty inside param() defaults on Windows PowerShell 5.1, so resolve it here.
if (-not $OutDir) {
  $scriptDir = if ($PSScriptRoot) { $PSScriptRoot } else { Split-Path -Parent $MyInvocation.MyCommand.Path }
  $OutDir = Join-Path $scriptDir '..\..\..\..\signing'
}
$subject = 'CN=Engr. Arward Daren Nebrea, O=Uranium Remote'

$existing = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert |
  Where-Object { $_.Subject -eq $subject -and $_.NotAfter -gt (Get-Date) }
if ($existing) {
  $cert = $existing | Sort-Object NotAfter -Descending | Select-Object -First 1
  Write-Host "A signing certificate already exists: $($cert.Thumbprint) (valid until $($cert.NotAfter))"
} else {
  $cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject $subject `
    -FriendlyName 'Uranium Remote code signing (Engr. Arward Daren Nebrea)' `
    -KeyAlgorithm RSA -KeyLength 3072 -HashAlgorithm SHA256 `
    -KeyExportPolicy NonExportable -NotAfter (Get-Date).AddYears(5) `
    -CertStoreLocation Cert:\CurrentUser\My
  Write-Host "Created signing certificate $($cert.Thumbprint) (valid until $($cert.NotAfter))"
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$cerPath = Join-Path (Resolve-Path $OutDir) 'Uranium-Remote-Publisher.cer'
Export-Certificate -Cert $cert -FilePath $cerPath -Type CERT | Out-Null
Write-Host "Public certificate (safe to share): $cerPath"

if ($TrustOnThisPC) {
  Import-Certificate -FilePath $cerPath -CertStoreLocation Cert:\CurrentUser\Root | Out-Null
  Import-Certificate -FilePath $cerPath -CertStoreLocation Cert:\CurrentUser\TrustedPublisher | Out-Null
  Write-Host 'Trusted on this PC for the current user.'
}
