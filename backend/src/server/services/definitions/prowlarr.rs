use crate::server::ports::r#impl::base::PortType;
use crate::server::services::definitions::{ServiceDefinitionFactory, create_service};
use crate::server::services::r#impl::categories::ServiceCategory;
use crate::server::services::r#impl::definitions::DeviceTypeImplication;
use crate::server::services::r#impl::definitions::ServiceDefinition;
use crate::server::services::r#impl::patterns::Pattern;
use crate::server::shared::logos::Logo;

#[derive(Default, Clone, Eq, PartialEq, Hash)]
pub struct Prowlarr;

impl ServiceDefinition for Prowlarr {
    fn name(&self) -> &'static str {
        "Prowlarr"
    }
    fn description(&self) -> &'static str {
        "The Ultimate Indexer Manager."
    }
    fn category(&self) -> ServiceCategory {
        ServiceCategory::Media
    }
    fn device_type(&self) -> DeviceTypeImplication {
        DeviceTypeImplication::Server
    }

    /// Prowlarr listens on 9696 (`ConfigFileProvider.DEFAULT_PORT`) and serves its manifest at
    /// `/Content/manifest.json` without auth, its name filled in from the instance name, which
    /// defaults to `Prowlarr` (`ManifestMapper`, `BuildInfo.AppName`). Prowlarr publishes no image of its
    /// own; its wiki lists the LinuxServer and hotio ones.
    fn discovery_pattern(&self) -> Pattern<'_> {
        Pattern::AnyOf(vec![
            Pattern::ContainerImage(&[
                "lscr.io/linuxserver/prowlarr",
                "linuxserver/prowlarr",
                "ghcr.io/hotio/prowlarr",
            ]),
            Pattern::Endpoint(
                PortType::new_tcp(9696),
                "/Content/manifest.json",
                "Prowlarr",
                None,
            ),
        ])
    }

    fn logo(&self) -> Option<Logo> {
        Some(Logo::Prowlarr)
    }
}

inventory::submit!(ServiceDefinitionFactory::new(create_service::<Prowlarr>));
