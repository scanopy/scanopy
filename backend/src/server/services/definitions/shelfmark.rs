use crate::server::ports::r#impl::base::PortType;
use crate::server::services::definitions::{ServiceDefinitionFactory, create_service};
use crate::server::services::r#impl::categories::ServiceCategory;
use crate::server::services::r#impl::definitions::DeviceTypeImplication;
use crate::server::services::r#impl::definitions::ServiceDefinition;
use crate::server::services::r#impl::patterns::Pattern;
use crate::server::shared::logos::Logo;

#[derive(Default, Clone, Eq, PartialEq, Hash)]
pub struct Shelfmark;

impl ServiceDefinition for Shelfmark {
    fn name(&self) -> &'static str {
        "Shelfmark"
    }
    fn description(&self) -> &'static str {
        "Book and audiobook search and download manager"
    }
    fn category(&self) -> ServiceCategory {
        ServiceCategory::Media
    }
    fn device_type(&self) -> DeviceTypeImplication {
        DeviceTypeImplication::Server
    }

    /// Formerly Calibre-Web-Automated-Book-Downloader. Listens on 8084 (`FLASK_PORT`) with
    /// `<title>Shelfmark</title>` (`src/frontend/index.html`).
    fn discovery_pattern(&self) -> Pattern<'_> {
        Pattern::AnyOf(vec![
            Pattern::ContainerImage(&["ghcr.io/calibrain/shelfmark"]),
            Pattern::Endpoint(
                PortType::new_tcp(8084),
                "/",
                "<title>Shelfmark</title>",
                None,
            ),
        ])
    }

    fn logo(&self) -> Option<Logo> {
        Some(Logo::Shelfmark)
    }
}

inventory::submit!(ServiceDefinitionFactory::new(create_service::<Shelfmark>));
