use crate::server::ports::r#impl::base::PortType;
use crate::server::services::definitions::{ServiceDefinitionFactory, create_service};
use crate::server::services::r#impl::categories::ServiceCategory;
use crate::server::services::r#impl::definitions::DeviceTypeImplication;
use crate::server::services::r#impl::definitions::ServiceDefinition;
use crate::server::services::r#impl::patterns::Pattern;
use crate::server::shared::logos::Logo;

#[derive(Default, Clone, Eq, PartialEq, Hash)]
pub struct Dockhand;

impl ServiceDefinition for Dockhand {
    fn name(&self) -> &'static str {
        "Dockhand"
    }
    fn description(&self) -> &'static str {
        "Web interface for managing Docker containers, stacks and hosts"
    }
    fn category(&self) -> ServiceCategory {
        ServiceCategory::Orchestrator
    }
    fn device_type(&self) -> DeviceTypeImplication {
        DeviceTypeImplication::Server
    }

    /// The app shell's boot script reads the `dockhand-theme` key before the page renders
    /// (`src/app.html`). The title is set client-side, so the served HTML does not carry it.
    fn discovery_pattern(&self) -> Pattern<'_> {
        Pattern::AnyOf(vec![
            Pattern::ContainerImage(&["fnsys/dockhand"]),
            Pattern::Endpoint(PortType::Http3000, "/", "dockhand-theme", None),
        ])
    }

    fn logo(&self) -> Option<Logo> {
        Some(Logo::Dockhand)
    }
}

inventory::submit!(ServiceDefinitionFactory::new(create_service::<Dockhand>));
