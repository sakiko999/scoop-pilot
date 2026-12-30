# x64 portable archive and SHA-256 from the pinned Scoop Extras manifest.
# https://github.com/ScoopInstaller/Extras/blob/c9849b1d2d9e2f4ef8ad956615e5df51e74b874f/bucket/misterdownloadmanager.json
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'Requires a disposable Windows runner'
}
$asset = 'MisterDownloadManager-0.6.1-portable'
$hash = '75773fb74ca20b32b4a9e93ba78b358c8af4c5744f09605d946db48a1f991d75'
$archive = Join-Path $env:RUNNER_TEMP 'mdm.zip'
$folder = Join-Path $env:RUNNER_TEMP 'pilot-downloader'
$url = "https://github.com/anefzaoui/misterdownloadmanager/releases/download/v0.6.1/${asset}.zip"
Invoke-WebRequest -Uri $url -OutFile $archive -MaximumRetryCount 2 -RetryIntervalSec 4
if ((Get-FileHash -Algorithm SHA256 -LiteralPath $archive).Hash -ne $hash) {
    throw 'Unexpected MDM archive checksum'
}
Expand-Archive -LiteralPath $archive -DestinationPath $folder
$cli = Join-Path $folder $asset 'misterdownloadmanager-cli.exe'
if (-not (Test-Path -LiteralPath $cli -PathType Leaf)) { throw 'MDM CLI is missing' }
"PILOT_MDM=$cli" | Out-File -FilePath $env:GITHUB_ENV -Encoding utf8 -Append
