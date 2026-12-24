use crate::server::bindings::r#impl::base::{Binding, BindingType};
use crate::server::discovery::r#impl::types::DiscoveryType;
use crate::server::ip_addresses::r#impl::base::IPAddress;
use crate::server::ports::r#impl::base::{Port, PortType};
use crate::server::services::definitions::ServiceDefinitionRegistry;
use crate::server::services::r#impl::definitions::ServiceDefinitionExt;
use crate::server::services::r#impl::definitions::{DefaultServiceDefinition, ServiceDefinition};
use crate::server::services::r#impl::endpoints::{Endpoint, EndpointResponse};
use crate::server::services::r#impl::patterns::{MatchConfidence, MatchReason};
use crate::server::services::r#impl::virtualization::ServiceVirtualization;
use crate::server::shared::entities::ChangeTriggersTopologyStaleness;
use crate::server::shared::events::{
    log::{EntityLog, EventLog, changes_log},
    types::{EventLogLevel, UpdateReason},
};
use crate::server::shared::position::Positioned;
use crate::server::shared::storage::traits::Storable;
use crate::server::shared::types::entities::EntitySource;
use crate::server::subnets::r#impl::base::Subnet;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt::Display;
use std::hash::Hash;
use std::net::IpAddr;
use utoipa::ToSchema;
use uuid::Uuid;
use validator::Validate;

#[derive(Debug, Clone, Serialize, Validate, Deserialize, PartialEq, Eq, Hash, ToSchema)]
pub struct ServiceBase {
    /// The host this entity belongs to.
    pub host_id: Uuid,
    /// The site this entity belongs to.
    pub site_id: Uuid,
    /// Which known software this service is, if identified.
    #[schema(value_type = String)]
    pub service_definition: Box<dyn ServiceDefinition>,
    /// The type scans detect, set only while a person's choice of `service_definition` is in effect.
    /// Setting `service_definition` to this type hands it back to scans.
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::ignored"
    )]
    #[schema(value_type = Option<String>, read_only, required)]
    pub detected_definition: Option<Box<dyn ServiceDefinition>>,
    /// Human-facing name for the service.
    #[validate(length(min = 0, max = 100))]
    pub name: String,
    /// Ports and IP addresses this service is reachable on.
    pub bindings: Vec<Binding>,
    /// Container runtime the service runs in, when it is containerized.
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::deserialize_lenient_option"
    )]
    pub virtualization_metadata: Option<ServiceVirtualization>,
    /// The container runtime service hosting this container — see the note on
    /// `HostBase::virtualization_service_id`.
    #[schema(required)]
    pub virtualization_service_id: Option<Uuid>,
    #[schema(read_only)]
    /// Will be automatically set to Manual for creation through API
    pub source: EntitySource,
    /// Tags assigned to this entity.
    #[serde(default)]
    #[schema(required)]
    pub tags: Vec<Uuid>,
    /// Position of this service in the host's service list (for ordering)
    #[serde(default)]
    #[schema(required)]
    pub position: i32,
}

impl Default for ServiceBase {
    fn default() -> Self {
        Self {
            host_id: Uuid::nil(),
            site_id: Uuid::nil(),
            service_definition: Box::new(DefaultServiceDefinition),
            detected_definition: None,
            name: String::new(),
            bindings: Vec::new(),
            virtualization_metadata: None,
            virtualization_service_id: None,
            source: EntitySource::Unknown,
            tags: Vec::new(),
            position: 0,
        }
    }
}

/// Container details naming the service as its own owner are another container's identity that
/// leaked onto it: dropping them gets a WARN line, whether or not anything else changed.
impl EntityLog for Service {
    fn update_log(&self, before: &Self, id: Uuid, reason: &UpdateReason) -> EventLog {
        let log = changes_log(before, self, id, reason, Self::LOG_IGNORED_PATHS);
        match reason {
            UpdateReason::ServiceContainerDetailsRejected => log.with_line(
                EventLogLevel::Warn,
                format!("Service {}: {}", self.base.name, reason.describe()),
            ),
            _ => log,
        }
    }
}

