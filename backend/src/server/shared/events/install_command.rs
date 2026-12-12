//! What an install command was for, as the onboarding events in
//! [`AnalyticsOperation`](super::types::AnalyticsOperation) carry it.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::server::daemons::r#impl::base::DaemonOs;
use crate::server::license::install_artifacts::{
    InstallMethod, ServerArch, ServerDistro, ServerInstallSettings, ServerOs,
};
use crate::server::license::types::LicenseKeyType;

/// Which of an install's commands. Only an air-gapped server has a download step.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum InstallCommandStep {
    /// The air-gapped server's download command, run on a machine with internet access.
    Download,
    /// The command that installs and starts the server or daemon.
    Install,
}

/// The choices a server install command was built from. The architecture and distribution are
/// asked only for an air-gapped server, so they are `None` for an online one.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    ToSchema,
)]
pub struct ServerInstallChoices {
    pub os: ServerOs,
    pub method: InstallMethod,
    #[serde(default)]
    pub arch: Option<ServerArch>,
    #[serde(default)]
    pub distro: Option<ServerDistro>,
}

impl ServerInstallChoices {
    /// The choices an emailed command was built from. The settings always carry an architecture
    /// and distribution, placeholders for an online server.
    pub fn from_settings(settings: &ServerInstallSettings, method: InstallMethod) -> Self {
        Self {
            os: settings.os,
            method,
            arch: Some(settings.arch),
            distro: Some(settings.distro),
        }
    }

    /// The target these choices install, for the org's key. The architecture and distribution
    /// are dropped for an online key, where the wizard never asks for them.
    pub fn target(self, key_type: LicenseKeyType) -> InstallCommandTarget {
        let air_gapped = key_type == LicenseKeyType::Offline;
        InstallCommandTarget::Server {
            key_type,
            choices: Self {
                arch: self.arch.filter(|_| air_gapped),
                distro: self.distro.filter(|_| air_gapped),
                ..self
            },
        }
    }
}

/// What an install command installs. Both carry the operating system and method; a server adds
/// the key type its command carries and, for an air-gapped key, the platform.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
)]
#[serde(tag = "type")]
pub enum InstallCommandTarget {
    Server {
        key_type: LicenseKeyType,
        #[serde(flatten)]
        choices: ServerInstallChoices,
    },
    Daemon {
        os: DaemonOs,
        method: InstallMethod,
    },
}
