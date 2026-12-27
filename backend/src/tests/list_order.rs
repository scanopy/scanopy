//! Every list the API pages has one fixed order, so a row with the same sort value as others never
//! shows on two pages or on none.
//!
//! Equal values alone don't change the order between two reads, so each test moves rows in the
//! table between them. Postgres can still return them in one order by chance, for example from an
//! index that a moved row keeps its place in, so rows that tie must also come in the order of their
//! ids.

use std::fmt::Display;

use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use super::{
    daemon, dependency, host, list_scope, organization, port, site, test_services, test_state,
    user, vlan,
};
use crate::daemon::discovery::types::base::{DiscoveryPhase, DiscoveryTerminalReason};
use crate::server::{
    credentials::r#impl::{
        base::{Credential, CredentialBase},
        types::CredentialAssignment,
    },
    daemons::r#impl::{api::DiscoveryUpdatePayload, base::Daemon},
    dependencies::{handlers::DependencyFilterQuery, r#impl::base::Dependency},
    discovery::{
        handlers::DiscoveryFilterQuery,
        r#impl::{
            base::{Discovery, DiscoveryBase},
            types::{DiscoveryType, RunType},
        },
    },
    hosts::{
        handlers::{HostFilterQuery, HostOrderField},
        r#impl::base::Host,
    },
    organizations::r#impl::base::Organization,
    ports::r#impl::base::{Port, PortType},
    shared::{
        clock,
        handlers::list::list_page,
        services::traits::CrudService,
        storage::{
            factory::StorageFactory,
            filter::StorableFilter,
            generic::GenericPostgresStorage,
            traits::{Entity, Storable, Storage},
        },
    },
    sites::r#impl::Site,
    tags::groups::{
        base::{TagGroup, TagGroupBase, TagGroupType},
        handlers::TagGroupFilterQuery,
    },
    users::{
        r#impl::permissions::UserOrgPermissions,
        members::{Member, MemberFilterQuery, members_page},
    },
    vlans::{handlers::VlanFilterQuery, r#impl::base::Vlan},
};

const PAGE_SIZE: u32 = 10;
const ROWS: u32 = 30;

/// Read a list page by page, rewriting each page's rows after reading it, which moves them behind
/// the others in the table. Every id in `rows` must come back once, and in id order, since `rows`
/// tie.
async fn assert_each_row_once<T: Entity + Display>(
    storage: &GenericPostgresStorage<T>,
    rows: &[Uuid],
    page_at: impl AsyncFn(u32) -> Vec<Uuid>,
) {
    let mut listed = Vec::new();
    for offset in (0..rows.len() as u32).step_by(PAGE_SIZE as usize) {
        let page = page_at(offset).await;
        for id in &page {
            let mut row = storage.get_by_id(id).await.unwrap().unwrap();
            storage.update(&mut row).await.unwrap();
        }
        listed.extend(page);
    }
    let mut rows = rows.to_vec();
    rows.sort();
    let mut listed_by_id = listed.clone();
    listed_by_id.sort();
    assert_eq!(listed_by_id, rows, "each row once");
    assert_eq!(listed, rows, "rows that tie come in id order");
}

fn discovery(site_id: Uuid, daemon_id: Uuid, name: String, run_type: RunType) -> Discovery {
    Discovery::new(DiscoveryBase {
        name,
        site_id,
        daemon_id,
        discovery_type: DiscoveryType::default(),
        run_type,
        tags: vec![],
    })
}

/// An organization with one site, a host on it and the daemon that runs there.
async fn site_with_daemon(storage: &StorageFactory) -> (Organization, Site, Host, Daemon) {
    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    let s = storage.sites.create(&site(&org.id)).await.unwrap();
    let h = storage.hosts.create(&host(&s.id)).await.unwrap();
    let owner = storage.users.create(&user(&org.id)).await.unwrap();
    let mut d = daemon(&s.id, &h.id);
    d.base.user_id = owner.id;
    storage.daemons.create(&d).await.unwrap();
    (org, s, h, d)
}

