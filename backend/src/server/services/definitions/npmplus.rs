use crate::server::ports::r#impl::base::PortType;
use crate::server::services::definitions::{ServiceDefinitionFactory, create_service};
use crate::server::services::r#impl::categories::ServiceCategory;
use crate::server::services::r#impl::definitions::DeviceTypeImplication;
use crate::server::services::r#impl::definitions::ServiceDefinition;
use crate::server::services::r#impl::patterns::Pattern;
use crate::server::shared::logos::Logo;

#[derive(Default, Clone, Eq, PartialEq, Hash)]
pub struct NpmPlus;

impl ServiceDefinition for NpmPlus {
    fn name(&self) -> &'static str {
        "NPMplus"
    }
    fn description(&self) -> &'static str {
        "Fork of Nginx Proxy Manager with HTTP/3, CrowdSec and an HTTPS admin UI"
    }
    fn category(&self) -> ServiceCategory {
        ServiceCategory::ReverseProxy
    }
    fn device_type(&self) -> DeviceTypeImplication {
        DeviceTypeImplication::Server
    }

    /// The admin UI listens on 81 over TLS (`conf.d/npmplus.conf`), redirecting plain HTTP there. The
    /// released UI names the fork in its page title. The development branch drops the static title
    /// and adds a manifest that names it (`frontend/public/manifest.webmanifest`). Nothing it serves
    /// names Nginx Proxy Manager, and that definition excludes this image.
    fn discovery_pattern(&self) -> Pattern<'_> {
        Pattern::AnyOf(vec![
            Pattern::ContainerImage(&["zoeyvid/npmplus", "ghcr.io/zoeyvid/npmplus"]),
            Pattern::Endpoint(PortType::new_tcp(81), "/", "<title>NPMplus</title>", None),
            Pattern::Endpoint(
                PortType::new_tcp(81),
                "/manifest.webmanifest",
                "\"NPMplus\"",
                None,
            ),
        ])
    }

    fn logo(&self) -> Option<Logo> {
        Some(Logo::NpmPlus)
    }
}

inventory::submit!(ServiceDefinitionFactory::new(create_service::<NpmPlus>));
