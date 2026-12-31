# App-specific CDP on disposable hosted CI runners. Elevated WebView2 >=150
# ignores environment overrides. This policy is never shipped with the app.
# https://github.com/MicrosoftEdge/WebView2Feedback/issues/5645
param([Parameter(Mandatory)][string]$Executable)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    (Split-Path -Leaf $Executable) -ne 'scoop-pilot.exe') {
    throw 'Requires the Scoop Pilot binary on a temporary GitHub-hosted runner'
}
$policy = 'HKLM:\SOFTWARE\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments'
$app = 'scoop-pilot.exe'
if (-not (Test-Path -LiteralPath $policy)) {
    New-Item -Path $policy -Force | Out-Null
}
if ($null -ne (Get-Item -LiteralPath $policy).GetValue($app)) {
    throw 'An app-specific browser policy already exists'
}
$listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
$listener.Start()
$port = $listener.LocalEndpoint.Port
$listener.Stop()
$env:PILOT_TEST_PORT = "$port"
$flags = "--remote-debugging-port=$port --remote-debugging-address=127.0.0.1"
New-ItemProperty -LiteralPath $policy -Name $app -Value $flags -PropertyType String | Out-Null
try {
    node scripts/global-smoke.mjs --desktop $Executable
    if ($LASTEXITCODE -ne 0) { throw 'Windows desktop smoke test failed' }
} finally {
    Remove-ItemProperty -LiteralPath $policy -Name $app
    Remove-Item Env:\PILOT_TEST_PORT
}
