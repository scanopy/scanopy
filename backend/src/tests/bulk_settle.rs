//! Bulk confirm and dismiss of unconfirmed hosts, and bulk confirm of assumed subnet ranges,
//! through the real router. Every id is checked before anything is written: a missing id and
//! another tenant's id answer alike, and one id that can't be settled leaves the rest untouched.

use std::net::Ipv4Addr;
use std::sync::Arc;

use cidr::{IpCidr, Ipv4Cidr};
use serde_json::json;
use uuid::Uuid;

use super::self_hosted_licensing::cloud_test_state;
use super::tenant_isolation::{is_ok, post, tenant};
use super::{host, site, subnet};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::config::AppState;
use crate::server::hosts::r#impl::base::Host;
use crate::server::shared::attribution::AttributeSource;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::types::entities::{EntitySource, InferredVia};
use crate::server::subnets::r#impl::base::{Subnet, SubnetCidr, SubnetCidrValue};

pub(super) async fn unconfirmed_host(state: &AppState, site_id: Uuid) -> Host {
    let mut row = host(&site_id);
    row.base.source = EntitySource::Inferred {
        via: InferredVia::Neighbour,
    };
    let stored = state
        .services
        .host_service
        .create(row, AuthenticatedEntity::System)
        .await
        .unwrap();
    assert!(stored.base.source.confirmation().is_unconfirmed());
    stored
}

async fn confirmed_host(state: &AppState, site_id: Uuid) -> Host {
    state
        .services
        .host_service
        .create(host(&site_id), AuthenticatedEntity::System)
        .await
        .unwrap()
}

async fn stored_host(state: &AppState, id: Uuid) -> Host {
    state
        .services
        .host_service
        .get_by_id(&id)
        .await
        .unwrap()
        .unwrap()
}

pub(super) async fn assumed_subnet(state: &AppState, site_id: Uuid, third_octet: u8) -> Subnet {
    let mut row = subnet(&site_id);
    row.base.cidr = SubnetCidr::new(
        SubnetCidrValue(IpCidr::V4(
            Ipv4Cidr::new(Ipv4Addr::new(10, 20, third_octet, 0), 24).unwrap(),
        )),
        AttributeSource::LldpNeighbourAddress,
    );
    row.base.source = EntitySource::Inferred {
        via: InferredVia::ReportedAddress,
    };
    let stored = state
        .services
        .subnet_service
        .create(row, AuthenticatedEntity::System)
        .await
        .unwrap();
    assert!(stored.base.source.confirmation().is_unconfirmed());
    stored
}

async fn stored_subnet(state: &AppState, id: Uuid) -> Subnet {
    state
        .services
        .subnet_service
        .get_by_id(&id)
        .await
        .unwrap()
        .unwrap()
}

/// A site in the caller's organization that the caller has no access to.
async fn out_of_scope_site(state: &Arc<AppState>, organization_id: Uuid) -> Uuid {
    state
        .services
        .site_service
        .create(site(&organization_id), AuthenticatedEntity::System)
        .await
        .unwrap()
        .id
}

#[tokio::test]
async fn bulk_confirm_and_dismiss_settle_every_host_named() {
    let (state, _container) = cloud_test_state().await;
    let mine = tenant(&state, "a@example.com").await;

    let a = unconfirmed_host(&state, mine.site.id).await;
    let b = unconfirmed_host(&state, mine.site.id).await;
    let (status, body) = post(
        mine.addr,
        "/api/v1/hosts/bulk-confirm",
        &json!([a.id, b.id]),
    )
    .await;
    assert!(is_ok(status), "{body}");
    assert_eq!(body["data"].as_array().unwrap().len(), 2);
    for id in [a.id, b.id] {
        let host = stored_host(&state, id).await;
        assert_eq!(host.base.source, EntitySource::Manual);
    }

    let c = unconfirmed_host(&state, mine.site.id).await;
    let d = unconfirmed_host(&state, mine.site.id).await;
    let (status, body) = post(
        mine.addr,
        "/api/v1/hosts/bulk-dismiss",
        &json!([c.id, d.id]),
    )
    .await;
    assert!(is_ok(status), "{body}");
    for id in [c.id, d.id] {
        assert!(stored_host(&state, id).await.dismissed_at.is_some());
    }
}

