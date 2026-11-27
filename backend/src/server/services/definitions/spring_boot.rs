use crate::server::ports::r#impl::base::PortType;
use crate::server::services::definitions::stirling_pdf::StirlingPdf;
use crate::server::services::definitions::{ServiceDefinitionFactory, create_service};
use crate::server::services::r#impl::categories::ServiceCategory;
use crate::server::services::r#impl::definitions::DeviceTypeImplication;
use crate::server::services::r#impl::definitions::ServiceDefinition;
use crate::server::services::r#impl::patterns::Pattern;
use crate::server::shared::logos::Logo;

#[derive(Default, Clone, Eq, PartialEq, Hash)]
pub struct SpringBoot;

impl ServiceDefinition for SpringBoot {
    fn name(&self) -> &'static str {
        "Spring Boot"
    }
    fn description(&self) -> &'static str {
        "Java application framework"
    }
    fn category(&self) -> ServiceCategory {
        ServiceCategory::Development
    }
    fn device_type(&self) -> DeviceTypeImplication {
        DeviceTypeImplication::Server
    }
    fn discovery_pattern(&self) -> Pattern<'_> {
        // Stirling PDF is a Spring Boot app and answers the same actuator health endpoint; it has
        // its own definition.
        Pattern::AllOf(vec![
            // Actuator exposes its health endpoint by default, on the app's port or on a separate
            // management port, conventionally 8081. It answers 200 when UP and 503 when DOWN, and a
            // down app is still a Spring Boot app.
            Pattern::AnyOf(
                [PortType::Http8080, PortType::Http8081]
                    .into_iter()
                    .flat_map(|port| {
                        [200..300, 503..504].map(|status| {
                            Pattern::Endpoint(
                                port,
                                "/actuator/health",
                                "\"status\":\"",
                                Some(status),
                            )
                        })
                    })
                    .collect(),
            ),
            Pattern::Not(Box::new(StirlingPdf.discovery_pattern())),
        ])
    }
    fn logo(&self) -> Option<Logo> {
        Some(Logo::Spring)
    }
}

inventory::submit!(ServiceDefinitionFactory::new(create_service::<SpringBoot>));
