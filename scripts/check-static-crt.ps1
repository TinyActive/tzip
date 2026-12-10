# Fails if a Windows binary still imports the dynamic Visual C++ runtime (VCRUNTIME140.dll, MSVCP140.dll, ...),
# i.e. it would not start on a machine without the Microsoft Visual C++ Redistributable.
# Usage: ./scripts/check-static-crt.ps1 [-Path target/release/tzip.exe,target/release/tzip-desktop.exe]
param([string[]]$Path = @('target/release/tzip.exe', 'target/release/tzip-desktop.exe'))
$ErrorActionPreference = 'Stop'

$forbidden = '(?i)^(vcruntime140(_1|_threads)?|msvcp140(_\d+|_atomic_wait|_codecvt_ids)?|concrt140|vcomp140|vccorlib140)\.dll$'

function Find-Dumpbin {
    $cmd = Get-Command dumpbin.exe -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (Test-Path $vswhere) {
        $found = & $vswhere -latest -products '*' -find 'VC\Tools\MSVC\**\bin\Hostx64\x64\dumpbin.exe' | Select-Object -First 1
        if ($found) { return $found }
    }
    return $null
}

function Get-Dependents([string]$File, [string]$Dumpbin) {
    if ($Dumpbin) {
        $out = & $Dumpbin /nologo /dependents $File
        return @($out | ForEach-Object { $_.Trim() } | Where-Object { $_ -match '^[\w.\-]+\.dll$' })
    }
    # Fallback without Visual Studio: import names are plain ASCII strings in the file.
    $text = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($File))
    return @([regex]::Matches($text, '(?i)[\w\-]{3,40}\.dll') | ForEach-Object { $_.Value } | Sort-Object -Unique)
}

$dumpbin = Find-Dumpbin
$failed = $false
foreach ($file in $Path) {
    if (-not (Test-Path $file)) { throw "$file not found; build it first" }
    $deps = Get-Dependents (Resolve-Path $file).Path $dumpbin
    $bad = @($deps | Where-Object { $_ -match $forbidden })
    if ($bad.Count -gt 0) {
        Write-Host "FAIL: $file depends on the dynamic C++ runtime: $($bad -join ', ')"
        $failed = $true
    } else {
        Write-Host "OK: $file does not need the Visual C++ Redistributable"
    }
}
if ($failed) { exit 1 }
