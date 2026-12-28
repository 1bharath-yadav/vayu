# Idempotent Windows installer & updater for Vayu CLI (x86_64 / aarch64).
# Verifies SHA256 checksums against SHA256SUMS.txt and updates User PATH safely.
[CmdletBinding()]
param(
    [switch]$Check,
    [switch]$Update,
    [string]$Version = "",
    [ValidateSet("auto", "mise", "zip")]
    [string]$Method = "auto",
    [string]$Prefix = (Join-Path $env:LOCALAPPDATA "Programs\vayu"),
    [switch]$NoPath,
    [switch]$NoDeps,
    [switch]$NoService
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

function Install-SearchTools {
    if ($NoDeps) { return }
    $Tools = @(
        @{ Bin = "fzf"; Winget = "junegunn.fzf"; Scoop = "fzf" },
        @{ Bin = "rg";  Winget = "BurntSushi.ripgrep.MSVC"; Scoop = "ripgrep" },
        @{ Bin = "fd";  Winget = "sharkdp.fd"; Scoop = "fd" },
        @{ Bin = "jq";  Winget = "jqlang.jq"; Scoop = "jq" }
    )
    $HasWinget = [bool](Get-Command winget -ErrorAction SilentlyContinue)
    $HasScoop = [bool](Get-Command scoop -ErrorAction SilentlyContinue)
    foreach ($t in $Tools) {
        if (Get-Command $t.Bin -ErrorAction SilentlyContinue) { continue }
        try {
            if ($HasWinget) {
                winget install --id $t.Winget -e --accept-source-agreements --accept-package-agreements | Out-Null
            } elseif ($HasScoop) {
                scoop install $t.Scoop | Out-Null
            } else {
                Write-Warning "Missing $($t.Bin). Install '$($t.Scoop)' via winget or scoop."
            }
        } catch {
            Write-Warning "Could not install $($t.Bin): $($_.Exception.Message)"
        }
    }
}

function Start-VayuDaemon {
    param([string]$ExePath)
    if ($NoService -or -not (Test-Path $ExePath)) { return }
    # Register per-user startup entry (no admin rights required).
    $RunKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
    if (-not (Test-Path $RunKey)) { New-Item -Path $RunKey -Force | Out-Null }
    Set-ItemProperty -Path $RunKey -Name "VayuDaemon" -Value "`"$ExePath`" daemon start"

    $Existing = Get-Process -Name "vayu" -ErrorAction SilentlyContinue
    if (-not $Existing) {
        Start-Process -FilePath $ExePath -ArgumentList "daemon", "start" -WindowStyle Hidden
        Write-Output "service: VayuDaemon registered and started"
    } else {
        Write-Output "service: VayuDaemon registered (already running)"
    }
}

function Install-ViaMise {
    $MiseCmd = Get-Command mise -ErrorAction SilentlyContinue
    if (-not $MiseCmd) {
        if (Get-Command winget -ErrorAction SilentlyContinue) {
            winget install --id jdx.mise -e --accept-source-agreements --accept-package-agreements | Out-Null
        } elseif (Get-Command scoop -ErrorAction SilentlyContinue) {
            scoop install mise | Out-Null
        }
        $MiseCmd = Get-Command mise -ErrorAction SilentlyContinue
    }
    if (-not $MiseCmd) { return $false }
    try {
        $ProfPath = $PROFILE.CurrentUserAllHosts
        $ProfDir = Split-Path -Parent $ProfPath
        if (-not (Test-Path $ProfDir)) { New-Item -ItemType Directory -Force -Path $ProfDir | Out-Null }
    $MiseShims = Join-Path $env:USERPROFILE ".local\share\mise\shims"
    $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if (-not $UserPath) { $UserPath = "" }
    $Parts = $UserPath -split ';' | Where-Object { $_ -ne "" }
    if ($Parts -notcontains $MiseShims) {
        [Environment]::SetEnvironmentVariable("Path", (($Parts + $MiseShims) -join ';'), "User")
        $env:PATH = "$MiseShims;$env:PATH"
    }
    $Hook = "(&mise activate pwsh) | Out-String | Invoke-Expression"
    if (-not (Test-Path $ProfPath) -or -not (Select-String -Path $ProfPath -SimpleMatch "mise activate pwsh" -Quiet)) {
        Add-Content -Path $ProfPath -Value "`n$Hook"
    }
    } catch { }
    $SpecVer = if ($Version) { $Version -replace '^v', '' } else { "latest" }
    $env:MISE_USE_VERSIONS_HOST = "0"
    & $MiseCmd.Source use -g "github:${Repo}[asset_pattern=vayu-*-${Target}.zip,bin=vayu.exe]@${SpecVer}"
    return ($LASTEXITCODE -eq 0)
}

$DestExe = Join-Path $Prefix "vayu.exe"
if ($Cur -eq $Ver -and -not $Update) {
    Write-Output "vayu $Ver is already installed (use -Update to reinstall)."
    Install-SearchTools
    Start-VayuDaemon -ExePath $DestExe
    exit 0
}

$InstalledWithMise = $false
if ($Method -eq "mise" -or $Method -eq "auto") {
    $InstalledWithMise = Install-ViaMise
    if (-not $InstalledWithMise -and $Method -eq "mise") {
        throw "mise installation failed (pass -Method zip to fall back)."
    }
}

if (-not $InstalledWithMise) {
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

    # Stop running daemon before overwriting vayu.exe to avoid Windows file-lock errors.
    Get-Process -Name "vayu" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 300

    New-Item -ItemType Directory -Force -Path $Prefix | Out-Null
    Copy-Item -Path $SrcExe -Destination $DestExe -Force
    Write-Output "Installed vayu $Ver -> $DestExe"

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

Install-SearchTools
$ActiveExe = if (Test-Path $DestExe) { $DestExe } else { (Get-Command vayu -ErrorAction SilentlyContinue).Source }
if ($ActiveExe) { Start-VayuDaemon -ExePath $ActiveExe }

Write-Output "status: ok"
Write-Output "vayu: $(Get-InstalledVersion)"
Write-Output "next: mise upgrade         # update vayu in place later (no need to re-run this script)"
Write-Output "next: vayu setup --models"
