# Creates (or reuses) the GitHub Release for a built version and uploads the
# installer, its signature and the updater manifest.
#
# The token is read from $env:GITHUB_TOKEN, or from the credential already stored
# for github.com (the same one `git push` uses). It is never written to disk.
#
# Usage:
#   pwsh tools/publish-release.ps1 -Version 1.3.0 -Notes "本次更新说明"
#
# Requires PowerShell 7 (`-SkipCertificateCheck` is used because this machine's
# schannel build cannot perform revocation checks, which breaks plain HTTPS).

param(
    [Parameter(Mandatory = $true)][string]$Version,
    [string]$Tag = "v$Version",
    [string]$Notes = "",
    [string]$Repo = "Originium-Clearing-House/Market_Monitor",
    [string]$BundleDir = "src-tauri/target/release/bundle/nsis"
)

$ErrorActionPreference = "Stop"

$token = $env:GITHUB_TOKEN
if (-not $token) {
    $raw = "protocol=https`nhost=github.com`n`n" | git credential fill 2>$null
    $token = ($raw -split "`n" | Where-Object { $_ -like "password=*" }) -replace "^password=", ""
}
if (-not $token) {
    throw "no GitHub token: set GITHUB_TOKEN or sign in once with git push"
}

$headers = @{
    Authorization          = "Bearer $token"
    Accept                 = "application/vnd.github+json"
    "X-GitHub-Api-Version" = "2022-11-28"
}

$prefix = "BT Market Monitor_${Version}_x64-setup"
$files = @(
    (Join-Path $BundleDir "$prefix.exe"),
    (Join-Path $BundleDir "$prefix.exe.sig"),
    (Join-Path $BundleDir "latest.json")
)
foreach ($file in $files) {
    if (-not (Test-Path $file)) { throw "missing artifact: $file" }
}

# Reuse an existing release so a failed upload can be retried without a new tag.
$release = $null
try {
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/tags/$Tag" `
        -Headers $headers -SkipCertificateCheck
    Write-Host "release $Tag already exists; uploading missing assets"
} catch {
    $body = @{
        tag_name         = $Tag
        name             = "BT Market Monitor $Version"
        body             = $Notes
        draft            = $false
        prerelease       = $false
        target_commitish = "main"
    } | ConvertTo-Json
    $release = Invoke-RestMethod -Method Post -Uri "https://api.github.com/repos/$Repo/releases" `
        -Headers $headers -Body $body -ContentType "application/json" -SkipCertificateCheck
    Write-Host "created release $Tag"
}

$uploadUrl = $release.upload_url -replace "\{.*\}", ""
foreach ($file in $files) {
    $name = [System.IO.Path]::GetFileName($file)
    # GitHub replaces spaces with dots in asset names. Upload under the same
    # sanitised name the updater manifest uses, so no URL can drift from reality.
    $assetName = $name -replace " ", "."
    $existing = $release.assets | Where-Object { $_.name -eq $assetName }
    if ($existing) {
        Write-Host "  asset exists, skipping: $assetName"
        continue
    }
    $temp = Join-Path ([System.IO.Path]::GetTempPath()) $assetName
    Copy-Item -LiteralPath $file -Destination $temp -Force
    $uri = "${uploadUrl}?name=$([uri]::EscapeDataString($assetName))"
    Invoke-RestMethod -Method Post -Uri $uri -Headers $headers `
        -ContentType "application/octet-stream" -InFile $temp -SkipCertificateCheck | Out-Null
    Remove-Item -LiteralPath $temp -Force -ErrorAction SilentlyContinue
    Write-Host "  uploaded: $assetName"
}

$final = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/tags/$Tag" `
    -Headers $headers -SkipCertificateCheck
Write-Host ""
Write-Host "release: $($final.html_url)"
Write-Host "assets:"
foreach ($asset in $final.assets) {
    Write-Host "  $($asset.name)  $($asset.size) bytes"
}
