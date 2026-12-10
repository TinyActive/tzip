# Verifies the context-menu actions end to end by launching the real desktop app the way the file manager does.
# Usage: powershell -File scripts/e2e-quick.ps1 <tzip-desktop.exe> <tzip.exe> <work-dir>
param([string]$Desktop, [string]$Cli, [string]$Work)
$ErrorActionPreference = "Stop"
Remove-Item -Recurse -Force $Work -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$Work\src\thư mục con", "$Work\multi" | Out-Null
Set-Content "$Work\src\a.txt" "alpha"
Set-Content "$Work\src\thư mục con\b.txt" "beta"
& $Cli create -o "$Work\bài.zip" --quiet "$Work\src" | Out-Null
New-Item -ItemType Directory -Force "$Work\here" | Out-Null
Copy-Item "$Work\bài.zip" "$Work\here\bài.zip"
Set-Content "$Work\multi\one.txt" "1"
Set-Content "$Work\multi\two.txt" "2"
Set-Content "$Work\multi\three.txt" "3"
$fail = 0
function Check($ok, $msg) { if ($ok) { "PASS: $msg" } else { "FAIL: $msg"; $script:fail++ } }
function Launch($argList) { Start-Process -FilePath $Desktop -ArgumentList $argList -PassThru }
function WaitExit($p, $sec) { $p.WaitForExit($sec * 1000) | Out-Null; return $p.HasExited }

# extract into a folder named after the archive
$p = Launch @("extract-folder", "--", "`"$Work\bài.zip`"")
Check (WaitExit $p 40) "extract-folder finishes and the app closes itself"
Check (Test-Path "$Work\bài\src\a.txt") "extract-folder created the folder next to the archive"
Check ((Get-Content "$Work\bài\src\thư mục con\b.txt") -eq "beta") "extract-folder restored nested unicode paths"

# extract here
$p = Launch @("extract-here", "--", "`"$Work\here\bài.zip`"")
Check (WaitExit $p 40) "extract-here finishes and the app closes itself"
Check (Test-Path "$Work\here\src\a.txt") "extract-here extracted next to the archive"

# multi-selection: Explorer starts one process per selected file; they must end up in one archive
$procs = @("one", "two", "three") | ForEach-Object { Launch @("compress", "--format", "zip", "--", "`"$Work\multi\$_.txt`"") }
$allExited = ($procs | ForEach-Object { WaitExit $_ 60 }) -notcontains $false
Check $allExited "all processes of a multi-selection exit"
$zips = @(Get-ChildItem "$Work\multi" -Filter *.zip)
Check ($zips.Count -eq 1) "multi-selection produced a single archive ($($zips.Count) found)"
if ($zips.Count -ge 1) {
  $list = & $Cli list $zips[0].FullName
  Check (($list -match "one.txt") -and ($list -match "two.txt") -and ($list -match "three.txt")) "the archive contains all three selected files"
}

# compress to tar.gz
$p = Launch @("compress", "--format", "tar_gz", "--", "`"$Work\src`"")
Check (WaitExit $p 40) "quick tar.gz compression finishes"
Check (Test-Path "$Work\src.tar.gz") "src.tar.gz was created next to the folder"
Check ((& $Cli test "$Work\src.tar.gz") -match "OK") "the created tar.gz passes the integrity test"

Get-Process ([IO.Path]::GetFileNameWithoutExtension($Desktop)) -ErrorAction SilentlyContinue | Stop-Process -Force
if ($fail -gt 0) { "$fail check(s) failed"; exit 1 }
"all checks passed"
