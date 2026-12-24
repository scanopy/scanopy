//! The type scans detect for a service, beside the type a person chose for it (GH #934).
//!
//! `service_definition` is the type every reader shows. `detected_definition` is set only while a
//! person's choice is in effect, and holds what scans last reported, which is how a rescan finds
//! the service again and what "Use detected type" returns to.
use super::{
    base::Service,
    definitions::{DefaultServiceDefinition, ServiceDefinition, ServiceDefinitionExt},
};
use uuid::Uuid;

use crate::server::shared::types::{
    api::ValidationError, entities::EntitySource, guest_state::GuestState,
};

impl Service {
    /// The type scans report for this service, whatever type a person chose.
    pub fn scanned_definition(&self) -> Box<dyn ServiceDefinition> {
        self.base
            .detected_definition
            .as_ref()
            .unwrap_or(&self.base.service_definition)
            .clone()
    }

    /// Whether a person chose this service's type.
    pub fn has_chosen_type(&self) -> bool {
        self.base.detected_definition.is_some()
    }

    /// Whether `report` names the type a person chose for this service, in the same container
    /// where both have one.
    pub fn is_chosen_type_of(&self, report: &Service) -> bool {
        self.has_chosen_type()
            && self.is_same_service_as(self.base.service_definition.clone(), report)
    }

    /// Whether the two run in one container, by the runtime's identity for it: the same container,
    /// or the one its runtime recreated in its place.
    pub fn is_in_same_container(&self, other: &Service) -> bool {
        match (
            &self.base.virtualization_metadata,
            &other.base.virtualization_metadata,
        ) {
            (Some(a), Some(b)) => {
                a.same_runtime(b)
                    && a.container_identity()
                        .same_container(&b.container_identity())
            }
            _ => false,
        }
    }

    fn port_ids(&self) -> impl Iterator<Item = Uuid> {
        self.base.bindings.iter().filter_map(|b| b.port_id())
    }

    pub fn shares_port_with(&self, other: &Service) -> bool {
        self.port_ids()
            .any(|id| other.port_ids().any(|other| other == id))
    }

    pub fn binds_no_port(&self) -> bool {
        self.port_ids().next().is_none()
    }

    /// Whether `claimant` holds this service's container and every port it has there: a second
    /// record of one piece of software, from before a type change kept its record.
    pub fn is_emptied_in_container_by(&self, claimant: &Service) -> bool {
        self.id != claimant.id
            && !self.has_chosen_type()
            && self.type_can_change_on_rescan()
            && claimant.type_can_change_on_rescan()
            && self.accepts_type_of(claimant)
            && !claimant.is_container_placeholder()
            && self.is_in_same_container(claimant)
            && !self.binds_no_port()
            && self
                .port_ids()
                .all(|id| claimant.port_ids().any(|claimed| claimed == id))
    }

    /// Whether a scan can report this service under another type. A runtime or hypervisor owns
    /// what it runs, and Unclaimed Open Ports is what no service claimed.
    pub fn type_can_change_on_rescan(&self) -> bool {
        self.base.service_definition.virtualization_role().is_none()
            && !ServiceDefinitionExt::is_open_ports(&self.base.service_definition)
    }

    /// Whether `report` can be this service under another type. A generic protocol (SSH,
    /// PostgreSQL) only says more than a container nothing identified.
    pub fn accepts_type_of(&self, report: &Service) -> bool {
        report.is_container_placeholder()
            || self.is_container_placeholder()
            || !ServiceDefinitionExt::is_generic(&report.base.service_definition)
    }

    /// Take the type `report` detected, with its match details. Returns whether anything a reader
    /// sees changed.
    ///
    /// A type a person chose stays, and the report only moves the detected one. A name that was
    /// still the old type's default follows the new type.
    pub fn take_scanned_type(&mut self, report: &Service) -> bool {
        let reported = &report.base.service_definition;
        if reported.id() == self.scanned_definition().id() {
            return false;
        }
        if self.has_chosen_type() {
            self.base.detected_definition = Some(reported.clone());
        } else {
            if self.base.name == self.default_name() {
                self.base.name = report.base.name.clone();
            }
            self.base.service_definition = reported.clone();
        }
        self.base.source = report.base.source.clone();
        true
    }

