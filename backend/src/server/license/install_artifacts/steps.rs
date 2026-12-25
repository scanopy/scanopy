//! The steps an install script announces as it runs, and what each one's failure means.

use strum::{Display, EnumIter, IntoEnumIterator, IntoStaticStr};

use crate::installer::network::NetworkProblem;
use crate::installer::report::InstallFailure;

/// A step of a server's install script. Its text is the comment the script shows, which
/// `scanopy server install` prints as the step starts. A step that names a file adds it at the end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display, EnumIter, IntoStaticStr)]
pub(crate) enum ScriptStep {
    #[strum(serialize = "Download the compose file into a scanopy folder")]
    DownloadCompose,
    #[strum(serialize = "Use the compose files in the installed server's folder")]
    UseInstalledFolder,
    #[strum(serialize = "Load the saved images for this server's architecture")]
    LoadImages,
    #[strum(serialize = "Use the installed server's folder, with the new daemon files")]
    CopyToInstalledFolder,
    #[strum(serialize = "Start Scanopy")]
    StartCompose,
    #[strum(
        serialize = "Wait up to 3 minutes for the server to start, then check it runs as \"commercial\""
    )]
    WaitForServer,
    #[strum(serialize = "Save a copy of the earlier settings as")]
    SaveEarlierSettings,
    #[strum(serialize = "Write your settings and license key to")]
    WriteSettings,
    #[strum(serialize = "Create the scanopy user and folders")]
    CreateUserAndFolders,
    #[strum(serialize = "Download the server binary for this machine's architecture")]
    DownloadServer,
    #[strum(serialize = "Install PostgreSQL")]
    InstallPostgresql,
    #[strum(serialize = "Install PostgreSQL from the copied packages for this server's OS release")]
    InstallCopiedPostgresql,
    #[strum(serialize = "Start PostgreSQL, then create the scanopy database and its user")]
    CreateDatabase,
    #[strum(
        serialize = "Let the scanopy user log in to PostgreSQL with its password, from this server only"
    )]
    AllowDatabaseLogin,
    #[strum(
        serialize = "Install the copied server binary, and the daemon files it gives daemon hosts when the download fetched them"
    )]
    InstallCopiedServer,
    #[strum(serialize = "Run the server as a systemd service")]
    RegisterSystemdService,
    #[strum(serialize = "Install the daemon that scans this host's networks, as a systemd service")]
    InstallSystemdDaemon,
    #[strum(
        serialize = "Install the copied daemon, which scans this host's networks, as a systemd service"
    )]
    InstallCopiedSystemdDaemon,
    #[strum(serialize = "Check this PowerShell was opened with Run as administrator")]
    CheckAdministrator,
    #[strum(serialize = "Check this runs inside the scanopy folder you copied over")]
    CheckCopiedFolder,
    #[strum(serialize = "Download the server into a scanopy folder under TEMP")]
    DownloadWindowsServer,
    #[strum(
        serialize = "Install PostgreSQL 17 as a Windows service, then create the scanopy database and its user"
    )]
    InstallWindowsPostgresql,
    #[strum(
        serialize = "Copy the daemon files the server gives daemon hosts, when the download fetched them"
    )]
    CopyDaemonFiles,
    #[strum(serialize = "Install the server as a Windows service that starts at boot")]
    RegisterWindowsService,
    #[strum(serialize = "Let other machines reach the server on port")]
    OpenPort,
    #[strum(serialize = "Download the daemon that scans this host's networks")]
    DownloadWindowsDaemon,
    #[strum(serialize = "Install the daemon as a Windows service")]
    InstallWindowsDaemon,
    #[strum(
        serialize = "Install the copied daemon, which scans this host's networks, as a Windows service"
    )]
    InstallCopiedWindowsDaemon,
}

impl ScriptStep {
    /// The step a script announced as `text`. One step's text can start another's, so the longest
    /// that matches is the one.
    pub(crate) fn announced(text: &str) -> Option<Self> {
        let length = |step: &Self| <&'static str>::from(step).len();
        Self::iter()
            .filter(|step| text.starts_with(<&'static str>::from(step)))
            .max_by_key(length)
    }

    /// What the install failed at when the script stopped in this step.
    pub(crate) fn failure(self) -> InstallFailure {
        match self {
            // The script says only that the download failed. curl or PowerShell printed why.
            Self::DownloadCompose
            | Self::UseInstalledFolder
            | Self::DownloadServer
            | Self::DownloadWindowsServer
            | Self::DownloadWindowsDaemon => {
                InstallFailure::DownloadFailed(NetworkProblem::Connect)
            }
            Self::LoadImages
            | Self::CopyToInstalledFolder
            | Self::SaveEarlierSettings
            | Self::WriteSettings
            | Self::CreateUserAndFolders
            | Self::InstallCopiedServer
            | Self::CopyDaemonFiles => InstallFailure::WriteFailed,
            Self::InstallPostgresql
            | Self::InstallCopiedPostgresql
            | Self::CreateDatabase
            | Self::AllowDatabaseLogin
            | Self::InstallWindowsPostgresql => InstallFailure::DatabaseInstallFailed,
            Self::StartCompose
            | Self::RegisterSystemdService
            | Self::RegisterWindowsService
            | Self::OpenPort
            | Self::InstallSystemdDaemon
            | Self::InstallCopiedSystemdDaemon
            | Self::InstallWindowsDaemon
            | Self::InstallCopiedWindowsDaemon => InstallFailure::ServiceRegisterFailed,
            Self::WaitForServer => InstallFailure::Crashed,
            Self::CheckAdministrator => InstallFailure::NotElevated,
            Self::CheckCopiedFolder => InstallFailure::FolderMismatch,
        }
    }
}
