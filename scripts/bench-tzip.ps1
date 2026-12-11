<#
.SYNOPSIS
  Đo thời gian và dung lượng nén .tzip bằng CLI `tzip` (so sánh bản cũ và mới).

.EXAMPLE
  ./scripts/bench-tzip.ps1 -Exe C:\tzbench\tzip-baseline.exe,target\release\tzip.exe -Source sample\log.txt -Runs 3

.NOTES
  Mỗi cấu hình: nén (có/không verify), `tzip test`, `tzip extract`, rồi so SHA-256 tệp giải nén với tệp gốc
  (chỉ khi nguồn là một tệp). Không in nội dung tệp. Kết quả là bảng Markdown (trung vị của các lần chạy).
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string[]] $Exe,
    [Parameter(Mandatory)] [string] $Source,
    [string[]] $Configs = @('fast', 'normal', 'maximum'),
    [string] $BlockSize = '',
    [int] $Runs = 3,
    [int] $Threads = 0,
    [string] $Work = (Join-Path $env:TEMP 'tzbench'),
    [switch] $Verify,
    [switch] $SkipExtract
)

$ErrorActionPreference = 'Stop'
$Source = (Resolve-Path $Source).Path
$inputBytes = if (Test-Path $Source -PathType Leaf) { (Get-Item $Source).Length } else { (Get-ChildItem $Source -Recurse -File | Measure-Object Length -Sum).Sum }
New-Item -ItemType Directory -Force $Work | Out-Null
if (Test-Path $Source -PathType Leaf) { $fs = [IO.File]::OpenRead($Source); $fs.CopyTo([IO.Stream]::Null); $fs.Dispose() }
$srcHash = $null
if (Test-Path $Source -PathType Leaf) { $srcHash = (Get-FileHash $Source -Algorithm SHA256).Hash }

function Measure-Run([string] $exe, [string[]] $argv) {
    $psi = [Diagnostics.ProcessStartInfo]::new((Resolve-Path $exe).Path)
    $psi.Arguments = ($argv | ForEach-Object { '"' + ($_ -replace '"', '\"') + '"' }) -join ' '
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $p = [Diagnostics.Process]::Start($psi)
    $peak = 0L
    while (-not $p.HasExited) {
        try { $p.Refresh(); if ($p.PeakWorkingSet64 -gt $peak) { $peak = $p.PeakWorkingSet64 } } catch { }
        Start-Sleep -Milliseconds 50
    }
    $null = $p.StandardOutput.ReadToEnd(); $err = $p.StandardError.ReadToEnd()
    $sw.Stop()
    if ($p.ExitCode -ne 0) { throw "tzip failed ($($p.ExitCode)): $err" }
    [pscustomobject]@{ Secs = $sw.Elapsed.TotalSeconds; Peak = $peak }
}

function Median($v) { $s = @($v | Sort-Object); $s[[int][math]::Floor(($s.Count - 1) / 2)] }

$rows = foreach ($exe in $Exe) {
    $name = [IO.Path]::GetFileNameWithoutExtension((Resolve-Path $exe).Path)
    $label = "$name ($(& $exe --version))"
    foreach ($cfg in $Configs) {
        $level, $block = $cfg -split '@', 2
        if (-not $block) { $block = $BlockSize }
        $out = Join-Path $Work 'o.tzip'
        $create = @('create', '--quiet', '--overwrite', '--output', $out, '--compression', $level, $(if ($Verify) { '--verify' } else { '--no-verify' }))
        if ($block) { $create += @('--block-size', $block) }
        if ($Threads -gt 0) { $create += @('--threads', "$Threads") }
        $create += $Source
        $c = @(); $t = @(); $x = @(); $peak = 0L; $size = 0L
        for ($i = 0; $i -lt $Runs; $i++) {
            Remove-Item $out -ErrorAction SilentlyContinue
            $r = Measure-Run $exe $create
            $c += $r.Secs; $peak = [math]::Max($peak, $r.Peak)
            $size = (Get-Item $out).Length
            $t += (Measure-Run $exe @('test', '--quiet', $out)).Secs
            if (-not $SkipExtract) {
                $dest = Join-Path $Work 'x'
                Remove-Item $dest -Recurse -Force -ErrorAction SilentlyContinue
                $x += (Measure-Run $exe @('extract', '--quiet', $out, '--output', $dest, '--overwrite')).Secs
                if ($srcHash) {
                    $f = Get-ChildItem $dest -Recurse -File | Select-Object -First 1
                    if ((Get-FileHash $f.FullName -Algorithm SHA256).Hash -ne $srcHash) { throw "SHA-256 mismatch for $label $cfg" }
                }
            }
        }
        $cm = Median $c
        [pscustomobject]@{
            Exe = $label; Config = $cfg; Compress = $cm; Test = (Median $t); Extract = $(if ($x) { Median $x } else { $null })
            Size = $size; Ratio = $size / $inputBytes; MBps = ($inputBytes / 1MB) / $cm; PeakMB = $peak / 1MB
        }
    }
}
Remove-Item (Join-Path $Work 'o.tzip') -ErrorAction SilentlyContinue
Remove-Item (Join-Path $Work 'x') -Recurse -Force -ErrorAction SilentlyContinue

$ci = [Globalization.CultureInfo]::InvariantCulture
"| Binary | Config | Verify | Compress (s) | MB/s | Size (bytes) | Ratio | Test (s) | Extract (s) | Peak RSS (MB) |"
"|---|---|:-:|---:|---:|---:|---:|---:|---:|---:|"
foreach ($r in $rows) {
    $ex = if ($null -ne $r.Extract) { $r.Extract.ToString('F2', $ci) } else { '-' }
    "| {0} | {1} | {2} | {3} | {4} | {5:N0} | {6} | {7} | {8} | {9} |" -f $r.Exe, $r.Config, $(if ($Verify) { 'yes' } else { 'no' }), $r.Compress.ToString('F2', $ci),
        $r.MBps.ToString('F0', $ci), $r.Size, (($r.Ratio * 100).ToString('F2', $ci) + '%'), $r.Test.ToString('F2', $ci), $ex, $r.PeakMB.ToString('F0', $ci)
}
"`nInput: $inputBytes bytes, runs per cell: $Runs (median), threads: $(if ($Threads) { $Threads } else { 'auto' })"
