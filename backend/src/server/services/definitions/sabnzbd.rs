use crate::server::ports::r#impl::base::PortType;
use crate::server::services::definitions::{ServiceDefinitionFactory, create_service};
use crate::server::services::r#impl::categories::ServiceCategory;
use crate::server::services::r#impl::definitions::DeviceTypeImplication;
use crate::server::services::r#impl::definitions::ServiceDefinition;
use crate::server::services::r#impl::patterns::Pattern;
use crate::server::shared::logos::Logo;

#[derive(Default, Clone, Eq, PartialEq, Hash)]
pub struct SABnzbd;

impl ServiceDefinition for SABnzbd {
    fn name(&self) -> &'static str {
        "SABnzbd"
    }
    fn description(&self) -> &'static str {
        "A NZB Files Downloader."
    }
    fn category(&self) -> ServiceCategory {
        ServiceCategory::Media
    }
    fn device_type(&self) -> DeviceTypeImplication {
        DeviceTypeImplication::Server
    }

    /// SABnzbd serves no manifest. Its main page (`interfaces/Glitter/templates/main.tmpl`) and
    /// its login page (`interfaces/Config/templates/login/main.tmpl`) both carry the meta tag. Until
    /// a news server is set up, `/` is the Quick-Start Wizard instead, which names itself in its
    /// title. SABnzbd publishes no image of its own; LinuxServer and hotio publish these.
    fn discovery_pattern(&self) -> Pattern<'_> {
        Pattern::AnyOf(vec![
            Pattern::ContainerImage(&[
                "lscr.io/linuxserver/sabnzbd",
                "linuxserver/sabnzbd",
                "ghcr.io/hotio/sabnzbd",
            ]),
            Pattern::Endpoint(
                PortType::Http8080,
                "/",
                "\"apple-mobile-web-app-title\" content=\"SABnzbd\"",
                None,
            ),
            Pattern::Endpoint(
                PortType::Http8080,
                "/",
                "<title>SABnzbd Quick-Start Wizard</title>",
                None,
            ),
        ])
    }

    fn logo(&self) -> Option<Logo> {
        Some(Logo::SabNzbd)
    }
}

inventory::submit!(ServiceDefinitionFactory::new(create_service::<SABnzbd>));