impl ChangeTriggersTopologyStaleness<Service> for Service {
    fn triggers_staleness(&self, other: Option<Service>) -> bool {
        if let Some(other_service) = other {
            self.base.bindings != other_service.base.bindings
                || self.base.service_definition != other_service.base.service_definition
                || self.base.host_id != other_service.base.host_id
                || self.base.virtualization_metadata != other_service.base.virtualization_metadata
                || self.base.virtualization_service_id
                    != other_service.base.virtualization_service_id
        } else {
            true
        }
    }
}

#[derive(Debug, Clone, Validate, Serialize, Deserialize, Eq, Default, ToSchema)]
#[schema(example = crate::server::shared::types::examples::service)]
pub struct Service {
    /// Server-assigned unique identifier.
    #[serde(default)]
    #[schema(read_only, required)]
    pub id: Uuid,
    /// When this record was first created.
    #[serde(default)]
    #[schema(read_only, required)]
    pub created_at: DateTime<Utc>,
    /// When this record was last modified.
    #[serde(default)]
    #[schema(read_only, required)]
    pub updated_at: DateTime<Utc>,
    /// Start of the interval this revision was current for (SCD2 history).
    #[serde(default)]
    #[schema(read_only)]
    pub valid_from: DateTime<Utc>,
    /// End of the interval this revision was current for. `null` while it is the live revision.
    #[serde(default)]
    #[schema(read_only)]
    pub valid_to: Option<DateTime<Utc>>,
    /// Stable identifier shared by every revision of the same entity across its history.
    #[serde(default)]
    #[schema(read_only)]
    pub lineage_id: Option<Uuid>,
    /// When a discovery last observed this entity.
    #[serde(default)]
    #[schema(read_only)]
    pub last_seen_at: DateTime<Utc>,
    /// The most recent discovery that observed this entity.
    #[serde(default)]
    #[schema(read_only)]
    pub last_discovery_id: Option<Uuid>,
    /// The discovery that first observed this entity.
    #[serde(default)]
    #[schema(read_only)]
    pub first_discovery_id: Option<Uuid>,
    #[serde(flatten)]
    #[validate(nested)]
    pub base: ServiceBase,
}

#[derive(Debug, Clone)]
pub struct DiscoverySessionServiceMatchParams<'a> {
    pub host_id: &'a Uuid,
    pub gateway_ips: &'a [IpAddr],
    pub daemon_id: &'a Uuid,
    pub site_id: &'a Uuid,
    pub discovery_type: &'a DiscoveryType,
    pub baseline_params: &'a ServiceMatchBaselineParams<'a>,
    pub service_params: ServiceMatchServiceParams<'a>,
}

