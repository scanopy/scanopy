//! What an install command was for, as the onboarding events in
//! [`AnalyticsOperation`](super::types::AnalyticsOperation) carry it.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::server::daemons::r#impl::base::DaemonOs;
use crate::server::license::install_artifacts::{InstallMethod, ServerInstallSettings, ServerOs};
use crate::server::license::types::LicenseKeyType;

/// The choices a server install command was built from.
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
}

impl ServerInstallChoices {
    /// The choices an emailed command was built from.
    pub fn from_settings(settings: &ServerInstallSettings, method: InstallMethod) -> Self {
        Self {
            os: settings.os,
            method,
        }
    }

    /// The target these choices install, for the org's key.
    pub fn target(self, key_type: LicenseKeyType) -> InstallCommandTarget {
        InstallCommandTarget::Server {
            key_type,
            choices: self,
        }
    }
}

/// What an install command installs. Both carry the operating system and method; a server adds
/// the key type its command carries.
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
