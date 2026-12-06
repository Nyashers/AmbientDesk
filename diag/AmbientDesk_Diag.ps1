param(
    [string]$ExePath = '',
    [int]$StageSeconds = 5,
    [int]$TimeoutSeconds = 65
)

$ErrorActionPreference = 'Continue'
$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path

function Find-AmbientDeskExe {
    param([string]$Explicit)
    if ($Explicit -and (Test-Path $Explicit)) { return (Resolve-Path $Explicit).Path }
    $candidates = @(
        (Join-Path $scriptDir 'AmbientDesk.exe'),
        (Join-Path $scriptDir '..\dist\AmbientDesk_0.5.1_Beta_Ru\AmbientDesk.exe'),
        (Join-Path $scriptDir '..\dist\AmbientDesk_0.5_Beta_Ru\AmbientDesk.exe'),
        (Join-Path $scriptDir '..\target\release\AmbientDesk.exe')
    )
    foreach ($c in $candidates) {
        if (Test-Path $c) { return (Resolve-Path $c).Path }
    }
    return $null
}

$exe = Find-AmbientDeskExe -Explicit $ExePath
$reportPath = Join-Path $scriptDir 'AmbientDesk_Diag_Report.txt'
$lines = New-Object System.Collections.Generic.List[string]
function Add-Line([string]$s = '') {
    $lines.Add($s)
    Write-Host $s
}

$startWall = Get-Date
Add-Line '============================================================'
Add-Line ('AmbientDesk Diagnostic Report - ' + $startWall.ToString('yyyy-MM-dd HH:mm:ss'))
Add-Line '============================================================'

# 1. OS & Hardware info
$os = Get-CimInstance Win32_OperatingSystem -ErrorAction SilentlyContinue
$cv = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion' -ErrorAction SilentlyContinue
$buildNum = 0
if ($os -and $os.BuildNumber) { [void][int]::TryParse([string]$os.BuildNumber, [ref]$buildNum) }
$dispVer = if ($cv.DisplayVersion) { $cv.DisplayVersion } elseif ($cv.ReleaseId) { $cv.ReleaseId } else { '?' }

Add-Line ''
Add-Line '[1. SYSTEM & HARDWARE]'
Add-Line ("OS       : " + ($os.Caption) + " (" + $dispVer + ", Build " + $buildNum + ", " + $os.OSArchitecture + ")")
if ($buildNum -gt 0 -and $buildNum -lt 19041) {
    Add-Line 'OS_WARN  : Windows 10 build < 19041 (2004) - WDA_EXCLUDEFROMCAPTURE недоступен, стекло уйдет в безопасный режим!'
}
$cpus = Get-CimInstance Win32_Processor -ErrorAction SilentlyContinue
foreach ($c in $cpus) {
    Add-Line ("CPU      : " + $c.Name.Trim() + " (" + $c.NumberOfCores + "C/" + $c.NumberOfLogicalProcessors + "T, Max " + $c.MaxClockSpeed + " MHz)")
}
if ($os) {
    $totGb = [math]::Round($os.TotalVisibleMemorySize / 1MB, 2)
    $freeGb = [math]::Round($os.FreePhysicalMemory / 1MB, 2)
    Add-Line ("RAM      : Total " + $totGb + " GB, Free " + $freeGb + " GB")
}
$gpus = Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue
foreach ($g in $gpus) {
    $vramMb = if ($g.AdapterRAM) { [math]::Round($g.AdapterRAM / 1MB, 0) } else { 0 }
    Add-Line ("GPU      : " + $g.Name + " | Driver=" + $g.DriverVersion + " | Mode=" + $g.VideoModeDescription + " | Status=" + $g.Status + " | ReportedVRAM=" + $vramMb + " MB")
}

if (-not $exe) {
    Add-Line ''
    Add-Line 'ERROR: AmbientDesk.exe не найден! Положите AmbientDesk_Diag.bat и AmbientDesk_Diag.ps1 рядом с AmbientDesk.exe.'
    [System.IO.File]::WriteAllLines($reportPath, $lines, [System.Text.UTF8Encoding]::new($false))
    exit 2
}

$exeInfo = Get-Item $exe
Add-Line ("Binary   : " + $exe + " (" + [math]::Round($exeInfo.Length / 1MB, 2) + " MB)")

function Parse-KeyValues([string]$path) {
    $map = @{}
    if (Test-Path $path) {
        foreach ($ln in (Get-Content $path -ErrorAction SilentlyContinue)) {
            $idx = $ln.IndexOf('=')
            if ($idx -gt 0) {
                $k = $ln.Substring(0, $idx).Trim()
                $v = $ln.Substring($idx + 1).Trim()
                $map[$k] = $v
            }
        }
    }
    return $map
}

