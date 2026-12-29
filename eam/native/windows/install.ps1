# User-scoped, demand-only installation. No stored password, login trigger or service.
$ErrorActionPreference = 'Stop'
$base = Join-Path $env:LOCALAPPDATA 'EAM\Host'
$task = 'EAM-Host-' + [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$marker = Join-Path $base 'current.txt'
$exe = Join-Path $PSScriptRoot 'eam-runtime.exe'
if (!(Test-Path -LiteralPath $exe)) { throw 'Missing eam-runtime.exe' }
if (!(Test-Path -LiteralPath $base)) { New-Item -ItemType Directory -Path $base -Force | Out-Null }
$lock = [IO.File]::Open((Join-Path $base 'install.lock'),'OpenOrCreate','ReadWrite','None')
try {
    $old = Get-ScheduledTask -TaskName $task -ErrorAction SilentlyContinue
    if ($old -and !(Test-Path -LiteralPath $marker)) { throw "Unmanaged scheduled task: $task" }
    $previous = $null
    if (Test-Path -LiteralPath $marker) {
        $previous = [IO.File]::ReadAllText($marker)
        if ($previous -notmatch '^[a-f0-9]{64}$') { throw 'Invalid release identifier' }
        $prior = Join-Path $base "$previous\eam-runtime.exe"
        if ($old -and ($old.Actions.Count -ne 1 -or $old.Actions[0].Execute -ne $prior -or $old.Actions[0].Arguments -ne 'serve')) { throw 'Unmanaged task action' }
        & $prior shutdown
        if ($LASTEXITCODE -notin 0,45) { throw 'Stop active EAM sessions before updating' }
        if ($old) {
            for ($i=0; $i -lt 60 -and (Get-ScheduledTask -TaskName $task).State -eq 'Running'; $i++) {
                Start-Sleep -Milliseconds 100
            }
            if ((Get-ScheduledTask -TaskName $task).State -eq 'Running') { throw 'Previous task still running' }
        }
    }
    $release = (Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash
    $dest = Join-Path $base $release
    if (!(Test-Path -LiteralPath $dest)) {
        New-Item -ItemType Directory -Path $dest | Out-Null
        Copy-Item -LiteralPath $exe -Destination $dest
    }
    $binary = Join-Path $dest 'eam-runtime.exe'
    if ((Get-FileHash -LiteralPath $binary).Hash -ne $release) { throw 'Invalid installed executable' }
    $principal = New-ScheduledTaskPrincipal -UserId ([Security.Principal.WindowsIdentity]::GetCurrent().Name) -LogonType Interactive -RunLevel Limited
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew
    function Start-EamRelease([string]$id) {
        $path = Join-Path $base "$id\eam-runtime.exe"
        $action = New-ScheduledTaskAction -Execute $path -Argument 'serve' -WorkingDirectory $base
        Register-ScheduledTask -TaskName $task -Action $action -Settings $settings -Principal $principal -Force | Out-Null
        Start-ScheduledTask -TaskName $task
        for ($i=0; $i -lt 8; $i++) {
            & $path ready | Out-Null
            if ($LASTEXITCODE -eq 0) { return }
            Start-Sleep -Milliseconds 300
        }
        throw 'Daemon unavailable. Sign in to the Windows desktop with the SSH account and check Task Scheduler.'
    }
    $next = Join-Path $base 'current.next'
    [IO.File]::WriteAllText($next,$release)
    try {
        Start-EamRelease $release
        if ($previous) { [IO.File]::Replace($next,$marker,(Join-Path $base 'current.bak')) }
        else { [IO.File]::Move($next,$marker) }
    } catch {
        $failed = Get-ScheduledTask -TaskName $task -ErrorAction SilentlyContinue
        if ($failed -and $failed.Actions[0].Execute -eq $binary -and $failed.State -eq 'Running') {
            Stop-ScheduledTask -TaskName $task
        }
        if ($previous) { Start-EamRelease $previous }
        elseif (Get-ScheduledTask -TaskName $task -ErrorAction SilentlyContinue) {
            Unregister-ScheduledTask -TaskName $task -Confirm:$false
        }
        throw
    }
} finally { $lock.Dispose() }