/// `ROWS` rows from `new`, all created at `created_at`, and their ids.
async fn create_together<T: Entity + Display>(
    storage: &GenericPostgresStorage<T>,
    created_at: DateTime<Utc>,
    new: impl Fn(u32) -> T,
) -> Vec<Uuid> {
    let mut ids = Vec::new();
    for i in 0..ROWS {
        let mut row = new(i);
        row.set_created_at(created_at);
        ids.push(storage.create(&row).await.unwrap().id());
    }
    ids
}

#[tokio::test]
async fn vlans_with_one_number_on_many_sites_each_list_once() {
    let (storage, state, _container) = test_state().await;
    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    let mut sites = Vec::new();
    let mut vlans = Vec::new();
    for _ in 0..ROWS {
        let s = storage.sites.create(&site(&org.id)).await.unwrap();
        vlans.push(storage.vlans.create(&vlan(&s.id, 10)).await.unwrap().id);
        sites.push(s.id);
    }
    let scope = list_scope(&sites, org.id);

    assert_each_row_once(&storage.vlans, &vlans, async |offset| {
        let query = VlanFilterQuery {
            limit: Some(PAGE_SIZE),
            offset: Some(offset),
            ..Default::default()
        };
        let page = list_page::<Vlan>(&state, &scope, &query).await.unwrap();
        page.data.iter().map(|v| v.id).collect()
    })
    .await;
}

/// Unsorted, grouped by site, by tree and by a tag group, and sorted by a column that is empty on
/// every row and by a tag group no host has a tag from.
#[tokio::test]
async fn hosts_created_together_each_list_once() {
    let (storage, state, _container) = test_state().await;
    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    let s = storage.sites.create(&site(&org.id)).await.unwrap();
    let hosts = create_together(&storage.hosts, clock::now(), |_| host(&s.id)).await;
    let scope = list_scope(&[s.id], org.id);

    let tag_group = Some(Uuid::new_v4());
    for ordering in [
        HostFilterQuery::default(),
        HostFilterQuery {
            group_by: Some(HostOrderField::SiteId),
            ..Default::default()
        },
        HostFilterQuery {
            group_by: Some(HostOrderField::VirtualizedBy),
            ..Default::default()
        },
        HostFilterQuery {
            order_by: Some(HostOrderField::MacAddress),
            ..Default::default()
        },
        HostFilterQuery {
            group_by_tag_group: tag_group,
            ..Default::default()
        },
        HostFilterQuery {
            order_by_tag_group: tag_group,
            ..Default::default()
        },
    ] {
        assert_each_row_once(&storage.hosts, &hosts, async |offset| {
            let query = HostFilterQuery {
                limit: Some(PAGE_SIZE),
                offset: Some(offset),
                ..ordering.clone()
            };
            let page = list_page::<Host>(&state, &scope, &query).await.unwrap();
            page.data.iter().map(|h| h.id).collect()
        })
        .await;
    }
}

#[tokio::test]
async fn discoveries_created_together_each_list_once() {
    let (storage, state, _container) = test_state().await;
    let (org, s, _, d) = site_with_daemon(&storage).await;
    let scope = list_scope(&[s.id], org.id);
    let discoveries = create_together(&storage.discovery, clock::now(), |i| {
        discovery(s.id, d.id, format!("Scan {i}"), RunType::default())
    })
    .await;
    assert_each_row_once(&storage.discovery, &discoveries, async |offset| {
        let query = DiscoveryFilterQuery {
            limit: Some(PAGE_SIZE),
            offset: Some(offset),
            ..Default::default()
        };
        let page = list_page::<Discovery>(&state, &scope, &query)
            .await
            .unwrap();
        page.data.iter().map(|d| d.id).collect()
    })
    .await;
}

#[tokio::test]
async fn dependencies_created_together_each_list_once() {
    let (storage, state, _container) = test_state().await;
    let (_, s, _, _) = site_with_daemon(&storage).await;
    let dependencies =
        create_together(&storage.dependencies, clock::now(), |_| dependency(&s.id)).await;
    assert_each_row_once(&storage.dependencies, &dependencies, async |offset| {
        let filter = StorableFilter::<Dependency>::new_from_site_ids(&[s.id])
            .limit(PAGE_SIZE)
            .offset(offset);
        let (filter, order) = DependencyFilterQuery::default().apply_ordering(filter);
        let page = state
            .services
            .dependency_service
            .get_paginated_ordered(filter, &order)
            .await
            .unwrap();
        page.items.iter().map(|d| d.id).collect()
    })
    .await;
}