    /// Whether `report`, a running container the scan could not identify, disproves the type stored
    /// for that container: a page that writes the requested path back matched it (GH #933). A
    /// stopped container could not be probed, so it disproves nothing.
    pub fn loses_type_to(&self, report: &Service) -> bool {
        report.is_container_placeholder()
            && !self.is_container_placeholder()
            && report
                .base
                .virtualization_metadata
                .as_ref()
                .is_some_and(|v| v.guest_state() == GuestState::Running)
            && self.is_in_same_container(report)
            && matches!(
                &self.base.source,
                EntitySource::DiscoveryWithMatch { details } if details.reason.rests_on_request_path()
            )
    }

    /// Whether `report`, already matched to this service, says what type it is. A placeholder
    /// report only takes a false type away (`loses_type_to`), and a report without container details sees less of a container than
    /// the runtime's own.
    pub fn takes_type_from(&self, report: &Service) -> bool {
        self.base.source.is_from_discovery()
            && report.base.source.is_from_discovery()
            && self.type_can_change_on_rescan()
            && report.type_can_change_on_rescan()
            && (!report.is_container_placeholder() || self.loses_type_to(report))
            && (report.base.virtualization_metadata.is_some()
                || self.base.virtualization_metadata.is_none())
    }

    /// Whether two merged hosts each stored this one service: the same name and type, shown or
    /// detected. A name that is only its type's own changes with the type a person chose, so two of
    /// those count as the same.
    pub fn is_duplicate_of(&self, other: &Service) -> bool {
        let named_after_type = |s: &Service| s.base.name == s.base.service_definition.name();
        let same_name =
            self.base.name == other.base.name || named_after_type(self) && named_after_type(other);
        same_name
            && (self.base.service_definition.id() == other.base.service_definition.id()
                || self.scanned_definition().id() == other.scanned_definition().id())
    }

    /// The name discovery gives a service of this type (`from_discovery`).
    fn default_name(&self) -> &str {
        let container_name = self
            .base
            .virtualization_metadata
            .as_ref()
            .and_then(|v| v.container_name());
        match container_name {
            Some(name) if ServiceDefinitionExt::is_generic(&self.base.service_definition) => name,
            _ => self.base.service_definition.name(),
        }
    }

    /// Record the type a person's edit of `stored` gives this service. Choosing the detected type
    /// hands the type back to scans, and an unchanged type leaves things as they were.
    ///
    /// Scans never identified Unclaimed Open Ports, so naming one makes it the person's service.
    /// A type this server has no definition for is refused: as a choice, no scan would replace it.
    pub fn record_type_choice(&mut self, stored: &Service) -> Result<(), ValidationError> {
        self.base.detected_definition = stored.base.detected_definition.clone();
        if self.base.service_definition.id() == stored.base.service_definition.id() {
            return Ok(());
        }
        if self.base.service_definition.id() == DefaultServiceDefinition.id() {
            return Err(ValidationError::new(
                "service_definition is not a known service type",
            ));
        }
        if !stored.base.source.is_from_discovery() {
            return Ok(());
        }
        if ServiceDefinitionExt::is_open_ports(&stored.base.service_definition) {
            self.base.source = EntitySource::Manual;
            return Ok(());
        }
        let scanned = stored.scanned_definition();
        self.base.detected_definition =
            (self.base.service_definition.id() != scanned.id()).then_some(scanned);
        Ok(())
    }

    /// Keep the type `stored` has. For a write that carries a copy of the row read earlier, which
    /// may predate a person's choice.
    pub fn keep_type_of(&mut self, stored: &Service) {
        self.base.service_definition = stored.base.service_definition.clone();
        self.base.detected_definition = stored.base.detected_definition.clone();
    }
}
