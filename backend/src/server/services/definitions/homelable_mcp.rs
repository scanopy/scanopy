use crate::server::services::definitions::{ServiceDefinitionFactory, create_service};
use crate::server::services::r#impl::categories::ServiceCategory;
use crate::server::services::r#impl::definitions::DeviceTypeImplication;
use crate::server::services::r#impl::definitions::ServiceDefinition;
use crate::server::services::r#impl::patterns::Pattern;
use crate::server::shared::logos::Logo;

#[derive(Default, Clone, Eq, PartialEq, Hash)]
pub struct HomelableMcp;

impl ServiceDefinition for HomelableMcp {
    fn name(&self) -> &'static str {
        "Homelable MCP"
    }
    fn description(&self) -> &'static str {
        "MCP server that gives AI assistants access to a Homelable inventory"
    }
    fn category(&self) -> ServiceCategory {
        ServiceCategory::Integration
    }
    fn device_type(&self) -> DeviceTypeImplication {
        DeviceTypeImplication::Server
    }

    /// Its own optional container beside the Homelable frontend. Everything but `/health` needs
    /// the API key (`mcp/app/auth.py`), and `/health` answers `{"status":"ok"}` as any app might,
    /// so the image is the only evidence.
    fn discovery_pattern(&self) -> Pattern<'_> {
        Pattern::ContainerImage(&["ghcr.io/pouzor/homelable-mcp"])
    }

    fn logo(&self) -> Option<Logo> {
        Some(Logo::Homelable)
    }
}

inventory::submit!(ServiceDefinitionFactory::new(
    create_service::<HomelableMcp>
));
