# Launch the actual shipped binary away from the checkout and its asset files.
$ErrorActionPreference = 'Stop'
$archive = Resolve-Path -LiteralPath 'artifacts/scoop-pilot-x64.zip'
$stage = [IO.Directory]::CreateTempSubdirectory('Scoop Pilot 试用-')
$child = $null
try {
    Expand-Archive -LiteralPath $archive -DestinationPath $stage.FullName
    $exe = Join-Path $stage.FullName 'scoop-pilot.exe'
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
