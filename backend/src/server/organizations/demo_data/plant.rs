//! The demo's "Plant" site: the default generated estate.

use super::estate_site::{ScanHistory, add_estate_site, network_snmp_credential};
use super::large_estate::{EstateParams, generate_large_estate, plant_site};
use super::*;
use crate::daemon::discovery::types::warnings::DiscoveryWarning;
use crate::server::credentials::r#impl::mapping::CredentialQueryPayloadDiscriminants;
use crate::server::shared::types::{Color, Icon, entities::EntitySource};
use crate::server::tags::groups::base::TagGroupType;
use crate::server::tags::r#impl::base::{Tag, TagBase, TagIcon};

/// Adds the Plant site and everything on it to `data`.
pub(super) fn add_plant_site(
    data: &mut DemoData,
    organization_id: Uuid,
    user_id: Uuid,
    use_case: UseCase,
    now: DateTime<Utc>,
) {
    let site = plant_site(organization_id, now);
    let params = EstateParams::default();
    let mut estate = generate_large_estate(&params, &site, now);

    // The one distribution switch whose spanning tree SNMP can't read sits in its row by the
    // Network Tier group's Distribution tag, which a person put on it.
    let tier_group = data
        .tag_groups
        .iter()
        .find(|g| matches!(g.base.group_type, TagGroupType::NetworkTier { .. }))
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

    // The plant's firewalls sit above the core switches in an Edge tier a person added at the top
    // of the group. Core stays the root tier, so spanning tree still puts the root bridge in the
    // Core row, one below the firewalls.
    if let Some(group_id) = tier_group {
        for tag in data.tags.iter_mut().filter(|t| t.in_group(tier_group)) {
            tag.base.position = tag.base.position.map(|p| p + 1);
        }
        let edge = Tag {
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            base: TagBase {
                name: "Edge".to_string(),
                description: Some(
                    "Firewalls and routers that connect the network to networks outside it"
                        .to_string(),
                ),
                color: Color::Rose,
                organization_id,
                tag_group_id: Some(group_id),
                position: Some(1),
                icon: Some(TagIcon(Icon::BrickWallFire)),
                source: EntitySource::Manual,
            },
        };
        for host in estate
            .hosts_with_services
            .iter_mut()
            .filter(|h| h.host.base.name.value().as_str().starts_with("fw-"))
        {
            host.host.base.tags.push(edge.id);
        }
        data.tags.push(edge);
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
