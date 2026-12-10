<#
  Cross-checks multi-volume archives against 7-Zip and WinRAR (Windows, local only; not run in CI).
  Usage: scripts/interop-volumes.ps1 [-Tzip target\release\tzip.exe]
  Steps that need a missing tool are skipped. The exit code is the number of failed checks.
#>
param([string]$Tzip = "target\release\tzip.exe")

$ErrorActionPreference = "Stop"
$tzip = (Resolve-Path $Tzip).Path
$7z = @("C:\Program Files\7-Zip\7z.exe", "C:\Program Files (x86)\7-Zip\7z.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
$rar = @("C:\Program Files\WinRAR\WinRAR.exe", "C:\Program Files (x86)\WinRAR\WinRAR.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
$work = Join-Path ([IO.Path]::GetTempPath()) ("tzip-interop-" + [guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory "$work\src\sub" | Out-Null
$bytes = New-Object byte[] 2500000
(New-Object Random 42).NextBytes($bytes)
[IO.File]::WriteAllBytes("$work\src\big.bin", $bytes)
[IO.File]::WriteAllText("$work\src\sub\hello.txt", ("xin chao " * 1000))
[IO.File]::WriteAllText("$work\src\readme.txt", "hi")
$failed = 0

function Check($name, [scriptblock]$body) {
    try {
        $ok = & $body
        if ($ok) { Write-Host "PASS  $name" } else { Write-Host "FAIL  $name"; $script:failed++ }
    } catch { Write-Host "FAIL  $name ($_)"; $script:failed++ }
}
function Quiet($exe, $argList) { & $exe @argList *> $null; $LASTEXITCODE -eq 0 }
function WinRar($argList) { (Start-Process -FilePath $rar -ArgumentList $argList -Wait -PassThru -WindowStyle Hidden).ExitCode -eq 0 }
function SameTree($dir) {
    (Get-Item "$dir\big.bin").Length -eq 2500000 -and (Get-Item "$dir\sub\hello.txt").Length -eq 9000 -and (Get-Item "$dir\readme.txt").Length -eq 2
}

# TZip writes, 7-Zip / WinRAR read
foreach ($case in @(@("zip", "a.zip", @()), @("tar.gz", "a.tar.gz", @()), @("tar.zst", "a.tar.zst", @()), @("zip-span", "s.zip", @("--volume-style", "zip")))) {
    $out = "$work\w-$($case[0])\$($case[1])"
    & $tzip create -o $out -v 512K --no-root-dir @($case[2]) "$work\src" | Out-Null
    $first = (Get-ChildItem (Split-Path $out) | Sort-Object Name | Select-Object -First 1).FullName
    $last = (Get-ChildItem (Split-Path $out) | Sort-Object Name | Select-Object -Last 1).FullName
    if ($7z) {
        Check "7-Zip tests TZip $($case[0]) volumes" { $t = if ($case[0] -eq "zip-span") { $last } else { $first }; Quiet $7z @("t", $t) }
        Check "7-Zip extracts TZip $($case[0]) volumes" {
            $d = "$work\x7-$($case[0])"; & $7z x "-o$d" -y $(if ($case[0] -eq "zip-span") { $last } else { $first }) *> $null
            if ($case[0] -match "tar") { & $7z x "-o$d\t" -y (Get-ChildItem $d -Filter *.tar | Select-Object -First 1).FullName *> $null; SameTree "$d\t" } else { SameTree $d }
        }
    }
    if ($rar -and $case[0] -in @("zip", "zip-span")) {
        Check "WinRAR extracts TZip $($case[0]) volumes" {
            $d = "$work\xr-$($case[0])"; New-Item -ItemType Directory $d | Out-Null
            $t = if ($case[0] -eq "zip-span") { $last } else { $first }
            (WinRar @("x", "-ibck", "-y", "`"$t`"", "`"$d\`"")) -and (SameTree $d)
        }
    }
}

# 7-Zip writes, TZip reads
if ($7z) {
    & $7z a -tzip -v512k "$work\z7\x.zip" "$work\src\*" *> $null
    Check "TZip reads 7-Zip split zip" { (Quiet $tzip @("test", "$work\z7\x.zip.002")) -and (Quiet $tzip @("extract", "-o", "$work\z7out", "$work\z7\x.zip.001")) -and (SameTree "$work\z7out") }
    & $7z a -ttar "$work\t7\x.tar" "$work\src\*" *> $null
    & $7z a -tgzip -v512k "$work\t7\x.tar.gz" "$work\t7\x.tar" *> $null
    Check "TZip reads 7-Zip split tar.gz" { (Quiet $tzip @("extract", "-o", "$work\t7out", "$work\t7\x.tar.gz.003")) -and (SameTree "$work\t7out") }
}

Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
Write-Host "$failed check(s) failed"
exit $failed