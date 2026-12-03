use crate::server::ports::r#impl::base::PortType;
use crate::server::services::definitions::{ServiceDefinitionFactory, create_service};
use crate::server::services::r#impl::categories::ServiceCategory;
use crate::server::services::r#impl::definitions::DeviceTypeImplication;
use crate::server::services::r#impl::definitions::ServiceDefinition;
use crate::server::services::r#impl::patterns::Pattern;
use crate::server::shared::logos::Logo;

#[derive(Default, Clone, Eq, PartialEq, Hash)]
pub struct StirlingPdf;

impl ServiceDefinition for StirlingPdf {
    fn name(&self) -> &'static str {
        "Stirling PDF"
    }
    fn description(&self) -> &'static str {
        "Self-hosted toolkit for editing, converting and signing PDFs"
    }
    fn category(&self) -> ServiceCategory {
        ServiceCategory::Office
    }
    fn device_type(&self) -> DeviceTypeImplication {
        DeviceTypeImplication::Server
    }

    /// A Spring Boot app, so its actuator answers on 8080 too, and Spring Boot excludes this
    /// pattern. The manifest at `/manifest.json` is public (`RequestUriUtils`) and names the app
    /// (`frontend/public/manifest.json`). The README runs the image from Docker Hub and from the
    /// project's own registry.
    fn discovery_pattern(&self) -> Pattern<'_> {
        Pattern::AnyOf(vec![
            Pattern::ContainerImage(&[
                "stirlingtools/stirling-pdf",
                "docker.stirlingpdf.com/stirlingtools/stirling-pdf",
            ]),
            Pattern::Endpoint(
                PortType::Http8080,
                "/manifest.json",
                "\"Stirling PDF\"",
                None,
            ),
        ])
    }

    fn logo(&self) -> Option<Logo> {
        Some(Logo::StirlingPdf)
    }
}

inventory::submit!(ServiceDefinitionFactory::new(create_service::<StirlingPdf>));