#[derive(Debug, Clone)]
pub struct ServiceMatchBaselineParams<'a> {
    pub subnet: &'a Subnet,
    pub ip_address: &'a IPAddress,
    pub all_ports: &'a Vec<PortType>,
    pub endpoint_responses: &'a Vec<EndpointResponse>,
    pub virtualization_metadata: &'a Option<ServiceVirtualization>,
    /// The container runtime service hosting whatever is matched here.
    pub virtualization_service_id: Option<Uuid>,
    pub client_responses: &'a std::collections::HashMap<
        crate::server::services::r#impl::patterns::ClientProbe,
        Vec<PortType>,
    >,
    /// Set when this host came from a management controller's device inventory rather than
    /// from a direct network probe. Read by [`Pattern::ManagedDeviceType`].
    pub managed_device: &'a Option<crate::server::services::r#impl::patterns::ManagedDevice>,
    /// Set when the mDNS browse reached this host's broadcast domain and it answered. Read by
    /// [`Pattern::DnsSdService`]. `None` on every path that cannot see multicast — a routed
    /// subnet, a container on bridge networking, or a host discovered by an integration rather
    /// than by a link-local sweep.
    pub dns_sd: &'a Option<crate::daemon::discovery::service::network::mdns::DnsSdHost>,
    /// The certificates the host's open TCP ports presented. Read by
    /// [`Pattern::CertificateIssuer`]. Empty on every path that did not scan the host's ports
    /// itself.
    pub certificates: &'a [crate::daemon::utils::app_probe::tls::PortCertificate],
    /// What Recog read in each string the host's ports emitted: headers, titles, cookies,
    /// favicons, certificates. Read by [`Pattern::Recog`]. Empty on every path that did not scan
    /// the host's ports itself.
    ///
    /// [`Pattern::Recog`]: crate::server::services::r#impl::patterns::Pattern::Recog
    pub fingerprints:
        &'a [crate::daemon::discovery::service::network::emitted_os::PortFingerprint],
    /// The image reference the container runtime reported for the container being matched. Read
    /// by [`Pattern::ContainerImage`]. Set on the container scan's own paths, including a LAN
    /// container host, which carries no `virtualization_metadata`; `None` everywhere else.
    ///
    /// [`Pattern::ContainerImage`]: crate::server::services::r#impl::patterns::Pattern::ContainerImage
    pub container_image: Option<&'a str>,
}

#[derive(Debug, Clone)]
pub struct ServiceMatchServiceParams<'a> {
    pub service_definition: Box<dyn ServiceDefinition>,
    pub matched_services: &'a Vec<Service>,
    pub unbound_ports: &'a Vec<PortType>,
    /// The ports services matched earlier this round bound, including ports no scan found that a
    /// match took from an mDNS advertisement. Read by [`Pattern::DnsSd`], which must not bind one
    /// twice.
    pub claimed_ports: &'a Vec<PortType>,
}

impl PartialEq for Service {
    fn eq(&self, other: &Self) -> bool {
        // Quick path: if IDs match, they're the same service
        self.id == other.id || self.is_same_service_as(self.scanned_definition(), other)
    }
}

