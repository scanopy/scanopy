use crate::server::services::definitions::{ServiceDefinitionFactory, create_service};
use crate::server::services::r#impl::categories::ServiceCategory;
use crate::server::services::r#impl::definitions::DeviceTypeImplication;
use crate::server::services::r#impl::definitions::ServiceDefinition;
use crate::server::services::r#impl::patterns::Pattern;
use crate::server::shared::logos::Logo;

#[derive(Default, Clone, Eq, PartialEq, Hash)]
pub struct ProfilarrParser;

impl ServiceDefinition for ProfilarrParser {
    fn name(&self) -> &'static str {
        "Profilarr Parser"
    }
    fn description(&self) -> &'static str {
        "Release-name parser Profilarr uses to test custom formats"
    }
    fn category(&self) -> ServiceCategory {
        ServiceCategory::Media
    }
    fn device_type(&self) -> DeviceTypeImplication {
        DeviceTypeImplication::Server
    }

    /// A companion container on Profilarr's internal network, usually with no published port.
    /// Its `/health` answers `{"status":"healthy",...}` (`Endpoints/HealthEndpoints.cs`), which
    /// names nothing, so the image is the only evidence.
    fn discovery_pattern(&self) -> Pattern<'_> {
        Pattern::ContainerImage(&["ghcr.io/dictionarry-hub/profilarr-parser"])
    }

    fn logo(&self) -> Option<Logo> {
        Some(Logo::Profilarr)
    }
}

inventory::submit!(ServiceDefinitionFactory::new(
    create_service::<ProfilarrParser>
));
