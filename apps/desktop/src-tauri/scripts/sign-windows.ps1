<#
.SYNOPSIS
  Signs one file with the Uranium Remote self-signed certificate.
  Tauri calls this for the app .exe, the uninstaller and the installer during
  `npm run tauri build` (bundle.windows.signCommand in tauri.conf.json).

  If the certificate is not on this PC, the file is left unsigned and the build
  continues, so other developers can still build.
#>
param([Parameter(Mandatory = $true)][string]$Path)
$ErrorActionPreference = 'Stop'
$subject = 'CN=Engr. Arward Daren Nebrea, O=Uranium Remote'

$cert = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert |
  Where-Object { $_.Subject -eq $subject -and $_.NotAfter -gt (Get-Date) -and $_.HasPrivateKey } |
  Sort-Object NotAfter -Descending | Select-Object -First 1
if (-not $cert) {
  Write-Warning "No Uranium Remote signing certificate on this PC; leaving $Path unsigned. Run scripts\new-signing-cert.ps1 once to create it."
  exit 0
}

# A timestamp keeps the signature valid after the certificate expires.
$timestampServers = @('http://timestamp.digicert.com', 'http://timestamp.sectigo.com')
foreach ($ts in $timestampServers) {
  try {
    $sig = Set-AuthenticodeSignature -FilePath $Path -Certificate $cert -HashAlgorithm SHA256 -TimestampServer $ts
    if ($sig.SignerCertificate) { Write-Host "Signed $Path (timestamp: $ts)"; exit 0 }
  } catch { Write-Warning "Timestamp server $ts failed: $($_.Exception.Message)" }
}
$sig = Set-AuthenticodeSignature -FilePath $Path -Certificate $cert -HashAlgorithm SHA256
if (-not $sig.SignerCertificate) { Write-Error "Signing $Path failed: $($sig.StatusMessage)"; exit 1 }
Write-Warning "Signed $Path without a timestamp (no timestamp server reachable)."
exit 0
