//! A credential assigned to a daemon's own host, where nothing answered it.
//!
//! The daemon reports the no-answer as a run warning naming an address. Only the server knows
//! that address is the daemon's own machine and which other hosts run the service, so the Setup
//! list turns those warnings into one Issue per credential that says where the device is.

use std::net::IpAddr;

use super::*;

/// A credential assigned to one daemon's own host, by a host assignment or a pending daemon-host
/// target, with what the list needs to tell whether anything answered it there.
#[derive(Debug, Clone)]
pub struct DaemonHostCredential {
    pub id: Uuid,
    pub name: String,
    pub integration: CredentialIntegration,
    pub daemon_id: Uuid,
    pub daemon_host_id: Uuid,
    pub site_id: Uuid,
    /// The daemon host's addresses.
    pub addresses: Vec<IpAddr>,
    /// Other hosts on the site running the integration's service. Empty when no scan finds the
    /// service without a credential.
    pub other_host_ids: Vec<Uuid>,
}

/// The credential and address of a warning that says nothing answered there. A refusal, a TLS
/// failure or a different service all mean something on that machine answered.
fn unanswered_at(warning: &DiscoveryWarning) -> Option<(Uuid, IpAddr)> {
    match warning {
        DiscoveryWarning::CredentialUnreachable(attempt)
        | DiscoveryWarning::CredentialTimedOut(attempt) => {
            Some((attempt.credential_id?, attempt.address))
        }
        DiscoveryWarning::CredentialTargetNotResponding {
            address,
            credential_id,
            ..
        } => Some(((*credential_id)?, *address)),
        _ => None,
    }
}

impl DaemonHostCredential {
    /// Whether `warning`, from a run of `run_daemon_id`, says nothing on this daemon's host
    /// answered this credential. Loopback names the host only in its own daemon's runs.
    fn unanswered_by(&self, run_daemon_id: Uuid, warning: &DiscoveryWarning) -> bool {
        unanswered_at(warning).is_some_and(|(credential_id, address)| {
            credential_id == self.id
                && if address.is_loopback() {
                    run_daemon_id == self.daemon_id
                } else {
                    self.addresses.contains(&address)
                }
        })
    }
}

/// Whether a `CredentialUnansweredOnDaemonHost` item carries this run warning, which then leaves
/// the run's own item.
pub(super) fn covered_by_daemon_host_item(
    ctx: &SetupContext,
    run_daemon_id: Uuid,
    warning: &DiscoveryWarning,
) -> bool {
    ctx.daemon_host_credentials
        .iter()
        .any(|c| c.unanswered_by(run_daemon_id, warning))
}

/// One item per credential that nothing answered on a daemon's host in the latest runs.
pub(super) fn unanswered_daemon_host_items(ctx: &SetupContext) -> Vec<SetupItem> {
    let mut items: Vec<SetupItem> = Vec::new();
    for credential in &ctx.daemon_host_credentials {
        let warnings: Vec<DiscoveryWarning> = ctx
            .run_warnings
            .iter()
            .flat_map(|run| {
                run.warnings
                    .iter()
                    .filter(|w| credential.unanswered_by(run.daemon_id, w))
                    .cloned()
            })
            .collect();
        if warnings.is_empty() {
            continue;
        }
        let existing = items.iter_mut().find(|item| {
            matches!(item, SetupItem::CredentialUnansweredOnDaemonHost { credential_id, .. }
                if *credential_id == credential.id)
        });
        match existing {
            Some(SetupItem::CredentialUnansweredOnDaemonHost {
                daemon_host_ids,
                host_ids,
                site_ids,
                warnings: carried,
                ..
            }) => {
                push_new(daemon_host_ids, [credential.daemon_host_id]);
                push_new(host_ids, credential.other_host_ids.iter().copied());
                push_new(site_ids, [credential.site_id]);
                for warning in warnings {
                    if !carried.contains(&warning) {
                        carried.push(warning);
                    }
                }
            }
            _ => items.push(SetupItem::CredentialUnansweredOnDaemonHost {
                credential_id: credential.id,
                name: credential.name.clone(),
                integration: credential.integration,
                daemon_host_ids: vec![credential.daemon_host_id],
                host_ids: credential.other_host_ids.clone(),
                site_ids: vec![credential.site_id],
                warnings,
            }),
        }
    }
    items
}

fn push_new(into: &mut Vec<Uuid>, ids: impl IntoIterator<Item = Uuid>) {
    for id in ids {
        if !into.contains(&id) {
            into.push(id);
        }
    }
}
