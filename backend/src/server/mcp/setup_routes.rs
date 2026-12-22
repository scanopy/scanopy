//! The REST routes `scanopy mcp` calls for its setup tools. An MCP key opens these and no other
//! REST route besides exports (`ApiKeyType::opens`). `scanopy mcp` can call only what this names,
//! so its tools and the key's access can't differ.

use axum::http::Method;
use strum::{EnumIter, IntoEnumIterator};
use uuid::Uuid;

const ID: &str = "{id}";

#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumIter)]
pub enum SetupRoute {
    PreviewServerSetup,
    ChoosePlan,
    CreateLicenseKey,
    ServerInstallCommand,
    Server,
    SaveServerSetup,
    CreateSite,
    CreateCredential,
    ProvisionDaemon,
    Daemon,
    DaemonInstallCommand,
}

impl SetupRoute {
    fn route(self) -> (Method, &'static str) {
        let get = |path| (Method::GET, path);
        let post = |path| (Method::POST, path);
        match self {
            Self::PreviewServerSetup => post("/api/v1/servers/setup/preview"),
            Self::ChoosePlan => post("/api/billing/checkout"),
            Self::CreateLicenseKey => post("/api/v1/licenses/keys"),
            Self::ServerInstallCommand => post("/api/v1/licenses/install-command"),
            Self::Server => get("/api/v1/servers/{id}"),
            Self::SaveServerSetup => post("/api/v1/servers/setup"),
            Self::CreateSite => post("/api/v1/sites"),
            Self::CreateCredential => post("/api/v1/credentials"),
            Self::ProvisionDaemon => post("/api/v1/daemons/provision"),
            Self::Daemon => get("/api/v1/daemons/{id}"),
            Self::DaemonInstallCommand => get("/api/v1/daemons/{id}/install-command"),
        }
    }

    pub fn method(self) -> Method {
        self.route().0
    }

    /// The path to call. `id` fills the route's id, for a route about one record.
    pub fn path(self, id: Option<Uuid>) -> String {
        let (_, path) = self.route();
        match id {
            Some(id) => path.replace(ID, &id.to_string()),
            None => path.to_string(),
        }
    }

    fn matches(self, method: &Method, path: &str) -> bool {
        let (own_method, own_path) = self.route();
        if *method != own_method {
            return false;
        }
        let mut given = path.split('/');
        let every = own_path.split('/').all(|part| match (part, given.next()) {
            (ID, Some(id)) => Uuid::parse_str(id).is_ok(),
            (part, given) => given == Some(part),
        });
        every && given.next().is_none()
    }
}

/// Whether a setup tool calls `path`.
pub fn is_setup(method: &Method, path: &str) -> bool {
    SetupRoute::iter().any(|route| route.matches(method, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setup_route_opens_only_as_the_tools_call_it() {
        let id = Uuid::new_v4();
        for route in SetupRoute::iter() {
            assert!(
                is_setup(&route.method(), &route.path(Some(id))),
                "{route:?}"
            );
            assert!(
                !is_setup(&Method::DELETE, &route.path(Some(id))),
                "{route:?}"
            );
            assert!(!is_setup(&Method::PUT, &route.path(Some(id))), "{route:?}");
        }
        for path in [
            "/api/v1/daemons/provision/x",
            "/api/v1/daemons/provision-eligibility",
            "/api/v1/daemons/x/install-command",
            "/api/v1/licenses/keys/rotate",
            "/api/billing/cancel",
            "/api/v1/sites/bulk-delete",
        ] {
            assert!(!is_setup(&Method::GET, path), "{path}");
            assert!(!is_setup(&Method::POST, path), "{path}");
        }
    }
}
