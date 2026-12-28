# Mede CPU, memória, GPU e quadros por segundo do release, sempre com a mesma
# configuração: um buddy de cada tipo, que não sai da tela, e sorteio fixo.
# As janelas abertas e os outros programas influenciam. Para comparar versões,
# passe os dois .exe: eles rodam alternados, e o que vale é a mediana.
#   pwsh scripts/measure.ps1 [-Seconds 30] [-Runs 1] [-MaxFps 30]
#   pwsh -Command "scripts/measure.ps1 -Exe antes.exe, depois.exe -Seconds 10 -Runs 3"
param(
    [int]$Seconds = 30,
    [int]$Runs = 1,
    [int]$MaxFps = 30,
    [string[]]$Exe
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
if (-not $Exe) { $Exe = Join-Path $root 'target\release\desktop-buddy.exe' }
foreach ($path in $Exe) {
    if (-not (Test-Path $path)) { throw "não encontrei $path; rode antes: cargo build --release" }
}
if (Get-Process desktop-buddy -ErrorAction SilentlyContinue) { throw 'feche o Desktop Buddy antes de medir' }

# Pasta temporária com o exe ao lado da configuração fixa: a do usuário não muda.
$stage = Join-Path ([IO.Path]::GetTempPath()) "desktop-buddy-bench-$PID"
New-Item -ItemType Directory $stage | Out-Null
$process = $null

# Tempo de CPU pelos ciclos do processo: o TotalProcessorTime anda em fatias de
# 15 ms e erra muito num app que acorda por menos de 1 ms de cada vez.
Add-Type -Namespace Bench -Name Native -MemberDefinition @'
[DllImport("kernel32.dll")] public static extern bool QueryProcessCycleTime(IntPtr process, out ulong cycles);
'@
$hz = 1e6 * (Get-CimInstance Win32_Processor | Select-Object -First 1).MaxClockSpeed
function Get-CpuSeconds($process) {
    $cycles = [uint64]0
    if (-not [Bench.Native]::QueryProcessCycleTime($process.Handle, [ref]$cycles)) { throw 'não consegui ler os ciclos' }
    $cycles / $hz
}

function Get-Median($values) {
    $sorted = @($values | Sort-Object)
    $sorted[[math]::Floor(($sorted.Count - 1) / 2)]
}

# Tempo de GPU do processo desde que abriu, em segundos (soma dos motores).
function Get-GpuSeconds($id) {
    $engines = Get-CimInstance Win32_PerfRawData_GPUPerformanceCounters_GPUEngine -Filter "Name LIKE 'pid[_]$($id)[_]%'"
    ($engines | Measure-Object RunningTime -Sum).Sum / 1e7
}

try {

    Copy-Item (Join-Path $root 'buddies') $stage -Recurse
    # Sem mouse, para mexer nele não mudar o resultado.
    @{
        lifetime = $null; max_fps = $MaxFps; interactive = $false; hide_on_fullscreen = $true
        behaviors = @{ cursor = $false; petting = $false; climb = $true; social = $true }
    } | ConvertTo-Json | Set-Content (Join-Path $stage 'config.json') -Encoding ascii

    $order = foreach ($run in 1..$Runs) { foreach ($path in $Exe) { $path } }
    $n = 0
    $results = foreach ($path in $order) {
        $n++
        Copy-Item $path (Join-Path $stage 'desktop-buddy.exe') -Force
        $log = Join-Path $stage "log$n.txt"
        $process = Start-Process (Join-Path $stage 'desktop-buddy.exe') '--bench' -PassThru -RedirectStandardError $log
        Start-Sleep 5   # abrir janelas, compilar shaders, aparecer
        $process.Refresh()
        if ($process.HasExited) { throw "o app fechou sozinho:`n$(Get-Content $log -Raw)" }

        $skip = @(Get-Content $log).Count
        $gpu = Get-GpuSeconds $process.Id
        $cpu = Get-CpuSeconds $process
        $clock = [Diagnostics.Stopwatch]::StartNew()
        Start-Sleep $Seconds
        $process.Refresh()
        if ($process.HasExited) { throw 'o app fechou no meio da medição' }
        $cpu = (Get-CpuSeconds $process) - $cpu
        $secs = $clock.Elapsed.TotalSeconds
        $gpu = (Get-GpuSeconds $process.Id) - $gpu
        $gpuSecs = $clock.Elapsed.TotalSeconds

        $row = [ordered]@{
            'exe'        = Split-Path $path -Leaf
            'CPU %'      = [math]::Round(100 * $cpu / $secs, 2)
            'GPU %'      = [math]::Round(100 * $gpu / $gpuSecs, 2)
            'RAM MB'     = [math]::Round($process.WorkingSet64 / 1MB)
            'Privada MB' = [math]::Round($process.PrivateMemorySize64 / 1MB)
        }
        $lines = @(Get-Content $log -Encoding utf8 | Select-Object -Skip $skip)
        $fps = $lines | Select-String '([\d.]+) fps' -AllMatches | ForEach-Object { $_.Matches } |
            ForEach-Object { [double]::Parse($_.Groups[1].Value, [cultureinfo]::InvariantCulture) }
        $row['fps'] = [math]::Round(($fps | Measure-Object -Average).Average, 1)
        # Partes: porcentagem do gasto do app (a coluna passos é por segundo).
        $sums = [ordered]@{}
        foreach ($m in ($lines | Select-String '(\w+)=([\d.]+)' -AllMatches | ForEach-Object { $_.Matches })) {
            $sums[$m.Groups[1].Value] += @([double]::Parse($m.Groups[2].Value, [cultureinfo]::InvariantCulture))
        }
        foreach ($name in $sums.Keys) { $row[$name] = [math]::Round(($sums[$name] | Measure-Object -Average).Average, 1) }

        $process.Kill(); $process.WaitForExit()
        [pscustomobject]$row
    }
    $results | Format-Table * -AutoSize | Out-String -Width 200 | Write-Host
    if ($Runs -gt 1) {
        $results | Group-Object exe | ForEach-Object {
            Write-Host "$($_.Name): mediana de $(Get-Median $_.Group.'CPU %')% de CPU e $(Get-Median $_.Group.'GPU %')% de GPU"
        }
    }
    Write-Host "CPU em % de um núcleo; monitores a resto, em % do gasto do app. $Seconds s por medição."
}
finally {
    if ($process -and -not $process.HasExited) { $process.Kill(); $process.WaitForExit() }
    Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue
}