/// Ports list through the generic handler, as interfaces and IP addresses do.
#[tokio::test]
async fn ports_created_together_each_list_once() {
    let (storage, state, _container) = test_state().await;
    let (_, s, h, _) = site_with_daemon(&storage).await;
    let ports = create_together(&storage.ports, clock::now(), |i| {
        let mut p = port(&s.id, &h.id);
        p.base.port_type = PortType::new_tcp(20_000 + i as u16);
        p
    })
    .await;
    assert_each_row_once(&storage.ports, &ports, async |offset| {
        let filter = StorableFilter::<Port>::new_from_site_ids(&[s.id])
            .limit(PAGE_SIZE)
            .offset(offset);
        let page = state
            .services
            .port_service
            .get_paginated(filter)
            .await
            .unwrap();
        page.items.iter().map(|p| p.id).collect()
    })
    .await;
}

/// The members list is paged in code, from rows read whole.
#[tokio::test]
async fn members_created_together_each_list_once() {
    let (storage, state, _container) = test_state().await;
    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    let users = create_together(&storage.users, clock::now(), |i| {
        let mut u = user(&org.id);
        u.base.email = email_address::EmailAddress::new_unchecked(format!("user{i}@porto.example"));
        u.base.permissions = UserOrgPermissions::Owner;
        u
    })
    .await;

    assert_each_row_once(&storage.users, &users, async |offset| {
        let page = members_page(
            &state,
            org.id,
            users[0],
            &UserOrgPermissions::Owner.grants(),
            &MemberFilterQuery {
                limit: Some(PAGE_SIZE),
                offset: Some(offset),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        page.data
            .iter()
            .map(|m| match m {
                Member::User { id, .. } | Member::Invite { id, .. } => *id,
            })
            .collect()
    })
    .await;
}

/// The default order compares names without case, and a name is unique only with it.
#[tokio::test]
async fn tag_groups_whose_names_differ_in_case_keep_one_order() {
    let (storage, state, _container) = test_state().await;
    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    let mut groups = ["Lab", "lab"].map(|name| {
        TagGroup::new(TagGroupBase::new(
            org.id,
            name.to_string(),
            TagGroupType::Custom,
        ))
    });
    groups.sort_by_key(|g| std::cmp::Reverse(g.id));
    for group in &groups {
        storage.tag_groups.create(group).await.unwrap();
    }

    let page = list_page::<TagGroup>(
        &state,
        &list_scope(&[], org.id),
        &TagGroupFilterQuery::default(),
    )
    .await
    .unwrap();
    let listed: Vec<Uuid> = page.data.iter().map(|g| g.id).collect();
    assert_eq!(listed, [groups[1].id, groups[0].id]);
}

/// Rows whose values differ keep the order each list has always had: scans newest first, the
/// others ascending.
#[tokio::test]
async fn rows_with_different_values_keep_their_order() {
    let (storage, state, _container) = test_state().await;
    let (org, s, h, d) = site_with_daemon(&storage).await;
    let scope = list_scope(&[s.id], org.id);

    let start = clock::now();
    let (mut vlans, mut hosts, mut scans, mut dependencies) = (
        vec![Uuid::nil(); 10],
        vec![Uuid::nil(); 10],
        vec![Uuid::nil(); 10],
        vec![Uuid::nil(); 10],
    );
    for step in 0..10 {
        // Created out of order, so the order the rows were written in would show.
        let place = step * 7 % 10;
        let created_at = start + Duration::minutes(place as i64);
        vlans[place] = storage
            .vlans
            .create(&vlan(&s.id, 10 + place as u16))
            .await
            .unwrap()
            .id;
        let mut row = host(&s.id);
        row.created_at = created_at;
        hosts[place] = storage.hosts.create(&row).await.unwrap().id;
        let mut row = discovery(s.id, d.id, format!("Scan {place}"), RunType::default());
        row.created_at = created_at;
        scans[9 - place] = storage.discovery.create(&row).await.unwrap().id;
        let mut row = dependency(&s.id);
        row.created_at = created_at;
        dependencies[place] = storage.dependencies.create(&row).await.unwrap().id;
    }
    // The daemon's own host was created before the others.
    hosts.insert(0, h.id);

    let page = list_page::<Vlan>(&state, &scope, &VlanFilterQuery::default())
        .await
        .unwrap();
    assert_eq!(page.data.iter().map(|v| v.id).collect::<Vec<_>>(), vlans);

    let page = list_page::<Host>(&state, &scope, &HostFilterQuery::default())
        .await
        .unwrap();
    assert_eq!(page.data.iter().map(|h| h.id).collect::<Vec<_>>(), hosts);

    let page = list_page::<Discovery>(&state, &scope, &DiscoveryFilterQuery::default())
        .await
        .unwrap();
    assert_eq!(page.data.iter().map(|d| d.id).collect::<Vec<_>>(), scans);

    let filter = StorableFilter::<Dependency>::new_from_site_ids(&[s.id]);
    let (filter, order) = DependencyFilterQuery::default().apply_ordering(filter);
    let page = state
        .services
        .dependency_service
        .get_paginated_ordered(filter, &order)
        .await
        .unwrap();
    assert_eq!(
        page.items.iter().map(|d| d.id).collect::<Vec<_>>(),
        dependencies
    );
}

/// The Issues list is paged in code from these, so they come in one order on every read.
#[tokio::test]
async fn daemon_host_credentials_follow_the_daemons() {
    let (storage, services, _container) = test_services().await;
    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    let s = storage.sites.create(&site(&org.id)).await.unwrap();
    let owner = storage.users.create(&user(&org.id)).await.unwrap();
    let start = clock::now();
    let mut expected = Vec::new();
    for i in 0..8 {
        let h = storage.hosts.create(&host(&s.id)).await.unwrap();
        let mut d = daemon(&s.id, &h.id);
        d.base.user_id = owner.id;
        d.created_at = start + Duration::minutes(i);
        storage.daemons.create(&d).await.unwrap();
        let credential = Credential::new(CredentialBase {
            organization_id: org.id,
            name: format!("Switch {i}"),
            ..Default::default()
        });
        storage.credentials.create(&credential).await.unwrap();
        services
            .credential_service
            .set_host_credentials(
                &h.id,
                &[CredentialAssignment {
                    credential_id: credential.id,
                    ip_address_ids: None,
                }],
            )
            .await
            .unwrap();
        expected.push((d.id, credential.id));
    }

    let ctx = services.issue_service.gather(&org, None).await.unwrap();
    let listed: Vec<(Uuid, Uuid)> = ctx
        .daemon_host_credentials
        .iter()
        .map(|c| (c.daemon_id, c.id))
        .collect();
    assert_eq!(listed, expected);
}

/// The Issues list is paged in code from these too. Runs can end at the same moment.
#[tokio::test]
async fn failed_scans_that_ended_together_keep_one_order() {
    let (storage, services, _container) = test_services().await;
    let (_, s, _, d) = site_with_daemon(&storage).await;

    let ended = clock::now();
    for i in 0..8 {
        let scan = discovery(s.id, d.id, format!("Scan {i}"), RunType::default());
        storage.discovery.create(&scan).await.unwrap();
        let mut results =
            DiscoveryUpdatePayload::new(Uuid::new_v4(), d.id, s.id, DiscoveryType::default(), None);
        results.phase = DiscoveryPhase::Failed;
        results.reason = Some(DiscoveryTerminalReason::DaemonReportedFailure);
        results.discovery_id = Some(scan.id);
        let mut run = discovery(
            s.id,
            d.id,
            scan.base.name.clone(),
            RunType::Historical {
                results: Box::new(results),
            },
        );
        run.updated_at = ended;
        storage.discovery.create(&run).await.unwrap();
    }
    let failed_runs = async || -> Vec<Uuid> {
        services
            .discovery_service
            .latest_failed_scans_per_daemon(&[d.id])
            .await
            .unwrap()
            .iter()
            .map(|run| run.run_id)
            .collect()
    };

    let before = failed_runs().await;
    assert_eq!(before.len(), 8);
    // An update would change `updated_at`, so the first run moves by being written again.
    let first = storage
        .discovery
        .get_by_id(&before[0])
        .await
        .unwrap()
        .unwrap();
    storage.discovery.delete(&first.id).await.unwrap();
    storage.discovery.create(&first).await.unwrap();
    assert_eq!(failed_runs().await, before);
}