impl Service {
    /// Whether `other` is this service, taking `definition` as this service's type and comparing
    /// it with the type scans detect for `other`.
    pub(super) fn is_same_service_as(
        &self,
        definition: Box<dyn ServiceDefinition>,
        other: &Self,
    ) -> bool {
        // Must be on same host and site
        if self.base.host_id != other.base.host_id || self.base.site_id != other.base.site_id {
            return false;
        }

        // Must be same service definition
        if definition.id() != other.scanned_definition().id() {
            return false;
        }

        // For non-generic services: same host + definition = same service
        // Handles: Plex discovered on multiple ip_addresses (different port UUIDs)
        if !ServiceDefinitionExt::is_generic(&definition) {
            // Distinct containers can legitimately run the same service (e.g. two pod members):
            // when both carry a container_id, keep them distinct by it. Non-container services
            // (virtualization_metadata = None) are unaffected and stay "same host + definition
            // = same".
            if let (Some(self_cid), Some(other_cid)) = (
                self.base
                    .virtualization_metadata
                    .as_ref()
                    .and_then(|v| v.container_id()),
                other
                    .base
                    .virtualization_metadata
                    .as_ref()
                    .and_then(|v| v.container_id()),
            ) {
                return self_cid == other_cid;
            }
            return true;
        }

        // Gateway and OpenPorts services are singletons per host - only one per host
        // Gateway typically only has interface bindings (no ports)
        // OpenPorts collects unclaimed ports and should merge rather than create duplicates
        // Handles: Gateway discovered on eth0, eth1, wlan0 -> should be same service
        // Handles: OpenPorts from multiple discovery runs -> should merge bindings
        if ServiceDefinitionExt::is_gateway(&definition)
            || ServiceDefinitionExt::is_open_ports(&definition)
        {
            return true;
        }

        // For non-gateway generic services, use port bindings and container info

        // === GENERIC SERVICE EQUALITY ===
        // All possible permutations of generic services on the same host:

        // Extract virtualization info (any container runtime: Docker, Podman, …)
        let self_docker = self.base.virtualization_metadata.as_ref();
        let other_docker = other.base.virtualization_metadata.as_ref();

        // Extract port IDs from bindings
        let self_port_ids: std::collections::HashSet<_> = self
            .base
            .bindings
            .iter()
            .filter_map(|b| b.port_id())
            .collect();

        let other_port_ids: std::collections::HashSet<_> = other
            .base
            .bindings
            .iter()
            .filter_map(|b| b.port_id())
            .collect();

        let has_shared_ports = !self_port_ids.is_empty()
            && !other_port_ids.is_empty()
            && !self_port_ids.is_disjoint(&other_port_ids);

        match (self_docker, other_docker) {
            // ========================================
            // CASE 1: Both containerized
            // ========================================
            (Some(self_dv), Some(other_dv)) => {
                // CASE 1A: Both have container IDs
                // Match Method: Container ID equality
                // Example: PostgreSQL container discovered via docker scan vs network scan
                if let (Some(self_cid), Some(other_cid)) =
                    (self_dv.container_id(), other_dv.container_id())
                {
                    return self_cid == other_cid;
                }

                // CASE 1B: Only one has container ID
                // Match Method: Different services
                // Example: Shouldn't happen in practice, but treat as different
                if self_dv.container_id().is_some() || other_dv.container_id().is_some() {
                    return false;
                }

                // CASE 1C: Neither has container ID, but both have container names
                // Match Method: Container name equality
                // Example: Edge case where container_id wasn't captured
                if let (Some(self_cname), Some(other_cname)) =
                    (self_dv.container_name(), other_dv.container_name())
                {
                    return self_cname == other_cname;
                }

                // CASE 1D: Neither has container ID or name, check ports
                // Match Method: Port binding overlap
                // Example: Malformed container data, fall back to port matching
                has_shared_ports
            }

            // ========================================
            // CASE 2: One containerized, one not
            // ========================================
            (Some(_), None) | (None, Some(_)) => {
                // CASE 2A: Shared port bindings
                // Match Method: Port binding overlap
                // Example: Container discovered via docker (with container_id),
                //          then rediscovered via network scan (no container_id)
                if has_shared_ports {
                    return true;
                }

                // CASE 2B: No shared ports
                // Match Method: Different services
                // Example: Two different services, one containerized, one not
                false
            }

            // ========================================
            // CASE 3: Neither containerized
            // ========================================
            (None, None) => {
                // CASE 3A: Shared port bindings
                // Match Method: Port binding overlap
                // Example: This case doesn't happen - non-containerized generic services
                //          discovered from different subnets get different port UUIDs
                if has_shared_ports {
                    return true;
                }

                // CASE 3B: Different port bindings (or no ports)
                // Match Method: Different services
                // Example: Two separate PostgreSQL instances on bare metal
                //          OR: Generic service discovered from different subnets
                //          (creates duplicates - requires manual consolidation)
                false
            }
        }
    }
}

impl Hash for Service {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
        self.base.service_definition.hash(state);
        self.base.name.hash(state);
        self.base.host_id.hash(state);
    }
}

impl Display for Service {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {:?}", self.base.name, self.id)
    }
}

impl Service {
    /// Whether this is a container the daemon could not identify, stored as "Docker Container" or
    /// "Podman Container" until something identifies it.
    pub fn is_container_placeholder(&self) -> bool {
        use crate::server::services::definitions::{
            docker_container::DockerContainer, podman_container::PodmanContainer,
        };
        let name = self.base.service_definition.name();
        name == DockerContainer.name() || name == PodmanContainer.name()
    }

