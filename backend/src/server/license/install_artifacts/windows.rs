//! The Windows install commands: Windows PowerShell 5.1 or later, run as Administrator. The server
//! binary installs itself as a Windows service with its `install` command
//! ([`crate::server::launch`]), the integrated daemon with its own, and PostgreSQL comes from the
//! EnterpriseDB installer, the build postgresql.org links for Windows.

use super::*;
use crate::server::daemons::r#impl::install_artifacts::DaemonBundleFile;
use crate::server::launch::SERVICE_ID;

/// The server release asset, under the name the install commands run it as.
pub(super) const SERVER_EXE: &str = "scanopy-server-windows-amd64.exe";
const SERVER_EXE_SCARF_URL: &str =
    "https://get.scanopy.net/latest/scanopy-server-windows-amd64.exe";
const SERVER_EXE_GITHUB_URL: &str =
    "https://github.com/scanopy/scanopy/releases/latest/download/scanopy-server-windows-amd64.exe";
/// The `scanopy` CLI, which an air-gapped server installs with from its copied folder.
pub(super) const CLI_EXE: &str = "scanopy.exe";
const CLI_EXE_SCARF_URL: &str = "https://get.scanopy.net/latest/scanopy-windows-amd64.exe";
const CLI_EXE_GITHUB_URL: &str =
    "https://github.com/scanopy/scanopy/releases/latest/download/scanopy-windows-amd64.exe";
/// The EnterpriseDB PostgreSQL 17 installer. EnterpriseDB publishes no `latest` link, so the
/// version is pinned: bump it to the newest 17.x when a release goes out.
pub(super) const POSTGRES_INSTALLER_URL: &str =
    "https://get.enterprisedb.com/postgresql/postgresql-17.12-1-windows-x64.exe";
pub(super) const POSTGRES_INSTALLER: &str = "postgresql-installer.exe";
/// The Windows service the installer registers, which the server's service depends on.
pub(super) const POSTGRES_SERVICE: &str = "postgresql-x64-17";
/// The env file, readable by administrators only. The service runs from its folder, which also
/// holds `server.log` and the daemon bundle.
pub(super) const WINDOWS_ENV_FILE: &str = r"$env:ProgramData\Scanopy\server.env";
const WINDOWS_DATA_DIR: &str = r"$env:ProgramData\Scanopy";
/// The file in the data folder that PostgreSQL's installer reads the superuser's password from. Gone
/// once the database is there.
pub(crate) const POSTGRES_SETUP_FILE: &str = "postgresql-setup";
/// The port other machines reach the server on, which the firewall rule opens.
const SERVER_PORT: u16 = 60072;

/// Runs at the top of every Windows step. PowerShell stops at a failing cmdlet only with
/// `$ErrorActionPreference = 'Stop'`, and a native command's exit code is checked where it runs.
/// Windows PowerShell 5.1 on older Windows Server offers no TLS 1.2 until asked, and GitHub needs it.
const PREAMBLE: &str = r#"# Stop at the first command that fails
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12"#;

/// Each step as one script block. A console that receives a paste line by line keeps reading
/// until the block's closing brace, then runs it whole, so a failure or a `return` stops every
/// line after it. A blank line would end the paste early in a console without PSReadLine, so the
/// scripts have none.
pub(crate) fn in_powershell(script: &str) -> String {
    format!("& {{\n{PREAMBLE}\n{script}\n}}")
}

