//! What a server install needs on its host before it runs, and why.

use std::sync::LazyLock;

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
    /// PostgreSQL running on the server, for a Linux the air-gapped download has no packages for.
    Postgresql,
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
        match self {
            Self::DockerCompose => Icon::Container,
            Self::Postgresql => Icon::Database,
        }
    }
}

impl TypeMetadataProvider for InstallPrerequisite {
    fn name(&self) -> &'static str {
        match self {
            Self::DockerCompose => "Docker Engine with the Compose plugin",
            Self::Postgresql => "PostgreSQL",
        }
    }

    fn description(&self) -> &'static str {
        /// Names the releases the download has packages for, so it changes with them.
        static POSTGRESQL: LazyLock<String> = LazyLock::new(|| {
            use strum::IntoEnumIterator;
            let packaged: Vec<_> = ServerDistro::iter().map(|d| d.name()).collect();
            let (last, others) = packaged.split_last().expect("packaged releases");
            format!(
                "The download includes it for {} and {last}, so skip this step on those. On any other Linux, install PostgreSQL's server and contrib packages from your distribution, then start it.",
                others.join(", ")
            )
        });
        match self {
            Self::DockerCompose => {
                "Docker's packages for your Linux distribution include the docker compose command."
            }
            Self::Postgresql => POSTGRESQL.as_str(),
        }
    }

    fn metadata(&self) -> serde_json::Value {
        let (docs_url, docs_label) = match self {
            Self::DockerCompose => (
                "https://docs.docker.com/engine/install/",
                "Docker's install guide",
            ),
            Self::Postgresql => (
                "https://www.postgresql.org/download/linux/",
                "PostgreSQL's install guide",
            ),
        };
        serde_json::json!({ "docs_url": docs_url, "docs_label": docs_label })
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
    /// A binary install keeps its data in PostgreSQL on the same host.
    ServerDatabase,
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
        match self {
            Self::ServerContainers => Icon::Container,
            Self::ServerDatabase => Icon::Database,
        }
    }
}

impl TypeMetadataProvider for InstallPurpose {
    fn name(&self) -> &'static str {
        match self {
            Self::ServerContainers => "Server containers",
            Self::ServerDatabase => "Server database",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::ServerContainers => "The server and its database run as Compose containers.",
            Self::ServerDatabase => "The server keeps its data in PostgreSQL.",
        }
    }
}

/// A prerequisite and what it is for in this install.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct InstallRequirement {
    pub prerequisite: InstallPrerequisite,
    pub purpose: InstallPurpose,
}