    /// Whether `self` is the placeholder for `claimant`'s container, which `claimant` replaces: a
    /// "Docker Container" or "Podman Container" stored for a container the daemon could not
    /// identify, on the same runtime, with the same container id.
    ///
    /// Any other service identifies that container better, including a generic protocol such as
    /// SSH or PostgreSQL, so `claimant` only has to be something other than a placeholder or
    /// Unclaimed Open Ports.
    pub fn is_placeholder_for(&self, claimant: &Service) -> bool {
        let is_placeholder = Service::is_container_placeholder;
        let container_id = |s: &Service| {
            s.base
                .virtualization_metadata
                .as_ref()
                .and_then(|v| v.container_id().map(str::to_owned))
        };
        self.id != claimant.id
            && is_placeholder(self)
            && !is_placeholder(claimant)
            && !ServiceDefinitionExt::is_open_ports(&claimant.base.service_definition)
            && claimant.base.virtualization_service_id.is_some()
            && self.base.virtualization_service_id == claimant.base.virtualization_service_id
            && container_id(claimant).is_some()
            && container_id(self) == container_id(claimant)
    }

    /// Take every binding `placeholder` held that `self` does not already hold, so the two are
    /// one container. An address binding counts as held when `self` binds a port on that address,
    /// since the two would conflict.
    pub fn absorb_placeholder_bindings(&mut self, placeholder: &Service) {
        for binding in &placeholder.base.bindings {
            let binding_type = binding.base.binding_type;
            let held = self.base.bindings.iter().any(|b| match binding_type {
                BindingType::IPAddress { ip_address_id } => {
                    b.base.binding_type == binding_type
                        || b.port_id().is_some()
                            && b.ip_address_id().is_none_or(|id| id == ip_address_id)
                }
                BindingType::Port { .. } => b.base.binding_type == binding_type,
            });
            if !held {
                self.base
                    .bindings
                    .push(Binding::new_serviceless(binding_type));
            }
        }
    }

    pub fn get_binding(&self, id: Uuid) -> Option<&Binding> {
        self.base.bindings.iter().find(|b| b.id() == id)
    }

    pub fn to_bound_ip_address_ids(&self) -> Vec<Option<Uuid>> {
        self.base
            .bindings
            .iter()
            .map(|i| i.ip_address_id())
            .collect()
    }

    pub fn to_bound_port_ids(&self) -> Vec<Uuid> {
        self.base
            .bindings
            .iter()
            .filter_map(|i| i.port_id())
            .collect()
    }

    pub fn all_discovery_ports() -> Vec<PortType> {
        let mut ports: Vec<PortType> = ServiceDefinitionRegistry::all_service_definitions()
            .iter()
            .flat_map(|s| s.discovery_pattern().ports())
            .collect();

        ports.sort_by_key(|p| (p.number(), p.protocol()));
        ports.dedup();
        ports
    }

    pub fn all_discovery_endpoints() -> Vec<Endpoint> {
        let mut endpoints: Vec<Endpoint> = ServiceDefinitionRegistry::all_service_definitions()
            .iter()
            .flat_map(|s| s.discovery_pattern().endpoints())
            .collect();

        endpoints.sort_by_key(|e| (e.protocol.to_string(), e.port_type.number(), e.path.clone()));
        endpoints.dedup();
        endpoints
    }

    /// Get ports that appear ONLY in endpoint patterns, not in port scan patterns
    pub fn endpoint_only_ports() -> Vec<PortType> {
        let port_scan_ports = Self::all_discovery_ports();
        let endpoint_ports: Vec<PortType> = Self::all_discovery_endpoints()
            .iter()
            .map(|e| e.port_type)
            .collect();

        // Get ports that are in endpoints but NOT in port scans
        let mut endpoint_only: Vec<PortType> = endpoint_ports
            .into_iter()
            .filter(|ep| !port_scan_ports.contains(ep))
            .collect();

        endpoint_only.sort_by_key(|p| (p.number(), p.protocol()));
        endpoint_only.dedup();

        endpoint_only
    }

