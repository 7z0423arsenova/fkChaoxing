#Requires -Version 5.1
# 安装或卸载 fkChaoxing 的 Windows 版本（x86_64）。
#
# 安装（PowerShell）：
#   irm https://raw.githubusercontent.com/7z0423arsenova/fkChaoxing/HEAD/scripts/install.ps1 -OutFile $env:TEMP\fk-install.ps1
#   powershell -ExecutionPolicy Bypass -File $env:TEMP\fk-install.ps1
#
# 卸载（同时清理预编译安装与 cargo install 版本，默认保留配置与数据）：
#   powershell -ExecutionPolicy Bypass -File $env:TEMP\fk-install.ps1 -Uninstall
#   powershell -ExecutionPolicy Bypass -File $env:TEMP\fk-install.ps1 -Uninstall -Purge
#
# 可选环境变量：
#   FKCHAOXING_INSTALL_DIR  安装目录（默认 %LOCALAPPDATA%\fkChaoxing\bin）
#   FKCHAOXING_BASE_URL     下载地址前缀（默认 GitHub 最新 release）
#   FKCHAOXING_REPO         GitHub 仓库（默认 7z0423arsenova/fkChaoxing）

[CmdletBinding()]
param(
    [switch]$Uninstall,
    [switch]$Purge
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$Repo = if ($env:FKCHAOXING_REPO) { $env:FKCHAOXING_REPO } else { '7z0423arsenova/fkChaoxing' }
$BaseUrl = if ($env:FKCHAOXING_BASE_URL) { $env:FKCHAOXING_BASE_URL } else { "https://github.com/$Repo/releases/latest/download" }
$InstallDir = if ($env:FKCHAOXING_INSTALL_DIR) { $env:FKCHAOXING_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'fkChaoxing\bin' }

if ($Uninstall) {
    $removed = $false
    foreach ($file in @('fkChaoxing.exe', 'fk.cmd')) {
        $fullPath = Join-Path $InstallDir $file
        if (Test-Path -LiteralPath $fullPath) {
            Remove-Item -LiteralPath $fullPath -Force
            Write-Host "已删除：$fullPath"
            $removed = $true
        }
    }
    if ((Test-Path -LiteralPath $InstallDir) -and -not (Get-ChildItem -LiteralPath $InstallDir -Force)) {
        Remove-Item -LiteralPath $InstallDir -Force
        $parent = Split-Path -Parent $InstallDir
        if ($parent -and (Test-Path -LiteralPath $parent) -and -not (Get-ChildItem -LiteralPath $parent -Force)) {
            Remove-Item -LiteralPath $parent -Force
        }
    }

    $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    if ($userPath) {
        $entries = $userPath -split ';' | Where-Object { $_ }
        $filtered = $entries | Where-Object { $_.TrimEnd('\') -ine $InstallDir.TrimEnd('\') }
        if ($filtered.Count -lt $entries.Count) {
            [Environment]::SetEnvironmentVariable('Path', ($filtered -join ';'), 'User')
            Write-Host "已从用户 PATH 移除：$InstallDir（新终端生效）"
            $removed = $true
        }
    }

    $cargoCmd = Get-Command cargo -ErrorAction SilentlyContinue
    if ($cargoCmd) {
        $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
        $cargoBin = Join-Path $cargoHome 'bin\fkChaoxing.exe'
        $installedList = (& cargo install --list 2>$null) -join "`n"
        if ((Test-Path -LiteralPath $cargoBin) -or ($installedList -match '(?m)^fkchaoxing ')) {
            & cargo uninstall fkchaoxing
            Write-Host '已通过 cargo uninstall 移除 fkchaoxing'
            $removed = $true
        }
    }

    $configDir = Join-Path $env:APPDATA 'fkChaoxing'
    if ($Purge) {
        if (Test-Path -LiteralPath $configDir) {
            Remove-Item -LiteralPath $configDir -Recurse -Force
            Write-Host "已删除配置与运行数据目录：$configDir"
            $removed = $true
        }
    }
    elseif (Test-Path -LiteralPath $configDir) {
        Write-Host ""
        Write-Host "已保留配置与运行数据目录：$configDir"
        Write-Host "如需一并删除（不可恢复），运行：Remove-Item -Recurse -Force `"$configDir`""
    }

    if (-not $removed) {
        Write-Host "未在 $InstallDir 或 cargo 中发现已安装的 fkChaoxing。"
    }
    else {
        Write-Host ""
        Write-Host '卸载完成。如果之前在 $PROFILE 中加过 Set-Alias fk fkChaoxing 或补全脚本，请按需移除。'
    }
    exit 0
}

if ($Purge) {
    throw '-Purge 只能和 -Uninstall 一起使用'
}

# Windows PowerShell 5.1 默认可能没启用 TLS 1.2，GitHub 需要它。
if ($PSVersionTable.PSVersion.Major -lt 6) {
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
}

if ($env:PROCESSOR_ARCHITECTURE -ne 'AMD64') {
    throw "暂不提供 $env:PROCESSOR_ARCHITECTURE 的 Windows 预编译包；请用 cargo install --path . 从源码安装"
}

$Target = 'x86_64-pc-windows-msvc'
$Asset = "fkChaoxing-$Target.zip"
$TempDir = Join-Path ([IO.Path]::GetTempPath()) ("fkchaoxing-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $TempDir -Force | Out-Null

try {
    Write-Host "下载 $BaseUrl/$Asset"
    Invoke-WebRequest -Uri "$BaseUrl/$Asset" -OutFile (Join-Path $TempDir $Asset) -UseBasicParsing
    Invoke-WebRequest -Uri "$BaseUrl/SHA256SUMS" -OutFile (Join-Path $TempDir 'SHA256SUMS') -UseBasicParsing

    $line = Get-Content -LiteralPath (Join-Path $TempDir 'SHA256SUMS') |
        Where-Object { ($_ -split '\s+')[1] -eq $Asset } |
        Select-Object -First 1
    if (-not $line) {
        throw "SHA256SUMS 里没有 $Asset"
    }
    $expected = ($line -split '\s+')[0].ToLowerInvariant()
    $actual = (Get-FileHash -LiteralPath (Join-Path $TempDir $Asset) -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actual -ne $expected) {
        throw "校验失败：$Asset 的 SHA256 不匹配"
    }

    Expand-Archive -LiteralPath (Join-Path $TempDir $Asset) -DestinationPath (Join-Path $TempDir 'extract') -Force
    New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $TempDir 'extract\fkChaoxing.exe') -Destination (Join-Path $InstallDir 'fkChaoxing.exe') -Force

    $cmd = '@echo off' + "`r`n" + '"' + (Join-Path $InstallDir 'fkChaoxing.exe') + '" %*' + "`r`n"
    Set-Content -LiteralPath (Join-Path $InstallDir 'fk.cmd') -Value $cmd -Encoding Default

    $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    $entries = @()
    if ($userPath) {
        $entries = $userPath -split ';' | Where-Object { $_ }
    }
    if ($entries -notcontains $InstallDir) {
        $newPath = if ($userPath) { "$userPath;$InstallDir" } else { $InstallDir }
        [Environment]::SetEnvironmentVariable('Path', $newPath, 'User')
        $env:Path = "$env:Path;$InstallDir"
        Write-Host "已把 $InstallDir 加入用户 PATH（新终端生效）"
    }

    Write-Host ""
    Write-Host "已安装：$InstallDir\fkChaoxing.exe"
    Write-Host "短命令：$InstallDir\fk.cmd"
    Write-Host "之后可以运行：fkChaoxing --help 或 fk courses"
}
finally {
    Remove-Item -Recurse -Force $TempDir -ErrorAction SilentlyContinue
}
