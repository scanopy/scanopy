//! Finding the stored service each report of a scan is (GH #934).
//!
//! A scan names a service's type anew every time, and the same software can get another type: a
//! definition improved, a page changed, or a person corrected it. The stored service must be found
//! again anyway, or it is replaced and every dependency on it names a service that is gone.
//!
//! The reports of one submission are matched together, because a weaker match may only take a
//! stored service that no report matched better. In order:
//!
//! 1. The type scans last reported it as (`==`).
//! 2. The type a person chose for it, unless another report is already that service on other ports.
//! 3. A placeholder report of a container the host has stored (`stored_container`).
//! 4. The same type in a recreated container (`recreated_container`).
//! 5. The same container under another type.
//! 6. Another type on a port of a service whose type a person chose, outside any container.
//!
//! Without a container and without a person's choice, another type on the same port is other
//! software, and matches nothing.
use std::collections::{HashMap, HashSet};

use uuid::Uuid;

use super::recreated_containers::recreated_container;
use super::stale_ports::stored_container;
use crate::server::services::r#impl::{base::Service, definitions::ServiceDefinitionExt};

/// The stored service `incoming` is, judged on its own by the rules that need no knowledge of the
/// other reports (1, 3 and 4). Services stored earlier in the same submission are found this way.
pub(crate) fn stored_service<'a>(stored: &'a [Service], incoming: &Service) -> Option<&'a Service> {
    let same_type = || stored.iter().filter(|s| *s == incoming);
    same_type()
        .find(|s| s.is_in_same_container(incoming))
        .or_else(|| same_type().next())
        .or_else(|| stored_container(stored, incoming))
        .or_else(|| recreated_container(stored, incoming))
}

/// Which stored service each report is, by the report's id. Reports of new services are left out.
///
/// `reports` name the host's stored rows: its host and site, and its stored port ids.
/// `host_is_same_container` says the host is itself a container and still the one it was stored as.
/// Its services carry no container details of their own.
pub(crate) fn match_reports(
    stored: &[Service],
    reports: &[Service],
    host_is_same_container: bool,
) -> HashMap<Uuid, Uuid> {
    let in_same_container = |a: &Service, b: &Service| {
        a.is_in_same_container(b)
            || host_is_same_container
                && a.base.virtualization_metadata.is_none()
                && b.base.virtualization_metadata.is_none()
    };
    let mut matches: HashMap<Uuid, Uuid> = reports
        .iter()
        .filter_map(|r| Some((r.id, stored_service(stored, r)?.id)))
        .collect();

    // Rule 2.
    for report in unmatched(reports, &matches) {
        let chosen = stored.iter().find(|s| {
            s.is_chosen_type_of(report)
                && reports
                    .iter()
                    .filter(|other| matches.get(&other.id) == Some(&s.id))
                    .all(|other| other.shares_port_with(report))
        });
        if let Some(chosen) = chosen {
            matches.insert(report.id, chosen.id);
        }
    }

    // Rule 5.
    let same_container = |stored: &Service, report: &Service, sole: bool| {
        in_same_container(stored, report)
            && (stored.shares_port_with(report)
                // Ports can't tell them apart when one side has none, so the container must hold
                // nothing else that is unaccounted for.
                || sole
                    && (stored.is_scanned_as_placeholder()
                        || stored.binds_no_port()
                        || report.binds_no_port()))
    };
    match_one_to_one(
        stored,
        reports,
        &mut matches,
        in_same_container,
        same_container,
    );

    // Rule 6.
    let corrected = |stored: &Service, report: &Service, _| {
        stored.base.detected_definition.is_some()
            && stored.base.virtualization_metadata.is_none()
            && !ServiceDefinitionExt::is_generic(&report.base.service_definition)
            && stored.shares_port_with(report)
    };
    match_one_to_one(stored, reports, &mut matches, in_same_container, corrected);

    // The network scan reports a container's published port without container details. It found
    // the same service as the container report it equals.
    let network_reports: Vec<(Uuid, Uuid)> = unmatched(reports, &matches)
        .filter(|r| r.base.virtualization_metadata.is_none())
        .filter_map(|report| {
            let same = |other: &&Service| {
                other.id != report.id
                    && other.base.virtualization_metadata.is_some()
                    && *other == report
            };
            let container = reports
                .iter()
                .filter(same)
                .find(|other| other.shares_port_with(report))
                .or_else(|| reports.iter().find(same))?;
            Some((report.id, *matches.get(&container.id)?))
        })
        .collect();
    matches.extend(network_reports);

    matches
}

fn unmatched<'a>(
    reports: &'a [Service],
    matches: &HashMap<Uuid, Uuid>,
) -> impl Iterator<Item = &'a Service> + use<'a> {
    let matched: HashSet<Uuid> = matches.keys().copied().collect();
    reports.iter().filter(move |r| !matched.contains(&r.id))
}

/// Match the leftover reports to the leftover stored services `same` accepts, where each has only
/// the other. Two candidates on either side prove nothing, and both stay unmatched.
///
/// `same` is also told whether the pair is the only one left in its container.
fn match_one_to_one(
    stored: &[Service],
    reports: &[Service],
    matches: &mut HashMap<Uuid, Uuid>,
    in_same_container: impl Fn(&Service, &Service) -> bool,
    same: impl Fn(&Service, &Service, bool) -> bool,
) {
    // A network report that names a container's old type leaves its service open to the runtime's own
    // report of that container, which knows more. Both are then that service.
    let sees_only_the_port = |report: &Uuid, service: &Uuid| {
        reports
            .iter()
            .any(|r| r.id == *report && r.base.virtualization_metadata.is_none())
            && stored
                .iter()
                .any(|s| s.id == *service && s.base.virtualization_metadata.is_some())
    };
    let taken: HashSet<Uuid> = matches
        .iter()
        .filter(|(report, service)| !sees_only_the_port(report, service))
        .map(|(_, service)| *service)
        .collect();
    let stored: Vec<&Service> = stored
        .iter()
        .filter(|s| {
            !taken.contains(&s.id)
                && s.base.source.is_from_discovery()
                && s.type_can_change_on_rescan()
        })
        .collect();
    let left: Vec<&Service> = unmatched(reports, matches)
        .filter(|r| r.type_can_change_on_rescan())
        .collect();
    // A generic protocol found in a container (its SSH) says less than the service that names it.
    let left: Vec<&Service> = left
        .iter()
        .filter(|r| {
            !ServiceDefinitionExt::is_generic(&r.base.service_definition)
                || r.is_container_placeholder()
                || !left.iter().any(|other| {
                    other.id != r.id
                        && !ServiceDefinitionExt::is_generic(&other.base.service_definition)
                        && in_same_container(other, r)
                })
        })
        .copied()
        .collect();

    let accepts = |s: &Service, r: &Service| {
        let sole = stored
            .iter()
            .all(|other| other.id == s.id || !in_same_container(other, s))
            && left
                .iter()
                .all(|other| other.id == r.id || !in_same_container(other, r));
        s.accepts_type_of(r) && same(s, r, sole)
    };
    let pairs: Vec<(Uuid, Uuid)> = left
        .iter()
        .flat_map(|r| {
            stored
                .iter()
                .filter(|s| accepts(s, r))
                .map(|s| (r.id, s.id))
        })
        .collect();
    for (report, service) in &pairs {
        let only = pairs
            .iter()
            .filter(|(r, s)| r == report || s == service)
            .count()
            == 1;
        if only {
            matches.insert(*report, *service);
        }
    }
}
