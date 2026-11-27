use crate::server::ports::r#impl::base::PortType;
use crate::server::services::definitions::{ServiceDefinitionFactory, create_service};
use crate::server::services::r#impl::categories::ServiceCategory;
use crate::server::services::r#impl::definitions::DeviceTypeImplication;
use crate::server::services::r#impl::definitions::ServiceDefinition;
use crate::server::services::r#impl::patterns::Pattern;
use crate::server::shared::logos::Logo;

#[derive(Default, Clone, Eq, PartialEq, Hash)]
pub struct Profilarr;

impl ServiceDefinition for Profilarr {
    fn name(&self) -> &'static str {
        "Profilarr"
    }
    fn description(&self) -> &'static str {
        "Syncs custom formats and quality profiles to Radarr and Sonarr"
    }
    fn category(&self) -> ServiceCategory {
        ServiceCategory::Media
    }
    fn device_type(&self) -> DeviceTypeImplication {
        DeviceTypeImplication::Server
    }

    /// Listens on 6868 (`Dockerfile`), with `<title>Profilarr</title>` rendered server-side
    /// (`src/routes/+layout.svelte`), the login and setup pages included.
    fn discovery_pattern(&self) -> Pattern<'_> {
        Pattern::AnyOf(vec![
            Pattern::ContainerImage(&["ghcr.io/dictionarry-hub/profilarr"]),
            Pattern::Endpoint(
                PortType::new_tcp(6868),
                "/",
                "<title>Profilarr</title>",
                None,
            ),
        ])
    }

    fn logo(&self) -> Option<Logo> {
        Some(Logo::Profilarr)
    }
}

inventory::submit!(ServiceDefinitionFactory::new(create_service::<Profilarr>));
