//! The demo's "Plant" site: the default generated estate.

use super::estate_site::{ScanHistory, add_estate_site, network_snmp_credential};
use super::large_estate::{EstateParams, generate_large_estate, plant_site};
use super::*;
use crate::daemon::discovery::types::warnings::DiscoveryWarning;
use crate::server::credentials::r#impl::mapping::CredentialQueryPayloadDiscriminants;
use crate::server::tags::groups::base::TagGroupType;

/// Adds the Plant site and everything on it to `data`.
pub(super) fn add_plant_site(
    data: &mut DemoData,
    organization_id: Uuid,
    user_id: Uuid,
    use_case: UseCase,
    now: DateTime<Utc>,
) {
    let mut site = plant_site(organization_id, now);
    // The plant is its own client's, from the Client group.
    site.base.tags.extend(
        data.tags
            .iter()
            .find(|t| t.base.name == "Ironbridge Manufacturing")
            .map(|t| t.id),
    );
    let params = EstateParams::default();
    let mut estate = generate_large_estate(&params, &site, now);

    // The one distribution switch whose spanning tree SNMP can't read sits in its row by the
    // Network Tier group's Distribution tag, which a person put on it.
    let tier_group = data
        .tag_groups
        .iter()
        .find(|g| g.base.group_type == TagGroupType::NetworkTier)
        .map(|g| g.id);
    let distribution_tag = data
        .tags
        .iter()
        .find(|t| t.in_group(tier_group) && t.base.name == "Distribution")
        .map(|t| t.id);
    if let (Some(tag), Some(host)) = (
        distribution_tag,
        estate.hosts_with_services.iter_mut().find(|h| {
            h.host.base.name.value().as_str().starts_with("dist-sw-")
                && h.host.base.spanning_tree.is_none()
        }),
    ) {
        host.host.base.tags.push(tag);
    }

    // Plant's one Issue: the first access switch didn't answer SNMP on the last scan, so Home
    // lists it on this site too. The run collected from every other switch and firewall.
    let network_snmp = network_snmp_credential(data);
    let warnings: Vec<DiscoveryWarning> = estate
        .hosts_with_services
        .iter()
        .find(|h| h.host.base.name.value().as_str().starts_with("acc-sw-"))
        .and_then(|h| h.ip_addresses.first())
        .map(|ip| DiscoveryWarning::CredentialTargetNotResponding {
            address: ip.base.ip_address,
            integration: CredentialQueryPayloadDiscriminants::Snmp,
            credential_id: Some(network_snmp),
        })
        .into_iter()
        .collect();
    let history = ScanHistory {
        collected_hosts: (params.switch_count() + params.firewalls - warnings.len()) as u32,
        warnings,
        duration: Duration::minutes(94),
    };
    add_estate_site(data, site, estate, history, user_id, use_case, now);
}