    /// Matches scanned data and returns service, vec of matched ports
    pub fn from_discovery(
        params: DiscoverySessionServiceMatchParams,
    ) -> Option<(Self, Vec<Port>, Option<Endpoint>)> {
        let DiscoverySessionServiceMatchParams {
            host_id,
            site_id,
            baseline_params,
            service_params,
            daemon_id,
            discovery_type,
            ..
        } = params.clone();

        let ServiceMatchBaselineParams {
            ip_address,
            virtualization_metadata,
            virtualization_service_id,
            ..
        } = baseline_params;

        let virtualization_metadata = *virtualization_metadata;
        let virtualization_service_id = *virtualization_service_id;

        let ServiceMatchServiceParams {
            service_definition, ..
        } = service_params;

        if let Ok(mut result) = service_definition.discovery_pattern().matches(&params) {
            tracing::debug!(
                service = %service_definition.name(),
                host_ip = %ip_address.base.ip_address,
                site_id = %site_id,
                daemon_id = %daemon_id,
                discovery_type = ?discovery_type,
                matched_ports = ?result.ports.iter().map(|p| p.number()).collect::<Vec<_>>(),
                match_confidence = ?result.details.confidence,
                "Service discovered"
            );

            tracing::trace!(
                service_id = %service_definition.id(),
                match_reason = %result.details.reason,
                full_params = ?params,
                "Service match details"
            );

            let mut name = service_definition.name().to_string();

            if ServiceDefinitionExt::is_generic(&service_definition) {
                // Name a generic container service after its container (Docker or Podman).
                if let Some(c_name) = virtualization_metadata
                    .as_ref()
                    .and_then(|v| v.container_name())
                {
                    name = c_name.to_string()
                }

                // Confidence not applicable for generic services
                result.details.confidence = MatchConfidence::NotApplicable;
                result.details.reason = MatchReason::Container(
                    "Generic service".to_string(),
                    vec![result.details.reason],
                )
            };

            // discovery_type and daemon_id are no longer captured on the
            // entity row's source — that info now lives on the historical
            // Discovery row (FK'd via last_discovery_id / first_discovery_id
            // post-terminal by per-entity-service subscribers).
            let _ = (&discovery_type, daemon_id);

            let ports: Vec<Port> = result
                .ports
                .iter()
                .map(|p| Port::new_hostless(*p))
                .collect();

            // Ports bind ports. Without one, a service reached off the network (a local socket, a
            // login it signed in through, a cloud portal) binds nothing, since the network cannot
            // reach it at this address; anything else is present at the address itself.
            let bindings: Vec<Binding> = if !result.ports.is_empty() {
                ports
                    .iter()
                    .map(|p| Binding::new_port_serviceless(p.id, Some(ip_address.id)))
                    .collect()
            } else if result.reached_off_network {
                vec![]
            } else {
                vec![Binding::new_ip_address_serviceless(ip_address.id)]
            };

            let service = Service::new(ServiceBase {
                host_id: *host_id,
                site_id: *site_id,
                service_definition,
                detected_definition: None,
                name,
                virtualization_metadata: virtualization_metadata.clone(),
                virtualization_service_id,
                tags: Vec::new(),
                bindings,
                source: EntitySource::DiscoveryWithMatch {
                    details: result.details.clone(),
                },
                position: 0, // Discovery services get position assigned during merge
            });

            Some((service, ports, result.endpoint))
        } else {
            tracing::trace!(
                service = %service_definition.name(),
                host_ip = %ip_address.base.ip_address,
                "Service pattern did not match"
            );
            None
        }
    }
}

impl Positioned for Service {
    fn position(&self) -> i32 {
        self.base.position
    }

    fn set_position(&mut self, position: i32) {
        self.base.position = position;
    }

    fn id(&self) -> Uuid {
        self.id
    }

