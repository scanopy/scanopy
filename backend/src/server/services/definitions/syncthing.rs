use crate::server::ports::r#impl::base::PortType;
use crate::server::services::definitions::{ServiceDefinitionFactory, create_service};
use crate::server::services::r#impl::categories::ServiceCategory;
use crate::server::services::r#impl::definitions::DeviceTypeImplication;
use crate::server::services::r#impl::definitions::ServiceDefinition;
use crate::server::services::r#impl::patterns::Pattern;
use crate::server::shared::logos::Logo;

#[derive(Default, Clone, Eq, PartialEq, Hash)]
pub struct Syncthing;

impl ServiceDefinition for Syncthing {
    fn name(&self) -> &'static str {
        "Syncthing"
    }
    fn description(&self) -> &'static str {
        "Continuous file synchronization service"
    }
    fn category(&self) -> ServiceCategory {
        ServiceCategory::Backup
    }
    fn device_type(&self) -> DeviceTypeImplication {
        DeviceTypeImplication::Server
    }

    /// The GUI listens on 8384 and serves its page at `/` without auth (`lib/api/api_auth.go`,
    /// `isNoAuthPath`). The page title is filled in by Angular, so the match reads the app's
    /// `ng-app` attribute (`gui/default/index.html`) rather than the bare word. Port 80 stays for
    /// installs that put the GUI there. The sync port, 22000, is bound when open but not required:
    /// a container often publishes only the GUI.
    fn discovery_pattern(&self) -> Pattern<'_> {
        Pattern::AllOf(vec![
            Pattern::AnyOf(vec![
                Pattern::ContainerImage(&["syncthing/syncthing", "lscr.io/linuxserver/syncthing"]),
                Pattern::Endpoint(PortType::new_tcp(8384), "/", "ng-app=\"syncthing\"", None),
                Pattern::Endpoint(PortType::Http, "/", "ng-app=\"syncthing\"", None),
            ]),
            Pattern::Optional(Box::new(Pattern::Port(PortType::new_tcp(22000)))),
        ])
    }

    fn logo(&self) -> Option<Logo> {
        Some(Logo::Syncthing)
    }
}

inventory::submit!(ServiceDefinitionFactory::new(create_service::<Syncthing>));
