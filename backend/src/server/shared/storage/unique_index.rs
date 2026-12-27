use std::fmt;

use strum_macros::{EnumString, VariantNames};

/// A unique index of the database, other than a primary key. `Display` is what a person reads when
/// their write breaks it.
///
/// Storage attaches it to the error, so code that expects one violation asks for it:
/// `error.downcast_ref::<UniqueIndex>()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumString, VariantNames)]
pub enum UniqueIndex {
    #[strum(serialize = "api_keys_key_key")]
    ApiKeyValue,
    #[strum(serialize = "idx_api_keys_daemon_id")]
    ApiKeyDaemon,
    #[strum(serialize = "idx_dependency_members_unique_live")]
    DependencyMember,
    #[strum(serialize = "idx_entity_tags_unique_live")]
    EntityTag,
    #[strum(serialize = "idx_interface_neighbor_hosts_natural_key")]
    InterfaceNeighborHost,
    #[strum(serialize = "idx_interface_neighbor_interfaces_natural_key")]
    InterfaceNeighborInterface,
    #[strum(serialize = "idx_interfaces_host_name_live")]
    InterfaceName,
    #[strum(serialize = "idx_ip_addresses_unique_live")]
    IpAddress,
    #[strum(serialize = "idx_ports_unique_live")]
    Port,
    #[strum(serialize = "idx_release_announcements_version")]
    ReleaseAnnouncementVersion,
    #[strum(serialize = "idx_servers_one_installing_per_class")]
    InstallingServer,
    #[strum(serialize = "site_assignments_api_key_scope")]
    ApiKeySiteAssignment,
    #[strum(serialize = "site_assignments_invite_scope")]
    InviteSiteAssignment,
    #[strum(serialize = "site_assignments_user_scope")]
    UserSiteAssignment,
    #[strum(serialize = "idx_subnet_vlans_unique_live")]
    SubnetVlan,
    #[strum(serialize = "idx_tag_groups_org_name")]
    TagGroupName,
    #[strum(serialize = "idx_tag_groups_org_system")]
    SystemTagGroup,
    #[strum(serialize = "idx_tags_org_name_live")]
    TagName,
    #[strum(serialize = "user_api_keys_key_key")]
    UserApiKeyValue,
    #[strum(serialize = "idx_users_email_lower")]
    UserEmail,
    #[strum(serialize = "idx_users_email_unsubscribe_token")]
    UserUnsubscribeToken,
    #[strum(serialize = "idx_users_oidc_provider_subject")]
    UserOidcAccount,
    #[strum(serialize = "idx_vlans_site_number_live")]
    VlanNumber,
}

impl fmt::Display for UniqueIndex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ApiKeyValue | Self::UserApiKeyValue => "This API key already exists",
            Self::ApiKeyDaemon => "This daemon already has an API key",
            Self::DependencyMember => "This service is already in the dependency",
            Self::EntityTag => "This record already has this tag",
            Self::InterfaceNeighborHost => "This interface is already linked to this host",
            Self::InterfaceNeighborInterface => "These interfaces are already linked",
            Self::InterfaceName => "An interface with this name already exists on this host",
            Self::IpAddress => "This IP address already exists on this host",
            Self::Port => "A port with this number and protocol already exists on this host",
            Self::ReleaseAnnouncementVersion => "This version already has an announcement",
            Self::InstallingServer => "A server of this type is already being installed",
            Self::ApiKeySiteAssignment | Self::InviteSiteAssignment | Self::UserSiteAssignment => {
                "This site is already assigned"
            }
            Self::SubnetVlan => "This VLAN is already on this subnet",
            Self::TagGroupName => "A tag group with this name already exists",
            Self::SystemTagGroup => "This system tag group already exists",
            Self::TagName => "A tag with this name already exists",
            Self::UserEmail => "A user with this email already exists",
            Self::UserUnsubscribeToken => "This unsubscribe token already exists",
            Self::UserOidcAccount => {
                "This identity provider account is already linked to another user"
            }
            Self::VlanNumber => "A VLAN with this number already exists on this site",
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use strum::VariantNames;

    use super::*;
    use crate::tests::setup_migrated_test_db;

    /// A migration that adds, renames or drops a unique index has to change the enum too.
    #[tokio::test]
    async fn every_unique_index_has_a_variant_and_every_variant_an_index() {
        let (pool, _url, _container) = setup_migrated_test_db().await;
        let stored: BTreeSet<String> = sqlx::query_scalar(
            "SELECT i.indexrelid::regclass::text FROM pg_index i \
             JOIN pg_class c ON c.oid = i.indrelid \
             WHERE i.indisunique AND NOT i.indisprimary \
             AND c.relnamespace = 'public'::regnamespace",
        )
        .fetch_all(&pool)
        .await
        .unwrap()
        .into_iter()
        .collect();
        let declared: BTreeSet<String> = UniqueIndex::VARIANTS
            .iter()
            .map(|name| name.to_string())
            .collect();
        assert_eq!(declared, stored);
    }
}