    fn entity_name() -> &'static str {
        "service"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::bindings::r#impl::base::Binding;
    use crate::server::services::definitions::ServiceDefinitionRegistry;
    use crate::server::services::r#impl::virtualization::{
        DockerVirtualization, ServiceVirtualization,
    };
    use crate::server::shared::types::entities::EntitySource;
    use uuid::Uuid;

    fn make_service(
        host_id: Uuid,
        site_id: Uuid,
        definition_id: &str,
        virtualization: Option<ServiceVirtualization>,
        port_ids: Vec<Uuid>,
        ip_address_id: Option<Uuid>,
    ) -> Service {
        let service_def = ServiceDefinitionRegistry::find_by_id(definition_id)
            .unwrap_or_else(|| ServiceDefinitionRegistry::all_service_definitions()[0].clone());

        let bindings = port_ids
            .into_iter()
            .map(|pid| Binding::new_port_serviceless(pid, ip_address_id))
            .collect();

        Service::new(ServiceBase {
            name: service_def.name().to_string(),
            host_id,
            bindings,
            site_id,
            service_definition: service_def,
            virtualization_metadata: virtualization,
            virtualization_service_id: None,
            detected_definition: None,
            source: EntitySource::System,
            tags: Vec::new(),
            position: 0,
        })
    }

    fn docker_virt(container_name: &str) -> Option<ServiceVirtualization> {
        Some(ServiceVirtualization::Docker(DockerVirtualization {
            state: Default::default(),
            container_name: Some(container_name.to_string()),
            container_id: Some(Uuid::new_v4().to_string()),
            orchestration: None,
            image: None,
        }))
    }

    #[test]
    fn non_generic_same_definition_matches_regardless_of_virtualization() {
        // Network scan creates Scanopy Server without virtualization
        // Docker scan creates Scanopy Server WITH virtualization
        // They should be equal (same host + same non-generic definition)
        let host_id = Uuid::new_v4();
        let site_id = Uuid::new_v4();
        let port_id = Uuid::new_v4();
        let iface_id = Uuid::new_v4();

        let network_svc = make_service(
            host_id,
            site_id,
            "Scanopy Server",
            None,
            vec![port_id],
            Some(iface_id),
        );
        let docker_svc = make_service(
            host_id,
            site_id,
            "Scanopy Server",
            docker_virt("scanopy-server-1"),
            vec![port_id],
            Some(iface_id),
        );

        assert_eq!(
            network_svc, docker_svc,
            "Non-generic services with same definition on same host should match for upsert"
        );
    }

    #[test]
    fn non_generic_same_definition_matches_with_different_ports() {
        // Network scan finds Scanopy Server on host port 60072
        // Docker scan finds same service but bound to Docker bridge port (different UUID)
        // Should still match — non-generic services match on definition alone
        let host_id = Uuid::new_v4();
        let site_id = Uuid::new_v4();

        let network_svc = make_service(
            host_id,
            site_id,
            "Scanopy Server",
            None,
            vec![Uuid::new_v4()],
            Some(Uuid::new_v4()),
        );
        let docker_svc = make_service(
            host_id,
            site_id,
            "Scanopy Server",
            docker_virt("scanopy-server-1"),
            vec![Uuid::new_v4()],
            Some(Uuid::new_v4()),
        );

        assert_eq!(
            network_svc, docker_svc,
            "Non-generic services should match even with different port/ip_address UUIDs"
        );
    }

    #[test]
    fn different_definitions_do_not_match() {
        let host_id = Uuid::new_v4();
        let site_id = Uuid::new_v4();
        let port_id = Uuid::new_v4();

        let svc_a = make_service(
            host_id,
            site_id,
            "Scanopy Server",
            None,
            vec![port_id],
            None,
        );
        let svc_b = make_service(host_id, site_id, "Portainer", None, vec![port_id], None);

        assert_ne!(
            svc_a, svc_b,
            "Different service definitions should not match even with shared ports"
        );
    }

    #[test]
    fn generic_docker_containers_match_by_container_id() {
        // Two Docker Container services with the same container_id should match
        let host_id = Uuid::new_v4();
        let site_id = Uuid::new_v4();
        let container_id = Uuid::new_v4().to_string();

        let svc_a = make_service(
            host_id,
            site_id,
            "Docker Container",
            Some(ServiceVirtualization::Docker(DockerVirtualization {
                state: Default::default(),
                container_name: Some("my-container".to_string()),
                container_id: Some(container_id.clone()),
                orchestration: None,
                image: None,
            })),
            vec![],
            None,
        );
        let svc_b = make_service(
            host_id,
            site_id,
            "Docker Container",
            Some(ServiceVirtualization::Docker(DockerVirtualization {
                state: Default::default(),
                container_name: Some("my-container".to_string()),
                container_id: Some(container_id),
                orchestration: None,
                image: None,
            })),
            vec![],
            None,
        );

        assert_eq!(
            svc_a, svc_b,
            "Generic Docker Container services with same container_id should match"
        );
    }

    #[test]
    fn generic_containerized_vs_non_containerized_matches_on_shared_ports() {
        // Docker Container (with virtualization) vs bare service (no virtualization)
        // Should match if they share port bindings (Case 2A)
        let host_id = Uuid::new_v4();
        let site_id = Uuid::new_v4();
        let shared_port = Uuid::new_v4();

        let bare_svc = make_service(
            host_id,
            site_id,
            "Docker Container",
            None,
            vec![shared_port],
            None,
        );
        let docker_svc = make_service(
            host_id,
            site_id,
            "Docker Container",
            docker_virt("my-container"),
            vec![shared_port],
            None,
        );

        assert_eq!(
            bare_svc, docker_svc,
            "Generic services with one containerized should match on shared ports"
        );
    }

    #[test]
    fn generic_containerized_vs_non_containerized_no_shared_ports_no_match() {
        // Docker Container (with virtualization) vs bare service (no virtualization)
        // Different ports → should NOT match (Case 2B)
        let host_id = Uuid::new_v4();
        let site_id = Uuid::new_v4();

        let bare_svc = make_service(
            host_id,
            site_id,
            "Docker Container",
            None,
            vec![Uuid::new_v4()],
            None,
        );
        let docker_svc = make_service(
            host_id,
            site_id,
            "Docker Container",
            docker_virt("my-container"),
            vec![Uuid::new_v4()],
            None,
        );

        assert_ne!(
            bare_svc, docker_svc,
            "Generic services without shared ports should not match"
        );
    }

    /// `==` keys containers on their ID alone. A recreated container (same name, new ID) is
    /// matched by discovery's own fallback, never by `==`, so every other caller of `==` is
    /// untouched (GH #869).
    #[test]
    fn containers_with_different_ids_never_compare_equal() {
        let host_id = Uuid::new_v4();
        let site_id = Uuid::new_v4();
        let with_id = |definition: &str, id: &str| {
            make_service(
                host_id,
                site_id,
                definition,
                Some(ServiceVirtualization::Docker(DockerVirtualization {
                    state: Default::default(),
                    container_name: Some("web".to_string()),
                    container_id: Some(id.to_string()),
                    orchestration: Some(crate::server::services::r#impl::virtualization::ContainerOrchestration::Compose { project: "shop".to_string(), service: None, number: None }),
                    image: None,
                })),
                vec![],
                None,
            )
        };

        assert_ne!(
            with_id("Docker Container", "aaa"),
            with_id("Docker Container", "bbb")
        );
        assert_ne!(
            with_id("Scanopy Server", "aaa"),
            with_id("Scanopy Server", "bbb")
        );
    }

    #[test]
    fn bare_metal_generic_services_match_only_on_shared_ports() {
        let host_id = Uuid::new_v4();
        let site_id = Uuid::new_v4();
        let shared = Uuid::new_v4();
        let bare = |ports: Vec<Uuid>| {
            make_service(host_id, site_id, "Docker Container", None, ports, None)
        };

        assert_eq!(bare(vec![shared]), bare(vec![shared, Uuid::new_v4()]));
        assert_ne!(bare(vec![Uuid::new_v4()]), bare(vec![Uuid::new_v4()]));
    }
}
