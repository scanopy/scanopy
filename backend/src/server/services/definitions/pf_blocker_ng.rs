use crate::server::ports::r#impl::base::PortType;
use crate::server::services::definitions::{ServiceDefinitionFactory, create_service};
use crate::server::services::r#impl::categories::ServiceCategory;
use crate::server::services::r#impl::definitions::DeviceTypeImplication;
use crate::server::services::r#impl::definitions::ServiceDefinition;
use crate::server::services::r#impl::patterns::Pattern;
use crate::server::shared::logos::Logo;

#[derive(Default, Clone, Eq, PartialEq, Hash)]
pub struct PfBlockerNg;

impl ServiceDefinition for PfBlockerNg {
    fn name(&self) -> &'static str {
        "pfBlockerNG"
    }
    fn description(&self) -> &'static str {
        "PfSense package for DNS/IP blocking"
    }
    fn category(&self) -> ServiceCategory {
        ServiceCategory::AdBlock
    }
    fn device_type(&self) -> DeviceTypeImplication {
        DeviceTypeImplication::Server
    }

    // pfSense serves the package's script without a login, and its header names the author.
    // `/pfblockerng` itself is a folder without an index page.
    fn discovery_pattern(&self) -> Pattern<'_> {
        Pattern::AllOf(vec![
            Pattern::AllOf(vec![
                Pattern::Port(PortType::DnsTcp),
                Pattern::Port(PortType::DnsUdp),
            ]),
            Pattern::Endpoint(
                PortType::Http,
                "/pfblockerng/pfBlockerNG.js",
                "BBcan177",
                None,
            ),
        ])
    }

    fn logo(&self) -> Option<Logo> {
        Some(Logo::PfSense)
    }
}

inventory::submit!(ServiceDefinitionFactory::new(create_service::<PfBlockerNg>));
