# Installs the `scanopy` installer CLI to %ProgramFiles%\Scanopy. Run the command your Scanopy server
# shows, in PowerShell as Administrator:
#   irm https://get.scanopy.net/latest/cli.ps1 | iex
# then `& "$env:ProgramFiles\Scanopy\scanopy.exe" daemon install ...`.
#
# Set $env:SCANOPY_NO_DOWNLOAD_GATEWAY = '1' first to download from GitHub only, skipping
# get.scanopy.net. Commands from a Community Edition server, or a server with the download gateway
# off, do.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$User = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $User.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    # `exit` would close the window of a user who pipes this script into iex.
    throw 'Installing the Scanopy CLI needs administrator rights. Open PowerShell with "Run as administrator" and run the command again.'
}

$Asset = 'scanopy-windows-amd64.exe'
$Sources = @('https://get.scanopy.net/latest', 'https://github.com/scanopy/scanopy/releases/latest/download')
if ($env:SCANOPY_NO_DOWNLOAD_GATEWAY) { $Sources = @($Sources[1]) }

$Tmp = Join-Path ([System.IO.Path]::GetTempPath()) ([System.IO.Path]::GetRandomFileName())
New-Item -ItemType Directory -Path $Tmp | Out-Null
try {
    $Downloaded = $false
    foreach ($Base in $Sources) {
        try {
            # The CLI and the checksums come from one source, so both come from the same release.
            Invoke-WebRequest -Uri "$Base/SHA256SUMS" -OutFile "$Tmp\SHA256SUMS"
            Invoke-WebRequest -Uri "$Base/$Asset" -OutFile "$Tmp\$Asset"
            $Downloaded = $true
            break
        } catch {
            Write-Host "$Base unreachable, trying the next source"
        }
    }
    if (-not $Downloaded) {
        throw "Couldn't download $Asset. Check this host's internet access and proxy, then run the command again."
    }

    $Expected = Get-Content "$Tmp\SHA256SUMS" | ForEach-Object {
        $Parts = $_ -split '\s+', 2
        if ($Parts.Count -eq 2 -and $Parts[1].TrimStart('*') -eq $Asset) { $Parts[0] }
    } | Select-Object -First 1
    $Actual = (Get-FileHash -Algorithm SHA256 "$Tmp\$Asset").Hash
    if (-not $Expected -or $Expected -ne $Actual) {
        throw "$Asset doesn't match the release's checksum. Something on the network altered it. Run the command again."
    }

    $Dest = Join-Path $env:ProgramFiles 'Scanopy'
    New-Item -ItemType Directory -Force -Path $Dest | Out-Null
    Move-Item -Force "$Tmp\$Asset" (Join-Path $Dest 'scanopy.exe')
    Write-Host "Installed scanopy to $Dest\scanopy.exe."
} finally {
    Remove-Item -Recurse -Force $Tmp -ErrorAction SilentlyContinue
}
