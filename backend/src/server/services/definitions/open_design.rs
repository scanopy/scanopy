use crate::server::ports::r#impl::base::PortType;
use crate::server::services::definitions::{ServiceDefinitionFactory, create_service};
use crate::server::services::r#impl::categories::ServiceCategory;
use crate::server::services::r#impl::definitions::DeviceTypeImplication;
use crate::server::services::r#impl::definitions::ServiceDefinition;
use crate::server::services::r#impl::patterns::Pattern;
use crate::server::shared::logos::Logo;

#[derive(Default, Clone, Eq, PartialEq, Hash)]
pub struct OpenDesign;

impl ServiceDefinition for OpenDesign {
    fn name(&self) -> &'static str {
        "OpenDesign"
    }
    fn description(&self) -> &'static str {
        "Self-hosted AI design workspace"
    }
    fn category(&self) -> ServiceCategory {
        ServiceCategory::Development
    }
    fn device_type(&self) -> DeviceTypeImplication {
        DeviceTypeImplication::Server
    }

    /// Listens on 7456 (`deploy/Dockerfile`), with the title set in `apps/web/app/layout.tsx`. A
    /// deployment behind HTTP Basic auth hides the page, which leaves the image.
    fn discovery_pattern(&self) -> Pattern<'_> {
        Pattern::AnyOf(vec![
            Pattern::ContainerImage(&["ghcr.io/nexu-io/od"]),
            Pattern::Endpoint(
                PortType::new_tcp(7456),
                "/",
                "<title>OpenDesign</title>",
                None,
            ),
        ])
    }

    fn logo(&self) -> Option<Logo> {
        Some(Logo::OpenDesign)
    }
}

inventory::submit!(ServiceDefinitionFactory::new(create_service::<OpenDesign>));