function Run-DiagStage {
    param(
        [string]$Label,
        [string[]]$ExtraArgs,
        [int]$Sec,
        [int]$MaxWaitSec
    )
    $tmp = Join-Path $env:TEMP ("ambientdesk_diag_" + $Label + "_" + $PID)
    if (Test-Path $tmp) { Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue }
    New-Item -ItemType Directory -Path $tmp -Force | Out-Null
    $logFile = Join-Path $tmp 'verify.log'

    $args = @('--verify-seconds', [string]$Sec) + $ExtraArgs + @('--verify-log', $logFile)

    Add-Line ''
    Add-Line ("[2. STAGE: $Label ($($ExtraArgs -join ' '), ${Sec}s, timeout=${MaxWaitSec}s)]")
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $exe
    $psi.Arguments = ($args | ForEach-Object { if ($_ -match '\s') { '"' + $_ + '"' } else { $_ } }) -join ' '
    $psi.UseShellExecute = $false
    $psi.RedirectStandardError = $true
    $psi.RedirectStandardOutput = $true
    $psi.CreateNoWindow = $true

    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo = $psi

    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    [void]$proc.Start()
    $errTask = $proc.StandardError.ReadToEndAsync()
    $outTask = $proc.StandardOutput.ReadToEndAsync()
    $exited = $proc.WaitForExit($MaxWaitSec * 1000)
    $sw.Stop()
    $wallSec = [math]::Round($sw.Elapsed.TotalSeconds, 2)

    $hung = $false
    $exitCode = -1
    if (-not $exited) {
        $hung = $true
        try { $proc.Kill() } catch {}
        Add-Line ("RESULT   : HANG_TIMEOUT (> " + $MaxWaitSec + "s) - процесс принудительно завершен!")
    } else {
        $exitCode = $proc.ExitCode
        Add-Line ("RESULT   : ExitCode=" + $exitCode + ", WallTime=" + $wallSec + "s")
    }
    $errText = try { if ($errTask.Wait(1000)) { $errTask.Result } else { '' } } catch { '' }
    try { [void]$outTask.Wait(500) } catch {}
    $proc.Dispose()

    $kv = Parse-KeyValues -path $logFile
    $fps = 0.0
    if ($kv.Count -gt 0) {
        $ovF = 0.0; $el = 0.0
        $ns = [System.Globalization.NumberStyles]::Float
        $ic = [System.Globalization.CultureInfo]::InvariantCulture
        [void][double]::TryParse($kv['frames_overlay'], $ns, $ic, [ref]$ovF)
        [void][double]::TryParse($kv['elapsed_sec'], $ns, $ic, [ref]$el)
        if ($el -gt 0.05) { $fps = [math]::Round($ovF / $el, 1) }
        Add-Line ("Status   : " + $kv['status'] + " | AvgFPS=" + $fps + " (frames_ov=" + $kv['frames_overlay'] + ", frames_ui=" + $kv['frames_ui'] + ", elapsed=" + $kv['elapsed_sec'] + "s)")
        Add-Line ("Display  : " + $kv['overlay_size'] + " | Present=" + $kv['ov_present_mode'] + " | Format=" + $kv['overlay_format'] + "/" + $kv['overlay_alpha_mode'])
        Add-Line ("Capture  : status=" + $kv['desktop_cap_status'] + " | valid=" + $kv['desktop_cap_valid'] + " | wda_excluded=" + $kv['wda_excluded'])
        Add-Line ("Timings  : cpu_sim=" + $kv['cpu_sim_ms'] + "ms | cpu_cap=" + $kv['cpu_capture_ms'] + "ms | submit=" + $kv['cpu_render_submit_ms'] + "ms")
    } else {
        Add-Line 'VerifyLog: (файл verify.log не был записан - приложение упало или зависло до завершения теста)'
    }

    if ($errText) {
        $errLines = @(($errText -split "`r?`n") | Where-Object { $_ -match '^\[verify\]|panic|error|ERROR|thread ' })
        if ($errLines.Count -gt 0) {
            Add-Line 'Trace    :'
            foreach ($elLine in ($errLines | Select-Object -First 30)) {
                Add-Line ('  ' + $elLine)
            }
        }
    }

    Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
    return [pscustomobject]@{
        Label = $Label
        Hung = $hung
        ExitCode = $exitCode
        Status = $kv['status']
        Fps = $fps
        WallSec = $wallSec
        CapStatus = $kv['desktop_cap_status']
        PresentMode = $kv['ov_present_mode']
        Wda = $kv['wda_excluded']
    }
}

$rClean = Run-DiagStage -Label 'CleanStart' -ExtraArgs @('--verify-clean-start') -Sec 3 -MaxWaitSec $TimeoutSeconds
$rWeak  = Run-DiagStage -Label 'WeakPC'     -ExtraArgs @('--verify-low-end') -Sec $StageSeconds -MaxWaitSec $TimeoutSeconds
$rBal   = Run-DiagStage -Label 'Balanced'   -ExtraArgs @('--verify-quality', 'balanced', '--verify-snow', '1500') -Sec $StageSeconds -MaxWaitSec $TimeoutSeconds

