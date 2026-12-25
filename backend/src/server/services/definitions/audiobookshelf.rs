use crate::server::ports::r#impl::base::PortType;
use crate::server::services::definitions::{ServiceDefinitionFactory, create_service};
use crate::server::services::r#impl::categories::ServiceCategory;
use crate::server::services::r#impl::definitions::DeviceTypeImplication;
use crate::server::services::r#impl::definitions::ServiceDefinition;
use crate::server::services::r#impl::patterns::Pattern;
use crate::server::shared::logos::Logo;

#[derive(Default, Clone, Eq, PartialEq, Hash)]
pub struct AudioBookShelf;

impl ServiceDefinition for AudioBookShelf {
    fn name(&self) -> &'static str {
        "AudioBookShelf"
    }
    fn description(&self) -> &'static str {
        "Self-hosted audiobook and podcast server."
    }
    fn category(&self) -> ServiceCategory {
        ServiceCategory::Media
    }
    fn device_type(&self) -> DeviceTypeImplication {
        DeviceTypeImplication::Server
    }

    /// `/status` is unauthenticated and names the application in its own body, which a listener
    /// that merely accepts the connection cannot produce. The container listens on 80, and the
    /// install guide publishes it on 13378.
    fn discovery_pattern(&self) -> Pattern<'_> {
        const APP: &str = "\"app\":\"audiobookshelf\"";
        Pattern::AnyOf(vec![
            Pattern::ContainerImage(&["ghcr.io/advplyr/audiobookshelf", "advplyr/audiobookshelf"]),
            Pattern::Endpoint(PortType::new_tcp(13378), "/status", APP, None),
            Pattern::Endpoint(PortType::Http, "/status", APP, None),
        ])
    }

    fn logo(&self) -> Option<Logo> {
        Some(Logo::Audiobookshelf)
    }
}

inventory::submit!(ServiceDefinitionFactory::new(
    create_service::<AudioBookShelf>
));
