use crate::server::ports::r#impl::base::PortType;
use crate::server::services::definitions::{ServiceDefinitionFactory, create_service};
use crate::server::services::r#impl::categories::ServiceCategory;
use crate::server::services::r#impl::definitions::DeviceTypeImplication;
use crate::server::services::r#impl::definitions::ServiceDefinition;
use crate::server::services::r#impl::patterns::Pattern;
use crate::server::shared::logos::Logo;

#[derive(Default, Clone, Eq, PartialEq, Hash)]
pub struct Nagios;

impl ServiceDefinition for Nagios {
    fn name(&self) -> &'static str {
        "Nagios"
    }
    fn description(&self) -> &'static str {
        "Infrastructure monitoring"
    }
    fn category(&self) -> ServiceCategory {
        ServiceCategory::Monitoring
    }
    fn device_type(&self) -> DeviceTypeImplication {
        DeviceTypeImplication::Server
    }
    // The frame that holds the menu. "nagios" is the path itself, and a page that writes the
    // requested address back would match it.
    fn discovery_pattern(&self) -> Pattern<'_> {
        Pattern::Endpoint(
            PortType::Http,
            "/nagios",
            "src=\"side.php\" name=\"side\"",
            None,
        )
    }
    fn is_generic(&self) -> bool {
        true
    }
    fn logo(&self) -> Option<Logo> {
        Some(Logo::Nagios)
    }
}

inventory::submit!(ServiceDefinitionFactory::new(create_service::<Nagios>));
