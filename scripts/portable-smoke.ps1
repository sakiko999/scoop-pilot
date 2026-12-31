# Launch the actual shipped binary away from the checkout and its asset files.
$ErrorActionPreference = 'Stop'
$archive = Resolve-Path -LiteralPath 'artifacts/scoop-pilot-x64.zip'
$stage = [IO.Directory]::CreateTempSubdirectory('Scoop Pilot 试用-')
$child = $null
try {
    Expand-Archive -LiteralPath $archive -DestinationPath $stage.FullName
    $exe = Join-Path $stage.FullName 'scoop-pilot.exe'
    # A successful launch on a development machine can hide missing redistributables.
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    $dumpbin = & $vswhere -products '*' -latest -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 `
        -find 'VC\Tools\MSVC\**\bin\Hostx64\x64\dumpbin.exe' | Select-Object -First 1
    if (-not $dumpbin) { throw 'Could not locate the MSVC import inspector' }
    $imports = & $dumpbin /nologo /dependents $exe
    if ($LASTEXITCODE -ne 0 -or -not ($imports -match '^\s*kernel32\.dll\s*$')) {
        throw 'Could not inspect the portable executable'
    }
    $external = $imports -match '^\s*(?:(?:vcruntime|msvcp)\d+\w*|webview2loader)\.dll\s*$'
    if ($external) { throw "Unexpected portable dependencies: $($external -join ', ')" }
    Write-Host 'Verified that the portable executable imports no VC++ runtime or WebView2 DLL.'

    $child = Start-Process -FilePath $exe -WorkingDirectory $stage.FullName -ArgumentList '--demo' -PassThru
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        Start-Sleep -Milliseconds 250
        $child.Refresh()
        if ($child.HasExited) {
            throw "Portable application exited at startup, code $($child.ExitCode)"
        }
        if ($clock.Elapsed.TotalSeconds -gt 45) {
            throw 'Timed out waiting for the GPUI window'
        }
    } until ($child.MainWindowHandle -ne [IntPtr]::Zero -and $child.MainWindowTitle -eq 'Scoop Pilot')
    Start-Sleep -Seconds 2
    $child.Refresh()
    if ($child.HasExited -or -not $child.Responding) {
        throw 'The GPUI window did not respond'
    }
    if (-not $child.CloseMainWindow() -or -not $child.WaitForExit(20000) -or $child.ExitCode -ne 0) {
        throw 'Portable application did not close cleanly'
    }
    Write-Host 'Verified packaged Scoop Pilot startup, responsive native window and clean exit.'
} finally {
    if ($child) {
        if (-not $child.HasExited) {
            $child.Kill()
            $child.WaitForExit()
        }
        $child.Dispose()
    }
    Remove-Item -LiteralPath $stage.FullName -Recurse -Force
}
