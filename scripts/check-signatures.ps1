# Checks that every .exe and .dll among the given files and folders has a valid, timestamped
# Authenticode signature, lists each with its signer, and exits 1 if any falls short.
#
#   .\scripts\check-signatures.ps1 <file or folder> [<file or folder> ...]
#
# The timestamp matters: Artifact Signing certificates are valid for only three days, and a
# signature without a timestamp stops verifying once its certificate expires.
param(
    [Parameter(Mandatory, ValueFromRemainingArguments)]
    [string[]] $Path
)

$files = foreach ($p in $Path) {
    $item = Get-Item -LiteralPath $p -ErrorAction Stop
    if ($item.PSIsContainer) {
        Get-ChildItem -LiteralPath $item.FullName -Recurse -File | Where-Object { $_.Extension -in '.exe', '.dll' }
    } else {
        $item
    }
}
if (-not $files) {
    Write-Host "No .exe or .dll files in: $($Path -join ', ')"
    exit 1
}

$failed = 0
foreach ($file in $files) {
    $signature = Get-AuthenticodeSignature -LiteralPath $file.FullName
    $result = if ($signature.Status -ne 'Valid') { [string]$signature.Status }
        elseif (-not $signature.TimeStamperCertificate) { 'NotTimestamped' }
        else { 'OK' }
    if ($result -ne 'OK') { $failed++ }
    $signer = if ($signature.SignerCertificate) { $signature.SignerCertificate.GetNameInfo('SimpleName', $false) } else { '-' }
    Write-Host ('{0,-16} {1,-30} {2}' -f $result, $signer, $file.FullName)
}

if ($failed) {
    Write-Host "$failed of $(@($files).Count) files lack a valid, timestamped signature."
    exit 1
}
Write-Host "All $(@($files).Count) files have valid, timestamped signatures."
