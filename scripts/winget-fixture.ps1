# Register App Installer only on a fresh GitHub-hosted test machine.
# https://learn.microsoft.com/windows/package-manager/winget/
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'Requires a disposable Windows runner'
}
$aliases = Join-Path $env:LOCALAPPDATA 'Microsoft\WindowsApps'
$env:PATH = "$aliases;$env:PATH"
function Test-WinGetClient {
    if (-not (Get-Command winget.exe -ErrorAction SilentlyContinue)) { return $false }
    try {
        $version = winget.exe --version
        if ($LASTEXITCODE -eq 0 -and $version -match '^v\d+\.') {
            Write-Host "WinGet $version"
            return $true
        }
    } catch { Write-Host $_.Exception.Message }
    return $false
}
if (-not (Test-WinGetClient)) {
    try {
        Add-AppxPackage -RegisterByFamilyName -MainPackage Microsoft.DesktopAppInstaller_8wekyb3d8bbwe
    } catch { Write-Host 'No preinstalled App Installer registration.' }
}
if (-not (Test-WinGetClient)) {
    Install-Module -Name Microsoft.WinGet.Client -Scope CurrentUser -Repository PSGallery -Force
    Repair-WinGetPackageManager -Force -Latest
}
if (-not (Test-WinGetClient)) { throw 'WinGet App Installer is unavailable' }
$aliases | Out-File -FilePath $env:GITHUB_PATH -Encoding utf8 -Append
winget.exe source list --name winget
if ($LASTEXITCODE -ne 0) { throw 'Missing WinGet community source' }
