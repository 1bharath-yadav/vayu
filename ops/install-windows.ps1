# Install, update or remove the Vayu command-line tool on Windows (64-bit).
#
# Safe to run again at any time. A downloaded release is installed only after its
# SHA-256 matches the release's checksum file and the new program starts, and the
# version it replaces is kept next to it as vayu.exe.previous.
#
# This script never calls `exit`: when run with `irm ... | iex`, `exit` would
# close your PowerShell window.
param(
    [switch]$Check,
    [switch]$Update,
    [switch]$Uninstall,
    [string]$Version = "",
    [string]$Method = "auto",
    [string]$Prefix = "",
    [switch]$Autostart,
    [switch]$WithTools,
    [switch]$NoPath,
    [switch]$NoDeps,
    [switch]$NoService
)

function Invoke-VayuInstall {
    Set-StrictMode -Version Latest
    $ErrorActionPreference = "Stop"
    $ProgressPreference = "SilentlyContinue"   # the progress bar makes downloads very slow
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $Repo = if ($env:VAYU_REPO) { $env:VAYU_REPO } else { "1bharath-yadav/vayu" }
    $ReleaseBase = if ($env:VAYU_RELEASE_BASE) { $env:VAYU_RELEASE_BASE } else { "https://github.com/$Repo/releases/download" }
    $Target = "x86_64-pc-windows-msvc"
    $Dir = if ($Prefix) { $Prefix } else { Join-Path $env:LOCALAPPDATA "Programs\vayu" }
    $Exe = Join-Path $Dir "vayu.exe"
    $RunKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
    $RunName = "VayuDaemon"
    $SkillsDir = Join-Path $HOME ".agents\skills"

    if (@("auto", "zip", "mise") -notcontains $Method) { throw "Unknown -Method '$Method' (auto, zip or mise)." }

    function Get-ExeVersion([string]$Path) {
        if (-not $Path -or -not (Test-Path $Path)) { return $null }
        try {
            $out = [string](& $Path --version 2>$null)
            if ($out -match '([0-9]+\.[0-9]+\.[0-9]+[0-9A-Za-z.\-]*)') { return $Matches[1] }
        } catch { }
        return $null
    }

    function Test-MiseManaged {
        if (-not (Get-Command mise -ErrorAction SilentlyContinue)) { return $false }
        # Windows PowerShell treats anything a program writes to stderr as an error.
        try { return [bool](& mise ls "github:$Repo" 2>$null) } catch { return $false }
    }

    # Only stop the copy we are about to replace, not every process named vayu.
    function Stop-InstalledVayu {
        Get-Process -Name "vayu" -ErrorAction SilentlyContinue |
            Where-Object { $_.Path -eq $Exe } |
            Stop-Process -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 300
    }

    # The user PATH is read and written through the registry so that entries such
    # as %USERPROFILE%\bin stay unexpanded.
    function Get-UserPathParts {
        $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey("Environment")
        if (-not $key) { return @() }
        try { $p = [string]$key.GetValue("Path", "", [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames) }
        finally { $key.Close() }
        return @($p -split ';' | Where-Object { $_ -ne "" })
    }

    function Set-UserPathParts($Parts) {
        $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey("Environment")
        try { $key.SetValue("Path", (@($Parts) -join ';'), [Microsoft.Win32.RegistryValueKind]::ExpandString) }
        finally { $key.Close() }
        # Clearing a variable that does not exist tells open programs to reload the environment.
        [Environment]::SetEnvironmentVariable("VAYU_PATH_CHANGED", $null, "User")
    }

    if ($Uninstall) {
        Stop-InstalledVayu
        if (Get-ItemProperty -Path $RunKey -Name $RunName -ErrorAction SilentlyContinue) {
            Remove-ItemProperty -Path $RunKey -Name $RunName
        }
        Remove-Item -Force -ErrorAction SilentlyContinue $Exe, "$Exe.previous"
        if ((Test-Path $Dir) -and -not (Get-ChildItem -Force $Dir)) { Remove-Item -Force $Dir }
        $Parts = @(Get-UserPathParts)
        if ($Parts -contains $Dir) { Set-UserPathParts @($Parts | Where-Object { $_ -ne $Dir }) }
        foreach ($name in "vayu", "vayu-windows") {
            Remove-Item -Recurse -Force -ErrorAction SilentlyContinue (Join-Path $SkillsDir $name)
        }
        if (Test-MiseManaged) { Write-Output "mise also has a copy. Remove it with: mise unuse -g github:$Repo" }
        Write-Output "Removed Vayu. Your settings (%APPDATA%\vayu) and data (%LOCALAPPDATA%\vayu) were kept."
        return
    }

    if (-not [Environment]::Is64BitOperatingSystem) { throw "Vayu needs 64-bit Windows." }
    if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { Write-Warning "There is no ARM build; the x64 build will run under emulation." }

    $Ver = $Version -replace '^v', ''
    if ($Ver -and $Ver -notmatch '^[0-9]+\.[0-9]+\.[0-9]+([.\-][0-9A-Za-z.]+)?$') { throw "'$Version' does not look like a version number." }
    if (-not $Ver) {
        $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{ "User-Agent" = "vayu-installer" }
        $Ver = $release.tag_name -replace '^v', ''
    }
    if (-not $Ver) { throw "Could not find the latest release on GitHub." }

    $UseMise = ($Method -eq "mise") -or ($Method -eq "auto" -and (Test-MiseManaged))
    $Current = if ($UseMise) {
        $found = Get-Command vayu -ErrorAction SilentlyContinue
        if ($found) { Get-ExeVersion $found.Source } else { $null }
    } else { Get-ExeVersion $Exe }

    if ($Check) {
        Write-Output "platform: windows ($Target)"
        Write-Output "installed: $(if ($Current) { $Current } else { 'none' })"
        Write-Output "latest: $Ver"
        Write-Output "status: $(if ($Current -eq $Ver) { 'up-to-date' } else { 'update-available' })"
        return
    }

    if ($Current -eq $Ver -and -not $Update) {
        Write-Output "vayu $Ver is already installed (use -Update to reinstall)."
    } elseif ($UseMise) {
        if (-not (Get-Command mise -ErrorAction SilentlyContinue)) { throw "mise is not installed; use -Method zip." }
        $spec = if ($Version) { $Ver } else { "latest" }
        & mise settings set minimum_release_age 0s 2>$null | Out-Null
        $env:MISE_USE_VERSIONS_HOST = "0"
        $env:MISE_MINIMUM_RELEASE_AGE = "0s"
        & mise use -g "github:$Repo[asset_pattern=vayu-*-$Target.zip,bin=vayu.exe]@$spec"
        if ($LASTEXITCODE -ne 0) { throw "mise could not install Vayu; use -Method zip." }
    } else {
        $Asset = "vayu-$Ver-$Target.zip"
        $Base = "$ReleaseBase/v$Ver"
        $Work = Join-Path ([IO.Path]::GetTempPath()) ("vayu-install-" + [guid]::NewGuid().ToString("N"))
        New-Item -ItemType Directory -Force -Path $Work | Out-Null
        try {
            $Zip = Join-Path $Work $Asset
            $Sums = Join-Path $Work "SHA256SUMS.txt"
            Write-Output "Downloading $Asset..."
            Invoke-WebRequest -Uri "$Base/$Asset" -OutFile $Zip -UseBasicParsing
            try { Invoke-WebRequest -Uri "$Base/SHA256SUMS.txt" -OutFile $Sums -UseBasicParsing }
            catch { throw "Could not download SHA256SUMS.txt; refusing to install an unverified file." }

            $Expected = $null
            foreach ($line in Get-Content $Sums) {
                if ($line -match ('^([0-9a-fA-F]{64})\s+\*?' + [regex]::Escape($Asset) + '$')) { $Expected = $Matches[1]; break }
            }
            if (-not $Expected) { throw "SHA256SUMS.txt has no entry for $Asset; refusing to install." }
            if ((Get-FileHash -Path $Zip -Algorithm SHA256).Hash -ne $Expected) {
                throw "Checksum mismatch for $Asset (download is damaged or altered)."
            }
            Write-Output "Checksum verified."

            $Out = Join-Path $Work "out"
            Expand-Archive -Path $Zip -DestinationPath $Out -Force
            $New = Get-ChildItem -Path $Out -Filter "vayu.exe" -Recurse | Select-Object -First 1
            if (-not $New) { throw "vayu.exe is missing from $Asset." }
            if (-not (Get-ExeVersion $New.FullName)) { throw "The downloaded program does not start on this PC; nothing was changed." }

            New-Item -ItemType Directory -Force -Path $Dir | Out-Null
            Stop-InstalledVayu
            if (Test-Path $Exe) { Copy-Item -Force $Exe "$Exe.previous" }
            Copy-Item -Force $New.FullName $Exe
            Write-Output "Installed vayu $Ver in $Dir"
        } finally {
            Remove-Item -Recurse -Force $Work -ErrorAction SilentlyContinue
        }
    }

    if (-not $UseMise -and -not $NoPath) {
        $Parts = @(Get-UserPathParts)
        if ($Parts -notcontains $Dir) {
            Set-UserPathParts ($Parts + $Dir)
            Write-Output "Added $Dir to your PATH."
        }
        if (($env:Path -split ';') -notcontains $Dir) { $env:Path = "$env:Path;$Dir" }
    }

    # Agent guides, so coding agents on this PC know how to use Vayu. Optional.
    try {
        $RawRoot = "https://raw.githubusercontent.com/$Repo/v$Ver"
        $core = (Invoke-WebRequest -UseBasicParsing -Uri "$RawRoot/SKILL.md").Content -replace '\.agents/vayu-windows/SKILL\.md', '../vayu-windows/SKILL.md'
        $win = (Invoke-WebRequest -UseBasicParsing -Uri "$RawRoot/.agents/vayu-windows/SKILL.md").Content -replace '\.\./\.\./SKILL\.md', '../vayu/SKILL.md'
        foreach ($pair in @(@("vayu", $core), @("vayu-windows", $win))) {
            $d = Join-Path $SkillsDir $pair[0]
            New-Item -ItemType Directory -Force -Path $d | Out-Null
            Set-Content -Path (Join-Path $d "SKILL.md") -Value $pair[1] -Encoding UTF8
        }
    } catch {
        Write-Warning "Could not download the agent guides: $($_.Exception.Message)"
    }

    if (-not $NoDeps) {
        $tools = @()
        if ($WithTools) {
            $tools += @{ Bin = "rg"; Id = "BurntSushi.ripgrep.MSVC" }, @{ Bin = "fd"; Id = "sharkdp.fd" },
                      @{ Bin = "fzf"; Id = "junegunn.fzf" }, @{ Bin = "jq"; Id = "jqlang.jq" }
        }
        foreach ($t in $tools) {
            if (Get-Command $t.Bin -ErrorAction SilentlyContinue) { continue }
            if ($WithTools -and (Get-Command winget -ErrorAction SilentlyContinue)) {
                winget install --id $t.Id -e --accept-source-agreements --accept-package-agreements | Out-Null
                if ($LASTEXITCODE -ne 0) { Write-Warning "winget could not install $($t.Id)." }
            } else {
                Write-Output "Optional: $($t.Bin) is not on PATH. Install with: winget install -e --id $($t.Id)"
            }
        }
    }

    if ($Autostart -and -not $NoService) {
        $bin = if (Test-Path $Exe) { $Exe } else { (Get-Command vayu).Source }
        # Windows has no local socket, so the daemon must listen on this PC's loopback port.
        $cmd = "powershell -NoProfile -WindowStyle Hidden -Command `"Start-Process -WindowStyle Hidden -FilePath '$($bin.Replace("'", "''"))' -ArgumentList 'daemon','start','--tcp','127.0.0.1:7878'`""
        if (-not (Test-Path $RunKey)) { New-Item -Path $RunKey -Force | Out-Null }
        Set-ItemProperty -Path $RunKey -Name $RunName -Value $cmd
        Start-Process -WindowStyle Hidden -FilePath $bin -ArgumentList "daemon", "start", "--tcp", "127.0.0.1:7878"
        Write-Output "Daemon started and set to start when you sign in (127.0.0.1:7878)."
    }

    Write-Output ""
    Write-Output "Done. Open a new terminal, then try: vayu status"
}

Invoke-VayuInstall