#[tokio::test]
async fn bulk_settle_answers_a_foreign_host_as_a_missing_one_and_settles_nothing() {
    let (state, _container) = cloud_test_state().await;
    let mine = tenant(&state, "a@example.com").await;
    let theirs = tenant(&state, "b@example.com").await;

    let own = unconfirmed_host(&state, mine.site.id).await;
    let foreign = unconfirmed_host(&state, theirs.site.id).await;
    let unreachable = unconfirmed_host(&state, out_of_scope_site(&state, mine.org.id).await).await;

    for path in ["/api/v1/hosts/bulk-confirm", "/api/v1/hosts/bulk-dismiss"] {
        let (missing_status, missing) =
            post(mine.addr, path, &json!([own.id, Uuid::new_v4()])).await;
        assert_eq!(missing_status, 404, "{missing}");
        for other in [foreign.id, unreachable.id] {
            let (status, body) = post(mine.addr, path, &json!([own.id, other])).await;
            assert_eq!(status, missing_status, "{path}: {body}");
            assert_eq!(body["code"], missing["code"], "{path}: {body}");
        }
    }

    for id in [own.id, foreign.id, unreachable.id] {
        let host = stored_host(&state, id).await;
        assert!(host.base.source.confirmation().is_unconfirmed());
        assert!(host.dismissed_at.is_none());
    }
}

#[tokio::test]
async fn bulk_settle_refuses_a_batch_holding_a_confirmed_host() {
    let (state, _container) = cloud_test_state().await;
    let mine = tenant(&state, "a@example.com").await;

    let pending = unconfirmed_host(&state, mine.site.id).await;
    let settled = confirmed_host(&state, mine.site.id).await;

    for path in ["/api/v1/hosts/bulk-confirm", "/api/v1/hosts/bulk-dismiss"] {
        let (status, body) = post(mine.addr, path, &json!([pending.id, settled.id])).await;
        assert_eq!(status, 400, "{path}: {body}");
    }
    let host = stored_host(&state, pending.id).await;
    assert!(host.base.source.confirmation().is_unconfirmed());
    assert!(host.dismissed_at.is_none());
}

#[tokio::test]
async fn bulk_delete_checks_access_before_confirmation() {
    let (state, _container) = cloud_test_state().await;
    let mine = tenant(&state, "a@example.com").await;
    let theirs = tenant(&state, "b@example.com").await;

    let foreign_unconfirmed = unconfirmed_host(&state, theirs.site.id).await;
    let foreign_confirmed = confirmed_host(&state, theirs.site.id).await;

    let (unconfirmed_status, unconfirmed) = post(
        mine.addr,
        "/api/v1/hosts/bulk-delete",
        &json!([foreign_unconfirmed.id]),
    )
    .await;
    let (confirmed_status, confirmed) = post(
        mine.addr,
        "/api/v1/hosts/bulk-delete",
        &json!([foreign_confirmed.id]),
    )
    .await;
    assert_eq!(
        unconfirmed_status, confirmed_status,
        "{unconfirmed} vs {confirmed}"
    );
    assert_eq!(unconfirmed["data"], confirmed["data"]);
    assert_eq!(unconfirmed["data"]["deleted_count"], 0, "{unconfirmed}");
    for host in [foreign_unconfirmed, foreign_confirmed] {
        stored_host(&state, host.id).await;
    }
}

#[tokio::test]
async fn bulk_confirm_subnets_confirms_assumed_ranges_only_on_the_callers_sites() {
    let (state, _container) = cloud_test_state().await;
    let mine = tenant(&state, "a@example.com").await;
    let theirs = tenant(&state, "b@example.com").await;

    let a = assumed_subnet(&state, mine.site.id, 1).await;
    let b = assumed_subnet(&state, mine.site.id, 2).await;
    let foreign = assumed_subnet(&state, theirs.site.id, 3).await;
    let unreachable = assumed_subnet(&state, out_of_scope_site(&state, mine.org.id).await, 4).await;
    let settled = state
        .services
        .subnet_service
        .create(subnet(&mine.site.id), AuthenticatedEntity::System)
        .await
        .unwrap();

    let path = "/api/v1/subnets/bulk-confirm";
    let (missing_status, missing) = post(mine.addr, path, &json!([a.id, Uuid::new_v4()])).await;
    assert_eq!(missing_status, 404, "{missing}");
    for other in [foreign.id, unreachable.id] {
        let (status, body) = post(mine.addr, path, &json!([a.id, other])).await;
        assert_eq!(status, missing_status, "{body}");
        assert_eq!(body["code"], missing["code"], "{body}");
    }
    let (status, body) = post(mine.addr, path, &json!([a.id, settled.id])).await;
    assert_eq!(status, 400, "{body}");
    for id in [a.id, foreign.id, unreachable.id] {
        assert!(
            stored_subnet(&state, id)
                .await
                .base
                .source
                .confirmation()
                .is_unconfirmed()
        );
    }

    let (status, body) = post(mine.addr, path, &json!([a.id, b.id])).await;
    assert!(is_ok(status), "{body}");
    for id in [a.id, b.id] {
        let subnet = stored_subnet(&state, id).await;
        assert_eq!(subnet.base.source, EntitySource::Manual);
        assert_eq!(subnet.base.cidr.source(), AttributeSource::Manual);
    }
}
