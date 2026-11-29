param(
    [Parameter(Mandatory = $true)]
    [string]$ExtensionId,
    [string]$NativeHostExePath = ""
)

$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($NativeHostExePath)) {
    $candidates = @(
        (Join-Path $PSScriptRoot "..\fluxget-native-host.exe"),
        (Join-Path $PSScriptRoot "..\target\release\fluxget-native-host.exe")
    )
    foreach ($c in $candidates) {
        if (Test-Path $c) { $NativeHostExePath = $c; break }
    }
}
if ([string]::IsNullOrWhiteSpace($NativeHostExePath) -or -not (Test-Path $NativeHostExePath)) {
    throw "Cannot find fluxget-native-host.exe. Please pass -NativeHostExePath <full path>."
}

$ResolvedExe = (Resolve-Path $NativeHostExePath).Path
$ManifestDir = "$env:LOCALAPPDATA\FluxGet"
New-Item -ItemType Directory -Force -Path $ManifestDir | Out-Null

$ManifestPath = Join-Path $ManifestDir "com.fluxget.bridge.json"
$ManifestObj = @{
    name = "com.fluxget.bridge"
    description = "FluxGet Native Messaging Bridge for Chrome and Microsoft Edge"
    path = $ResolvedExe
    type = "stdio"
    allowed_origins = @(
        "chrome-extension://$ExtensionId/"
    )
}

# Write UTF-8 WITHOUT BOM (Chrome/Edge reject a BOM-prefixed manifest)
$Json = $ManifestObj | ConvertTo-Json -Depth 4
[System.IO.File]::WriteAllText($ManifestPath, $Json, (New-Object System.Text.UTF8Encoding($false)))

$RegPaths = @(
    "HKCU:\Software\Google\Chrome\NativeMessagingHosts\com.fluxget.bridge",
    "HKCU:\Software\Microsoft\Edge\NativeMessagingHosts\com.fluxget.bridge"
)

foreach ($Reg in $RegPaths) {
    New-Item -Path $Reg -Force | Out-Null
    Set-ItemProperty -Path $Reg -Name "(Default)" -Value $ManifestPath
}

Write-Host "OK: FluxGet Native Messaging Host registered for Chrome and Edge (no admin required)."
Write-Host "Manifest: $ManifestPath"
Write-Host "Host exe: $ResolvedExe"
