//! What a server install needs on its host before it runs, and why.

use super::*;

/// Something the user installs before running a command, which the setup shows as its own step.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    ToSchema,
    strum::EnumIter,
    strum::IntoStaticStr,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum InstallPrerequisite {
    /// Docker with the Compose v2 plugin, to run the server's containers. Compose servers run
    /// Linux, so the name, description and guide are Linux's.
    DockerCompose,
}

impl HasId for InstallPrerequisite {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for InstallPrerequisite {
    fn color(&self) -> Color {
        Color::Blue
    }

    fn icon(&self) -> Icon {
        Icon::Container
    }
}

impl TypeMetadataProvider for InstallPrerequisite {
    fn name(&self) -> &'static str {
        match self {
            Self::DockerCompose => "Docker Engine with the Compose plugin",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::DockerCompose => {
                "Docker's packages for your Linux distribution include the docker compose command."
            }
        }
    }

    fn metadata(&self) -> serde_json::Value {
        serde_json::json!({ "docs_url": "https://docs.docker.com/engine/install/" })
    }
}

/// What a prerequisite is for in one install, which the setup says before how to get it. The same
/// prerequisite serves different ends in different installs, so the reason goes with the use.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    ToSchema,
    strum::EnumIter,
    strum::IntoStaticStr,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum InstallPurpose {
    /// A Compose install runs the server and its database as containers.
    ServerContainers,
}

impl HasId for InstallPurpose {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for InstallPurpose {
    fn color(&self) -> Color {
        Color::Blue
    }

    fn icon(&self) -> Icon {
        Icon::Container
    }
}

impl TypeMetadataProvider for InstallPurpose {
    fn name(&self) -> &'static str {
        match self {
            Self::ServerContainers => "Server containers",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::ServerContainers => "The server and its database run as Compose containers.",
        }
    }
}

/// A prerequisite and what it is for in this install.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct InstallRequirement {
    pub prerequisite: InstallPrerequisite,
    pub purpose: InstallPurpose,
}
