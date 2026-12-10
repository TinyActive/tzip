# Kiểm tra sau khi build bộ cài Windows: cài thật (im lặng), kiểm tra tzip.exe và PATH, chạy `tzip` như trong
# một terminal mới (PATH đọc lại từ registry), rồi gỡ cài đặt và kiểm tra PATH đã sạch.
# Dùng: ./scripts/smoke-install-windows.ps1 -Kind nsis|msi   (chạy ở thư mục gốc repo, sau `tauri build`)
param([Parameter(Mandatory)][ValidateSet('nsis', 'msi')][string]$Kind)
$ErrorActionPreference = 'Stop'

function Get-RegistryPath([string]$Scope) {
    [Environment]::GetEnvironmentVariable('Path', $Scope)
}

function Test-OnPath([string]$Dir) {
    $want = $Dir.TrimEnd('\').ToLowerInvariant()
    foreach ($scope in 'User', 'Machine') {
        foreach ($entry in (Get-RegistryPath $scope) -split ';') {
            if ($entry.Trim().Trim('"').TrimEnd('\').ToLowerInvariant() -eq $want) { return $true }
        }
    }
    return $false
}

function Invoke-NewTerminal([string]$Command) {
    # A new terminal reads PATH from the registry, not from this process.
    $fresh = (Get-RegistryPath 'Machine') + ';' + (Get-RegistryPath 'User')
    $old = $env:Path
    $env:Path = [Environment]::ExpandEnvironmentVariables($fresh)
    try { Invoke-Expression $Command } finally { $env:Path = $old }
}

function Invoke-Installer([string]$File, [string[]]$ArgList) {
    $p = Start-Process -FilePath $File -ArgumentList $ArgList -Wait -PassThru
    if ($p.ExitCode -ne 0) { throw "$File $ArgList failed with exit code $($p.ExitCode)" }
}

if ($Kind -eq 'nsis') {
    $setup = (Get-ChildItem 'target/release/bundle/nsis/*-setup.exe' | Select-Object -First 1).FullName
    $dir = Join-Path $env:LOCALAPPDATA 'TZip'
    Invoke-Installer $setup @('/S')
} else {
    $msi = (Get-ChildItem 'target/release/bundle/msi/*.msi' | Select-Object -First 1).FullName
    $dir = Join-Path $env:ProgramFiles 'TZip'
    # The MSI takes its install folder from HKCU\Software\<publisher>\<product>, which the per-user NSIS package writes;
    # start from a clean machine so that the NSIS run above cannot redirect the MSI to its own folder.
    Remove-Item 'HKCU:\Software\tzip' -Recurse -Force -ErrorAction SilentlyContinue
    $msiLog = Join-Path $env:TEMP 'tzip-msi-install.log'
    Invoke-Installer 'msiexec.exe' @('/i', "`"$msi`"", '/qn', '/norestart', '/l*v', "`"$msiLog`"")
}

foreach ($f in 'tzip.exe', 'tzip-desktop.exe') {
    if (-not (Test-Path (Join-Path $dir $f))) {
        if ($Kind -eq 'msi' -and (Test-Path $msiLog)) {
            Select-String -Path $msiLog -Pattern 'INSTALLDIR|Installing product|Installation (success|failed)' | Select-Object -Last 10 | ForEach-Object { Write-Host $_.Line }
        }
        Get-ChildItem $env:ProgramFiles, $env:LOCALAPPDATA -Recurse -Depth 3 -Filter tzip.exe -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "found $($_.FullName)" }
        throw "$f was not installed to $dir"
    }
}
if (-not (Test-OnPath $dir)) { throw "$dir is not on PATH after installing the $Kind package" }

$version = Invoke-NewTerminal 'tzip --version'
if ("$version" -notmatch '^tzip') { throw "unexpected output from tzip --version: $version" }
Invoke-NewTerminal 'tzip formats' | Select-Object -First 3

if ($Kind -eq 'nsis') {
    # Registering again must not duplicate the entry.
    Invoke-Installer (Join-Path $dir 'tzip-desktop.exe') @('--cli-register')
    $count = ((Get-RegistryPath 'User') -split ';' | Where-Object { $_.TrimEnd('\') -ieq $dir }).Count
    if ($count -ne 1) { throw "expected one PATH entry for $dir, found $count" }
    # `_?=` makes the uninstaller run in place and wait for it to finish.
    Invoke-Installer (Join-Path $dir 'uninstall.exe') @('/S', "_?=$dir")
} else {
    Invoke-Installer 'msiexec.exe' @('/x', "`"$msi`"", '/qn', '/norestart')
}

if (Test-OnPath $dir) { throw "$dir is still on PATH after uninstalling the $Kind package" }
if (Test-Path (Join-Path $dir 'tzip.exe')) { throw "tzip.exe is still in $dir after uninstalling" }
Write-Output "OK: $Kind"