/// Polls the local server every 5 seconds for up to 3 minutes, then prints the edition and
/// license fields of `/api/config`. 127.0.0.1, because the server listens on IPv4 and `localhost`
/// resolves to IPv6 first on Windows.
const WAIT_AND_VERIFY: &str = r#"# Wait up to 3 minutes for the server to start, then check it runs as "commercial"
foreach ($i in 1..36) { try { Invoke-WebRequest -UseBasicParsing -Uri http://127.0.0.1:60072/api/health | Out-Null; break } catch { Start-Sleep -Seconds 5 } }
[regex]::Matches((Invoke-WebRequest -UseBasicParsing -Uri http://127.0.0.1:60072/api/config).Content, '"(deployment_type|license_status|license_problem)":("[^"]*"|null)') | ForEach-Object Value"#;

/// Opens both install steps. Without elevation the PostgreSQL installer, the ACL-restricted `server.env`
/// and the service registration all fail partway, so stop before anything runs and say why.
const REQUIRE_ADMIN: &str = r#"# Check this PowerShell was opened with Run as administrator
if (-not ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw "This needs Administrator rights. Open PowerShell with Run as administrator, then run the command again." }"#;

/// A 48-character hex secret from the system's cryptographic random source.
const NEW_SECRET: &str = r#"function New-Secret { $bytes = New-Object byte[] 24; [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes); -join ($bytes | ForEach-Object { $_.ToString('x2') }) }"#;

/// Where the installers come from: the internet, or the copied folder.
#[derive(Clone, Copy)]
pub(super) enum Files {
    Online(DownloadSource),
    Copied,
}

/// Installs PostgreSQL 17 as a Windows service and creates the scanopy database and its user,
/// unless an earlier run did, in which case the password it wrote to the env file is kept. The
/// superuser's password stays in the data folder until the database is there, so a run that stopped
/// in between can be repeated. A PostgreSQL 17 this command didn't install leaves no password to
/// keep, so the command stops and asks for the existing-database setup instead.
fn local_database(files: Files, password: &str, kept: bool) -> String {
    let password = quote_powershell(password);
    let kept = if kept { "$true" } else { "$false" };
    let download = match files {
        Files::Online(_) => format!(
            "\n  Invoke-WebRequest -UseBasicParsing -Uri \"{POSTGRES_INSTALLER_URL}\" -OutFile {POSTGRES_INSTALLER}"
        ),
        Files::Copied => String::new(),
    };
    format!(
        r#"# Install PostgreSQL 17 as a Windows service, then create the scanopy database and its user
{NEW_SECRET}
## An earlier run's password, or a new one
$DbPassword = {password}
$Kept = {kept}
$Options = "{WINDOWS_DATA_DIR}\{POSTGRES_SETUP_FILE}"
if (-not (Get-Service {POSTGRES_SERVICE} -ErrorAction SilentlyContinue)) {{
  ## Its password file is there when an earlier run of this command stopped
  if ((Test-Path "$env:ProgramFiles\PostgreSQL\17") -and -not (Test-Path $Options)) {{
    throw "$env:ProgramFiles\PostgreSQL\17 already exists, and this install didn't set it up. To use that PostgreSQL, run the Scanopy setup again with your existing database chosen, and enter its details. If nothing uses it, uninstall PostgreSQL 17, delete that folder, then run this again."
  }}{download}
  $Superuser = New-Secret
  ## In a file, since other users can read a running program's arguments
{}
  Set-Content -Encoding ASCII $Options "superpassword=$Superuser"
  $Setup = New-Object System.Diagnostics.ProcessStartInfo
  $Setup.FileName = (Resolve-Path .\{POSTGRES_INSTALLER}).Path
  $Setup.Arguments = "--mode unattended --unattendedmodeui none --disable-components pgAdmin,stackbuilder --servicename {POSTGRES_SERVICE} --serverport 5432 --optionfile `"$Options`""
  $Setup.UseShellExecute = $false
  ## Over OpenSSH a workgroup machine's USERDOMAIN is WORKGROUP, which the installer can't resolve to an account, so it fails writing its temp files
  if (-not (Get-CimInstance Win32_ComputerSystem).PartOfDomain) {{ $Setup.EnvironmentVariables['USERDOMAIN'] = $env:COMPUTERNAME }}
  $Installer = [System.Diagnostics.Process]::Start($Setup)
  $Installer.WaitForExit()
  if ($Installer.ExitCode -ne 0) {{ throw "The PostgreSQL installer failed with exit code $($Installer.ExitCode)" }}
}} elseif (-not $Kept) {{
  throw "PostgreSQL 17 is already installed on this server. Run the Scanopy setup again with your existing database chosen, and enter its details."
}}
if (Test-Path $Options) {{
  $env:PGPASSWORD = (Get-Content $Options) -replace '^superpassword=', ''
  ## On its input, since other users can read a running command's arguments
  "SELECT 'CREATE ROLE scanopy' WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'scanopy') \gexec", "ALTER ROLE scanopy LOGIN PASSWORD '$DbPassword';", "SELECT 'CREATE DATABASE scanopy OWNER scanopy' WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = 'scanopy') \gexec" | & "$env:ProgramFiles\PostgreSQL\17\bin\psql.exe" -X -U postgres -h localhost -v ON_ERROR_STOP=1
  if ($LASTEXITCODE -ne 0) {{ throw "Creating the scanopy database failed" }}
  Remove-Item Env:PGPASSWORD
  Remove-Item -Force $Options
}}"#,
        private_file(&format!(r"{WINDOWS_DATA_DIR}\{POSTGRES_SETUP_FILE}"))
    )
}

/// [`local_database`], or nothing on a database the install doesn't manage.
fn database_step(settings: &NewSettings, files: Files) -> String {
    settings
        .local_password
        .as_deref()
        .map_or_else(String::new, |password| {
            format!(
                "\n{}",
                local_database(files, password, settings.kept_password)
            )
        })
}

/// Makes an empty file at `path` that only administrators can read.
fn private_file(path: &str) -> String {
    format!(
        r#"if (Test-Path "{path}") {{ Remove-Item -Force "{path}" }}
New-Item -ItemType File "{path}" | Out-Null
icacls "{path}" /inheritance:r /grant:r '*S-1-5-18:F' '*S-1-5-32-544:F' | Out-Null
if ($LASTEXITCODE -ne 0) {{ throw "Restricting {path} to administrators failed" }}"#
    )
}

/// Writes the env file unless the host's stays, then installs the database. In that order, a run that
/// stops during the database leaves a file with its password, and can be repeated.
fn settings_and_database(settings: &NewSettings, files: Files) -> String {
    let write = settings.file.as_ref().map_or_else(String::new, |file| {
        format!("\n{}", write_settings(settings, file).trim_end())
    });
    format!("{write}{}", database_step(settings, files))
}

/// Writes `file`, saving a copy of the file it replaces. It goes to a new file only
/// administrators can read, which then takes the env file's place, so an interrupted write leaves the
/// old one whole.
fn write_settings(settings: &NewSettings, file: &SettingsFile) -> String {
    use base64ct::Encoding;
    let backup = settings
        .backup_suffix
        .as_ref()
        .map_or_else(String::new, |suffix| {
            let copy = format!("{WINDOWS_ENV_FILE}.{suffix}");
            format!(
                "# Save a copy of the earlier settings as {copy}\n{}\nCopy-Item -Force \"{WINDOWS_ENV_FILE}\" \"{copy}\"\n",
                private_file(&copy)
            )
        });
    let new = format!("{WINDOWS_ENV_FILE}.new");
    format!(
        r#"{backup}# Write your settings and license key to {WINDOWS_ENV_FILE}, readable by administrators only
New-Item -ItemType Directory -Force "{WINDOWS_DATA_DIR}" | Out-Null
{}
[IO.File]::WriteAllBytes("{new}", [Convert]::FromBase64String('{}'))
## In one step, which moving over an existing file is not
if (Test-Path "{WINDOWS_ENV_FILE}") {{ [IO.File]::Replace("{new}", "{WINDOWS_ENV_FILE}", [NullString]::Value) }} else {{ Move-Item "{new}" "{WINDOWS_ENV_FILE}" }}
"#,
        private_file(&new),
        base64ct::Base64::encode_string(file.text().as_bytes())
    )
}

/// Installs the server as a service that starts at boot (after PostgreSQL, when it is local), opens
/// its port, waits for the server, and then installs the integrated daemon when chosen, so the daemon
/// finds the server running.
fn configure(settings: &NewSettings, files: Files, daemon: bool) -> String {
    let (find_postgres, depends_on) = match (&settings.local_password, &settings.file) {
        (Some(_), _) => (String::new(), format!(" --depends-on {POSTGRES_SERVICE}")),
        // The host's own file stays, and can name the database an earlier install put here.
        (None, None) => (
            format!(
                "$Depends = @()\nif (Get-Service {POSTGRES_SERVICE} -ErrorAction SilentlyContinue) {{ $Depends = '--depends-on', '{POSTGRES_SERVICE}' }}\n"
            ),
            " @Depends".to_string(),
        ),
        (None, Some(_)) => Default::default(),
    };
    let daemon_exe = DaemonBundleFile::WindowsExe.to_string();
    let daemon_step = match (daemon, files) {
        (false, _) => String::new(),
        (true, Files::Online(source)) => format!(
            "\n# Install the daemon that scans this host's networks, as a Windows service\n{}\n{}",
            source.windows_exe_download(&daemon_exe),
            daemon_install(&daemon_exe)
        ),
        (true, Files::Copied) => format!(
            "\n# Install the copied daemon, which scans this host's networks, as a Windows service\n{}",
            daemon_install(&daemon_exe)
        ),
    };
    format!(
        r#"# Install the server as a Windows service that starts at boot
{find_postgres}.\{SERVER_EXE} install --env-file "{WINDOWS_ENV_FILE}"{depends_on}
if ($LASTEXITCODE -ne 0) {{ throw "Installing the server service failed" }}
# Let other machines reach the server on port {SERVER_PORT}
if (-not (Get-NetFirewallRule -Name {SERVICE_ID} -ErrorAction SilentlyContinue)) {{ New-NetFirewallRule -Name {SERVICE_ID} -DisplayName 'Scanopy Server' -Direction Inbound -Protocol TCP -LocalPort {SERVER_PORT} -Action Allow | Out-Null }}
{WAIT_AND_VERIFY}{daemon_step}"#
    )
}

/// Runs the daemon exe's own `install`, which registers it as a Windows service that waits for
/// the server to provision it, on the port the server dials.
fn daemon_install(daemon_exe: &str) -> String {
    format!(
        ".\\{daemon_exe} install {NATIVE_DAEMON_INSTALL}\nif ($LASTEXITCODE -ne 0) {{ throw \"Installing the daemon service failed\" }}"
    )
}

/// Downloads the server and installs it with its database, from a folder under TEMP. Running it
/// again reuses the folder.
pub(super) fn windows_install(
    settings: &NewSettings,
    source: DownloadSource,
    daemon: bool,
) -> String {
    let database = settings_and_database(settings, Files::Online(source));
    format!(
        r#"{REQUIRE_ADMIN}
# Download the server into a scanopy folder under TEMP
## An administrator PowerShell starts in System32, so the download goes to its own folder.
New-Item -ItemType Directory -Force "$env:TEMP\scanopy" | Out-Null
Set-Location "$env:TEMP\scanopy"
{}{database}
{}"#,
        source.windows_download(SERVER_EXE_SCARF_URL, SERVER_EXE_GITHUB_URL, SERVER_EXE),
        configure(settings, Files::Online(source), daemon)
    )
}

/// Downloads everything the offline install runs into a `scanopy` folder: the server, the
/// PostgreSQL installer for a local database, the integrated daemon, and the daemon bundle for
/// the latest release.
pub(super) fn windows_prepare(source: DownloadSource, daemon: bool, local_db: bool) -> String {
    let postgres = if local_db {
        format!(
            "\nInvoke-WebRequest -UseBasicParsing -Uri \"{POSTGRES_INSTALLER_URL}\" -OutFile {POSTGRES_INSTALLER}"
        )
    } else {
        String::new()
    };
    let daemon_download = if daemon {
        format!(
            "\n{}",
            source.windows_exe_download(&DaemonBundleFile::WindowsExe.to_string())
        )
    } else {
        String::new()
    };
    format!(
        r#"# Download the server and the files it installs with into a scanopy folder
New-Item -ItemType Directory -Force scanopy | Out-Null
Set-Location scanopy
{}{postgres}{daemon_download}
# Download the scanopy CLI the server installs with
{}"#,
        source.windows_download(SERVER_EXE_SCARF_URL, SERVER_EXE_GITHUB_URL, SERVER_EXE),
        source.windows_download(CLI_EXE_SCARF_URL, CLI_EXE_GITHUB_URL, CLI_EXE)
    )
}

/// Installs from the copied folder with no network access: PostgreSQL from its installer, the
/// daemon bundle into the server's folder, then the server and the integrated daemon.
pub(super) fn windows_offline_install(settings: &NewSettings, daemon: bool) -> String {
    let database = settings_and_database(settings, Files::Copied);
    format!(
        r#"{REQUIRE_ADMIN}
# Check this runs inside the scanopy folder you copied over
if (-not (Test-Path .\{SERVER_EXE})) {{ throw "Run this inside the scanopy folder you copied over: cd into it, then run the command again." }}{database}
# Copy the daemon files the server gives daemon hosts, when the download fetched them
New-Item -ItemType Directory -Force "{WINDOWS_DATA_DIR}" | Out-Null
if (Test-Path "{WINDOWS_DATA_DIR}\{DAEMON_BUNDLE_FOLDER}") {{ Remove-Item -Recurse -Force "{WINDOWS_DATA_DIR}\{DAEMON_BUNDLE_FOLDER}" }}
if (Test-Path {DAEMON_BUNDLE_FOLDER}) {{ Copy-Item -Recurse {DAEMON_BUNDLE_FOLDER} "{WINDOWS_DATA_DIR}\{DAEMON_BUNDLE_FOLDER}" }}
{}"#,
        configure(settings, Files::Copied, daemon)
    )
}
