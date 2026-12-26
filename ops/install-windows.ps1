# Idempotent Windows installer & updater for Vayu CLI (x86_64-pc-windows-msvc).
# Verifies SHA256 checksums against SHA256SUMS.txt and updates User PATH safely.
[CmdletBinding()]
param(
    [switch]$Check,
    [switch]$Update,
    [string]$Version = "",
    [string]$Prefix = (Join-Path $env:LOCALAPPDATA "Programs\vayu"),
    [switch]$NoPath
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$Repo = if ($env:VAYU_REPO) { $env:VAYU_REPO } else { "1bharath-yadav/vayu" }
$Target = "x86_64-pc-windows-msvc"

function Resolve-LatestVersion {
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{ "User-Agent" = "vayu-installer" }
    return ($release.tag_name -replace '^v', '')
}

function Get-InstalledVersion {
    $exe = Join-Path $Prefix "vayu.exe"
    $found = Get-Command vayu -ErrorAction SilentlyContinue
    $cmd = if (Test-Path $exe) { $exe } elseif ($found) { $found.Source } else { $null }
    if (-not $cmd) { return $null }
    try {
        $out = & $cmd --version 2>$null
        if ($out -match '([0-9]+\.[0-9]+\.[0-9]+[^\s]*)') { return $Matches[1] }
    } catch { }
    return $null
}

$Ver = ($Version -replace '^v', '')
if (-not $Ver) {
    $Ver = Resolve-LatestVersion
}
if (-not $Ver) {
    throw "Failed to resolve latest vayu release version from GitHub."
}

$Cur = Get-InstalledVersion
if ($Check) {
    Write-Output "platform: windows ($Target)"
    Write-Output "installed: $(if ($Cur) { $Cur } else { 'none' })"
    Write-Output "latest: $Ver"
    Write-Output "status: $(if ($Cur -eq $Ver) { 'up-to-date' } else { 'update-available' })"
    exit 0
}

if ($Cur -eq $Ver -and -not $Update) {
    Write-Output "vayu $Ver is already installed (use -Update to reinstall)."
    exit 0
}

$Asset = "vayu-$Ver-$Target.zip"
$Base = "https://github.com/$Repo/releases/download/v$Ver"
$Work = Join-Path ([System.IO.Path]::GetTempPath()) ("vayu-install-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $Work | Out-Null

try {
    $ZipPath = Join-Path $Work $Asset
    Write-Output "Downloading $Asset..."
    Invoke-WebRequest -Uri "$Base/$Asset" -OutFile $ZipPath -UseBasicParsing

    $SumsPath = Join-Path $Work "SHA256SUMS.txt"
    $HasSums = $false
    try {
        Invoke-WebRequest -Uri "$Base/SHA256SUMS.txt" -OutFile $SumsPath -UseBasicParsing
        $HasSums = $true
    } catch {
        Write-Warning "SHA256SUMS.txt unavailable; skipping checksum verification."
    }
    if ($HasSums) {
        $Expected = $null
        foreach ($line in Get-Content $SumsPath) {
            if ($line -match ('^([0-9a-fA-F]{64})\s+\*?' + [regex]::Escape($Asset) + '$')) {
                $Expected = $Matches[1].ToLowerInvariant()
                break
            }
        }
        if ($Expected) {
            $Actual = (Get-FileHash -Path $ZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
            if ($Actual -ne $Expected) {
                throw "Checksum mismatch for $Asset (expected $Expected, got $Actual)"
            }
            Write-Output "SHA256 verified."
        }
    }

    $ExtractDir = Join-Path $Work "extract"
    Expand-Archive -Path $ZipPath -DestinationPath $ExtractDir -Force
    $SrcExe = Join-Path $ExtractDir "vayu.exe"
    if (-not (Test-Path $SrcExe)) {
        $Found = Get-ChildItem -Path $ExtractDir -Filter "vayu.exe" -Recurse | Select-Object -First 1
        if (-not $Found) { throw "vayu.exe not found inside $Asset" }
        $SrcExe = $Found.FullName
    }

    New-Item -ItemType Directory -Force -Path $Prefix | Out-Null
    Copy-Item -Path $SrcExe -Destination (Join-Path $Prefix "vayu.exe") -Force
    Write-Output "Installed vayu $Ver -> $(Join-Path $Prefix 'vayu.exe')"

    if (-not $NoPath) {
        $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
        if (-not $UserPath) { $UserPath = "" }
        $Parts = $UserPath -split ';' | Where-Object { $_ -ne "" }
        if ($Parts -notcontains $Prefix) {
            [Environment]::SetEnvironmentVariable("Path", (($Parts + $Prefix) -join ';'), "User")
            Write-Output "Added $Prefix to User PATH (restart shell to pick it up)."
        }
    }
} finally {
    Remove-Item -Recurse -Force $Work -ErrorAction SilentlyContinue
}

try {
    $RawBase = "https://raw.githubusercontent.com/$Repo/main"
    $SkillsDir = Join-Path $HOME ".agents\skills"
    $CoreSkillDir = Join-Path $SkillsDir "vayu"
    $WinSkillDir = Join-Path $SkillsDir "vayu-windows"
    New-Item -ItemType Directory -Force -Path $CoreSkillDir, $WinSkillDir | Out-Null
    $CoreText = (Invoke-WebRequest -UseBasicParsing -Uri "$RawBase/SKILL.md").Content -replace '\.agents/vayu-windows/SKILL\.md', '../vayu-windows/SKILL.md'
    $WinText = (Invoke-WebRequest -UseBasicParsing -Uri "$RawBase/.agents/vayu-windows/SKILL.md").Content -replace '\.\./\.\./SKILL\.md', '../vayu/SKILL.md'
    Set-Content -Path (Join-Path $CoreSkillDir "SKILL.md") -Value $CoreText -Encoding UTF8
    Set-Content -Path (Join-Path $WinSkillDir "SKILL.md") -Value $WinText -Encoding UTF8
    Write-Output "skills: vayu, vayu-windows ($SkillsDir)"
} catch {
    # Non-fatal when offline or before skills are pushed to main.
}

Write-Output "status: ok"
Write-Output "vayu: $(Get-InstalledVersion)"
Write-Output "next: vayu setup --models"