# 3. Check crash.log (both portable and APPDATA)
Add-Line ''
Add-Line '[3. CRASH.LOG CHECK]'
$exeDir = Split-Path -Parent $exe
$crashCandidates = @(
    (Join-Path $exeDir 'AmbientDesk_Data\crash.log'),
    (Join-Path $env:APPDATA 'AmbientDesk\crash.log')
)
$foundCrash = $false
foreach ($cp in $crashCandidates) {
    if (Test-Path $cp) {
        $fi = Get-Item $cp
        if ($fi.LastWriteTime -ge $startWall.AddMinutes(-10)) {
            $foundCrash = $true
            Add-Line ("FOUND recent crash.log: " + $cp)
            foreach ($cl in (Get-Content $cp -Tail 25 -ErrorAction SilentlyContinue)) {
                Add-Line ('  ' + $cl)
            }
        }
    }
}
if (-not $foundCrash) {
    Add-Line 'No recent crash.log entries.'
}

# 4. Check Windows Event Log for GPU TDR / DWM / App crashes during this run
Add-Line ''
Add-Line '[4. WINDOWS EVENT LOG (GPU TDR / DRIVER / CRASH DURING TEST)]'
$evSince = $startWall.AddSeconds(-5)
$sysEvents = @(Get-WinEvent -FilterHashtable @{LogName='System'; StartTime=$evSince} -ErrorAction SilentlyContinue |
    Where-Object { $_.ProviderName -match 'Display|nvlddmkm|igdkmd|igfx|amdkmd|amduw|dxgkrnl' -or ($_.Level -le 2) })
$appEvents = @(Get-WinEvent -FilterHashtable @{LogName='Application'; StartTime=$evSince} -ErrorAction SilentlyContinue |
    Where-Object { $_.Message -match 'AmbientDesk|dwm\.exe' -and $_.Level -le 3 })

if ($sysEvents.Count -eq 0 -and $appEvents.Count -eq 0) {
    Add-Line 'No GPU TDR, driver resets, or app crash events recorded.'
} else {
    foreach ($e in ($sysEvents | Select-Object -First 10)) {
        $props = ($e.Properties | ForEach-Object { $_.Value }) -join ' | '
        Add-Line ("SYS [" + $e.TimeCreated.ToString('HH:mm:ss') + "] " + $e.ProviderName + " ID=" + $e.Id + " : " + ($e.Message -replace "`r?`n", ' ') + $(if ($props) { " [$props]" } else { '' }))
    }
    foreach ($e in ($appEvents | Select-Object -First 10)) {
        Add-Line ("APP [" + $e.TimeCreated.ToString('HH:mm:ss') + "] " + $e.ProviderName + " ID=" + $e.Id + " : " + ($e.Message -replace "`r?`n", ' '))
    }
}

# 5. Summary Verdict
Add-Line ''
Add-Line '[5. SUMMARY VERDICT]'
if ($rClean.Hung -or $rWeak.Hung -or $rBal.Hung) {
    Add-Line 'VERDICT: ЗАВИСАНИЕ (HANG) - посмотрите блок Trace выше, на каком шаге [verify] остановился запуск.'
} elseif ($sysEvents.Count -gt 0) {
    Add-Line 'VERDICT: СБОЙ ВИДЕОДРАЙВЕРА (TDR) - обновите драйвер GPU или пришлите этот отчет.'
} elseif ($rClean.ExitCode -ne 0 -or $rClean.Status -ne 'OK' -or $rWeak.ExitCode -ne 0 -or $rWeak.Status -ne 'OK') {
    Add-Line 'VERDICT: ОШИБКА ЗАПУСКА - смотрите ExitCode, Trace и crash.log выше.'
} else {
    Add-Line ("VERDICT: ЗАПУСТИЛОСЬ УСПЕШНО! CleanStart=" + $rClean.WallSec + "s, WeakPC=" + $rWeak.Fps + " FPS, Balanced=" + $rBal.Fps + " FPS, Capture=" + $rBal.CapStatus + ", Present=" + $rWeak.PresentMode)
    if ($rBal.Fps -lt 25) {
        Add-Line 'ADVICE : Для этого ноута используйте режим "Слабый ПК" (30 FPS, эконом 1/4, 450 снежинок, без захвата экрана и стекла).'
    } elseif ($rBal.Fps -lt 45) {
        Add-Line 'ADVICE : Рекомендуемый режим для этого ноута - "Слабый ПК" или "Эконом 1/4" (30-60 FPS).'
    } else {
        Add-Line 'ADVICE : Ноут уверенно тянет "Баланс" в полном комфорте!'
    }
}
Add-Line ''
Add-Line ("Report saved to: " + $reportPath)

[System.IO.File]::WriteAllLines($reportPath, $lines, [System.Text.UTF8Encoding]::new($false))
