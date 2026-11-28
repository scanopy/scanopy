use crate::server::ports::r#impl::base::PortType;
use crate::server::services::definitions::{ServiceDefinitionFactory, create_service};
use crate::server::services::r#impl::categories::ServiceCategory;
use crate::server::services::r#impl::definitions::DeviceTypeImplication;
use crate::server::services::r#impl::definitions::ServiceDefinition;
use crate::server::services::r#impl::patterns::Pattern;
use crate::server::shared::logos::Logo;

#[derive(Default, Clone, Eq, PartialEq, Hash)]
pub struct Homelable;

impl ServiceDefinition for Homelable {
    fn name(&self) -> &'static str {
        "Homelable"
    }
    fn description(&self) -> &'static str {
        "Visual map and inventory of a homelab's machines and services"
    }
    fn category(&self) -> ServiceCategory {
        ServiceCategory::Monitoring
    }
    fn device_type(&self) -> DeviceTypeImplication {
        DeviceTypeImplication::Server
    }

    /// The frontend container serves on 80, which the project's compose file publishes as 3000,
    /// with `<title>Homelable</title>` (`frontend/index.html`).
    fn discovery_pattern(&self) -> Pattern<'_> {
        Pattern::AnyOf(vec![
            Pattern::ContainerImage(&[
                "ghcr.io/pouzor/homelable-frontend",
                "ghcr.io/pouzor/homelable-frontend-standalone",
            ]),
            Pattern::Endpoint(PortType::Http, "/", "<title>Homelable</title>", None),
            Pattern::Endpoint(PortType::Http3000, "/", "<title>Homelable</title>", None),
        ])
    }

    fn logo(&self) -> Option<Logo> {
        Some(Logo::Homelable)
    }
}

inventory::submit!(ServiceDefinitionFactory::new(create_service::<Homelable>));
