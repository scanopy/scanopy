use crate::server::ports::r#impl::base::PortType;
use crate::server::services::definitions::{ServiceDefinitionFactory, create_service};
use crate::server::services::r#impl::categories::ServiceCategory;
use crate::server::services::r#impl::definitions::DeviceTypeImplication;
use crate::server::services::r#impl::definitions::ServiceDefinition;
use crate::server::services::r#impl::patterns::Pattern;
use crate::server::shared::logos::Logo;

#[derive(Default, Clone, Eq, PartialEq, Hash)]
pub struct Emby;

impl ServiceDefinition for Emby {
    fn name(&self) -> &'static str {
        "Emby"
    }
    fn description(&self) -> &'static str {
        "Personal media server with streaming capabilities"
    }
    fn category(&self) -> ServiceCategory {
        ServiceCategory::Media
    }
    fn device_type(&self) -> DeviceTypeImplication {
        DeviceTypeImplication::Server
    }

    // `RemoteAddresses` is a field Emby sends and Jellyfin, which answers the same path, does not.
    // Emby 4.0 and 4.3 don't send it, and name the product on their start page. 4.10 puts the
    // server's own name there.
    fn discovery_pattern(&self) -> Pattern<'_> {
        Pattern::AnyOf(vec![
            Pattern::Endpoint(
                PortType::new_tcp(8096),
                "/emby/System/Info/Public",
                "\"RemoteAddresses\"",
                None,
            ),
            Pattern::Endpoint(
                PortType::new_tcp(8096),
                "/",
                "name=\"application-name\" content=\"Emby\"",
                None,
            ),
        ])
    }

    fn logo(&self) -> Option<Logo> {
        Some(Logo::Emby)
    }
}

inventory::submit!(ServiceDefinitionFactory::new(create_service::<Emby>));
