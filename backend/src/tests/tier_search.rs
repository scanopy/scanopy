//! Global search and the host list find a host by its network tier, the one the host list shows:
//! worked out from the site's links, a tier tag on the host overriding them.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use strum::IntoEnumIterator;
use uuid::Uuid;

use crate::server::{
    auth::middleware::auth::AuthenticatedEntity,
    hosts::{
        handlers::HostFilterQuery,
        r#impl::base::Host,
        r#impl::name::{HostName, HostNameSources},
    },
    interface_neighbors::{r#impl::base::Neighbor, service::DesiredNeighbor},
    interfaces::r#impl::base::{Interface, InterfaceBase},
    search::{
        scope::{SearchQuery, SearchScope},
        service::global_search,
        types::GlobalSearchResponse,
    },
    shared::{
        attribution::AttributeSource,
        entities::{Entity, EntityDiscriminants},
        handlers::list::list_page,
        services::{
            entity_fields::{RelatedSource, ServiceSource},
            factory::ServiceFactory,
            traits::CrudService,
        },
        storage::{
            factory::StorageFactory,
            traits::{Storable, Storage},
        },
        types::entity_field::Hop,
    },
    tags::{
        entity_tags::{EntityTag, EntityTagBase},
        groups::base::TagGroupType,
        r#impl::base::{Tag, TagBase},
    },
    topology::types::views::{TopologyView, ViewLayoutAlgorithm},
    users::r#impl::permissions::UserOrgPermissions,
};

use super::cross_tenant_probe::serve_as;
use super::{access_on, host, list_scope, organization, site, test_state};

/// The organization's Network Tier tags, in row order.
struct Tiers {
    core: Uuid,
    distribution: Uuid,
}

async fn seed_tiers(storage: &StorageFactory, services: &ServiceFactory, org_id: Uuid) -> Tiers {
    let groups = services
        .tag_group_service
        .seed_groups(org_id, &[], AuthenticatedEntity::System)
        .await
        .unwrap();
    let group = groups
        .iter()
        .find(|g| g.base.group_type == TagGroupType::NetworkTier)
        .unwrap();
    let mut ids = Vec::new();
    for (position, name) in ["Core", "Distribution", "Access"].into_iter().enumerate() {
        let tag = Tag::new(TagBase {
            name: name.to_string(),
            organization_id: org_id,
            tag_group_id: Some(group.id),
            position: Some(position as i32 + 1),
            ..Default::default()
        });
        storage.tags.create(&tag).await.unwrap();
        ids.push(tag.id);
    }
    Tiers {
        core: ids[0],
        distribution: ids[1],
    }
}

async fn named_host(storage: &StorageFactory, site_id: Uuid, name: &str) -> Host {
    let mut h = host(&site_id);
    h.base.name = HostName::manual(name.to_string());
    storage.hosts.create(&h).await.unwrap();
    h
}

async fn tag_host(storage: &StorageFactory, host_id: Uuid, tag_id: Uuid) {
    storage
        .entity_tags
        .create(&EntityTag::new(EntityTagBase::new(
            host_id,
            EntityDiscriminants::Host,
            tag_id,
        )))
        .await
        .unwrap();
}

/// Link `a` to `b` with one interface each.
pub(super) async fn link(services: &ServiceFactory, site_id: Uuid, a: Uuid, b: Uuid) {
    let mut ports = Vec::new();
    for host_id in [a, b] {
        let i = Interface::new(InterfaceBase {
            host_id,
            site_id,
            if_index: Some(1),
            ..Default::default()
        });
        services
            .interface_service
            .storage()
            .create(&i)
            .await
            .unwrap();
        ports.push(i.id);
    }
    services
        .interface_neighbor_service
        .reconcile_interface_neighbors(
            site_id,
            ports[0],
            &[DesiredNeighbor {
                neighbor: Neighbor::Interface(ports[1]),
                seen_at: None,
                source: AttributeSource::Unspecified,
            }],
            crate::server::shared::clock::now(),
            None,
        )
        .await
        .unwrap();
}

/// An org whose visible site holds a core switch (tagged Core) linked to a distribution switch
/// (placed by link distance), a host tagged Distribution with no link, and a host with neither;
/// and a hidden site with the same linked pair.
struct Estate {
    tiers: Tiers,
    org_id: Uuid,
    visible: Uuid,
    core: Uuid,
    linked_distribution: Uuid,
    tagged_distribution: Uuid,
    hidden_distribution: Uuid,
}

async fn estate(storage: &StorageFactory, services: &ServiceFactory) -> Estate {
    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    let tiers = seed_tiers(storage, services, org.id).await;
    let visible = site(&org.id);
    storage.sites.create(&visible).await.unwrap();
    let hidden = site(&org.id);
    storage.sites.create(&hidden).await.unwrap();

    let core = named_host(storage, visible.id, "core-sw").await;
    tag_host(storage, core.id, tiers.core).await;
    let linked = named_host(storage, visible.id, "floor-sw").await;
    link(services, visible.id, core.id, linked.id).await;
    let tagged = named_host(storage, visible.id, "lab-sw").await;
    tag_host(storage, tagged.id, tiers.distribution).await;
    named_host(storage, visible.id, "printer").await;

    let hidden_core = named_host(storage, hidden.id, "other-core").await;
    tag_host(storage, hidden_core.id, tiers.core).await;
    let hidden_linked = named_host(storage, hidden.id, "other-floor").await;
    link(services, hidden.id, hidden_core.id, hidden_linked.id).await;

    Estate {
        tiers,
        org_id: org.id,
        visible: visible.id,
        core: core.id,
        linked_distribution: linked.id,
        tagged_distribution: tagged.id,
        hidden_distribution: hidden_linked.id,
    }
}

fn caller(e: &Estate) -> SearchScope {
    let user_id = Uuid::new_v4();
    let permissions = UserOrgPermissions::Owner;
    SearchScope {
        reader: AuthenticatedEntity::User {
            user_id,
            organization_id: e.org_id,
            permissions,
            access: access_on(permissions, &[e.visible]),
            email: "searcher@example.com".parse().unwrap(),
            email_verified: true,
            terms_accepted_at: None,
        },
        organization_id: e.org_id,
        organization_grants: permissions.grants(),
        session_user_id: Some(user_id),
        user_id,
    }
}

fn hosts_found(response: &GlobalSearchResponse) -> (HashSet<Uuid>, u64) {
    let Some(group) = response
        .groups
        .iter()
        .find(|g| g.entity_type == EntityDiscriminants::Host)
    else {
        return (HashSet::new(), 0);
    };
    let ids = group
        .items
        .iter()
        .map(|hit| Entity::from(hit.clone()).id())
        .collect();
    (ids, group.total_count)
}

#[tokio::test]
async fn global_search_finds_hosts_by_tier_name_and_tier_tag() {
    let (storage, state, _container) = test_state().await;
    let services = &state.services;
    let e = estate(&storage, services).await;
    let scope = caller(&e);
    let search = |text: &str, tag_ids: Vec<Uuid>, limit: u32, offset: u32| {
        let scope = scope.clone();
        let query = SearchQuery::new(text, tag_ids, limit, offset);
        async move { hosts_found(&global_search(services, &scope, &query, None).await.unwrap()) }
    };

    // The text matches the tier's name: the linked host link distance placed, not the hidden
    // site's copy, and not the host that only carries the tag (its Network Tier column is empty).
    let (found, total) = search("distribution", vec![], 5, 0).await;
    assert_eq!(found, HashSet::from([e.linked_distribution]));
    assert_eq!(total, 1);
    assert!(!found.contains(&e.hidden_distribution));

    let (found, _) = search("CORE", vec![], 5, 0).await;
    assert_eq!(
        found,
        HashSet::from([e.core]),
        "a tier tag on the host places it"
    );

    // The tag chip: the host in that tier and the host carrying the tag.
    let both = HashSet::from([e.linked_distribution, e.tagged_distribution]);
    let (found, total) = search("", vec![e.tiers.distribution], 5, 0).await;
    assert_eq!(found, both);
    assert_eq!(total, 2);

    // Paged one at a time, the tier matches and the tag matches share one count and never
    // overlap.
    let (first, first_total) = search("", vec![e.tiers.distribution], 1, 0).await;
    let (second, second_total) = search("", vec![e.tiers.distribution], 1, 1).await;
    assert_eq!((first_total, second_total), (2, 2));
    assert!(first.is_disjoint(&second));
    assert_eq!(first.union(&second).copied().collect::<HashSet<_>>(), both);

    // Text and chip together combine as AND.
    let (found, _) = search("floor", vec![e.tiers.distribution], 5, 0).await;
    assert_eq!(found, HashSet::from([e.linked_distribution]));

    // A host with no link and no tier tag is in no tier.
    let (found, _) = search("access", vec![], 5, 0).await;
    assert!(found.is_empty(), "no host sits in the Access row");
}

#[tokio::test]
async fn the_host_list_filters_and_searches_by_tier() {
    let (storage, state, _container) = test_state().await;
    let e = estate(&storage, &state.services).await;
    // The hidden site is asked for too; the caller may only read the visible one.
    let scope = list_scope(&[e.visible], e.org_id);
    let list = |query: HostFilterQuery| {
        let (state, scope) = (&state, &scope);
        async move {
            let page = list_page::<Host>(state, scope, &query).await.unwrap();
            let ids: HashSet<Uuid> = page.data.iter().map(|h| h.id).collect();
            // Every row the filter returns shows the tier it was filtered by.
            (
                ids,
                page.data
                    .into_iter()
                    .map(|h| h.network_tier_tag_id)
                    .collect::<Vec<_>>(),
            )
        }
    };

    let (ids, tiers) = list(HostFilterQuery {
        network_tier_tag_ids: Some(vec![e.tiers.distribution]),
        ..Default::default()
    })
    .await;
    assert_eq!(ids, HashSet::from([e.linked_distribution]));
    assert_eq!(tiers, vec![Some(e.tiers.distribution)]);

    let (ids, _) = list(HostFilterQuery {
        network_tier_tag_ids: Some(vec![e.tiers.core, e.tiers.distribution]),
        ..Default::default()
    })
    .await;
    assert_eq!(ids, HashSet::from([e.core, e.linked_distribution]));

    // A tag that names no tier, or another organization's, matches nothing.
    let (ids, _) = list(HostFilterQuery {
        network_tier_tag_ids: Some(vec![Uuid::new_v4()]),
        ..Default::default()
    })
    .await;
    assert!(ids.is_empty());

    // The list's search reads the Network Tier column too.
    let (ids, _) = list(HostFilterQuery {
        search: Some("distrib".to_string()),
        ..Default::default()
    })
    .await;
    assert_eq!(ids, HashSet::from([e.linked_distribution]));
}

/// The hosts CSV carries both directions of the uplink, and the ZIP builds from the same rows. The
/// list loads alongside them, as the Hosts tab does.
#[tokio::test(flavor = "multi_thread")]
async fn the_hosts_export_carries_upstream_and_downstream_hosts() {
    let (storage, state, _container) = test_state().await;
    let e = estate(&storage, &state.services).await;
    // A dismissed host has no row in the export, so nothing names it either.
    let mut dismissed = named_host(&storage, e.visible, "dismissed-sw").await;
    link(&state.services, e.visible, e.core, dismissed.id).await;
    dismissed.dismissed_at = Some(crate::server::shared::clock::now());
    storage.hosts.update(&mut dismissed).await.unwrap();
    let addr = serve_as(&Arc::new(state), caller(&e).reader).await;
    let get = |path: &str| {
        let url = format!("http://{addr}/api/v1/hosts{path}");
        async move {
            let client = crate::server::shared::outbound::local_client();
            let response = client.build().unwrap().get(url).send().await.unwrap();
            let status = response.status();
            let body = response.bytes().await.unwrap();
            assert!(
                status.is_success(),
                "{status}: {}",
                String::from_utf8_lossy(&body)
            );
            body
        }
    };

    let (csv, _, _) = tokio::join!(get("/export/csv"), get("/export/zip"), get(""));
    let rows: HashMap<String, HashMap<String, String>> = csv::Reader::from_reader(csv.as_ref())
        .deserialize::<HashMap<String, String>>()
        .map(|row| row.unwrap())
        .map(|row| (row["id"].clone(), row))
        .collect();
    let (core, floor) = (e.core.to_string(), e.linked_distribution.to_string());
    assert_eq!(rows[&core]["downstream_hosts"], floor);
    assert_eq!(rows[&floor]["upstream_host_id"], core);
    assert_eq!(rows[&floor]["downstream_hosts"], "");

    // Links are read live, so an export of an earlier moment leaves them out.
    let now = crate::server::shared::clock::now();
    let at = now.to_rfc3339_opts(chrono::SecondsFormat::Micros, true);
    let csv = get(&format!("/export/csv?at={at}")).await;
    let text = String::from_utf8_lossy(&csv);
    assert!(text.contains("floor-sw"), "{text}");
    assert_eq!(text.matches(&core).count(), 1, "only its own row: {text}");
}

/// The map and the host list place the same hosts under the same parents, and neither links
/// through a dismissed host.
#[tokio::test]
async fn the_map_and_the_host_list_place_hosts_alike() {
    let (storage, state, _container) = test_state().await;
    let services = &state.services;
    let e = estate(&storage, services).await;
    let mut dismissed = named_host(&storage, e.visible, "dismissed-sw").await;
    link(services, e.visible, e.core, dismissed.id).await;
    // This switch names the dismissed one as a device, with no port on the far end.
    let behind = named_host(&storage, e.visible, "behind-sw").await;
    let port = Interface::new(InterfaceBase {
        host_id: behind.id,
        site_id: e.visible,
        if_index: Some(2),
        ..Default::default()
    });
    storage.interfaces.create(&port).await.unwrap();
    services
        .interface_neighbor_service
        .reconcile_interface_neighbors(
            e.visible,
            port.id,
            &[DesiredNeighbor {
                neighbor: Neighbor::Host(dismissed.id),
                seen_at: None,
                source: AttributeSource::Unspecified,
            }],
            crate::server::shared::clock::now(),
            None,
        )
        .await
        .unwrap();
    dismissed.dismissed_at = Some(crate::server::shared::clock::now());
    storage.hosts.update(&mut dismissed).await.unwrap();

    let views: Vec<TopologyView> = TopologyView::iter()
        .filter(|v| v.layout_config().algorithm == ViewLayoutAlgorithm::Tiered)
        .collect();
    let map = services
        .topology_service
        .get_topology_render_data(e.visible, None, &views)
        .await
        .unwrap()
        .host_tiers;
    let list = services.host_service.site_tiers([e.visible]).await.unwrap();
    assert_eq!(map, list);
    assert_eq!(
        list.keys().copied().collect::<HashSet<_>>(),
        HashSet::from([e.core, e.linked_distribution])
    );
}

/// Every relation the registry reads child rows through names a column those rows have, unless the
/// rows are supplied with the root. An export runs this same query.
#[tokio::test]
async fn every_child_relation_reads_a_real_column() {
    let (storage, state, _container) = test_state().await;
    let e = estate(&storage, &state.services).await;
    let reader = caller(&e).reader;
    let source = ServiceSource {
        services: &state.services,
        reader: &reader,
        organization_id: e.org_id,
    };
    let mut broken = Vec::new();
    for entity in EntityDiscriminants::iter() {
        for field in entity
            .fields()
            .iter()
            .filter(|f| !f.has_computed_children())
        {
            for hop in field.path {
                let Hop::Children { entity: child, key } = *hop else {
                    continue;
                };
                if let Err(error) = source.by_column(child, key, &[e.core]).await {
                    broken.push(format!("{entity}.{}: {error}", field.id));
                }
            }
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
