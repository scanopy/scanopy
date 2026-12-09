use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::hash::Hash;
use strum_macros::{EnumDiscriminants, EnumIter, IntoStaticStr, VariantNames};
use utoipa::ToSchema;
use validator::Validate;

use crate::server::{
    credentials::r#impl::types::CredentialIntegration,
    hosts::r#impl::base::Host,
    services::r#impl::virtualization::{ContainerIdentity, ContainerOrchestration},
    shared::{
        concepts::Concept,
        entities::EntityDiscriminants,
        types::{
            Color, Icon,
            guest_state::GuestState,
            metadata::{EntityMetadataProvider, HasId, TypeMetadataProvider},
        },
    },
    topology::types::views::{FilterValueContext, HasFilterValues, MetadataFilterType},
};

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    IntoStaticStr,
    EnumDiscriminants,
    VariantNames,
    ToSchema,
)]
#[strum_discriminants(derive(IntoStaticStr, EnumIter))]
#[schema(title = "HostVirtualization")]
#[serde(tag = "type", content = "details")]
pub enum HostVirtualization {
    #[schema(title = "Proxmox")]
    Proxmox(ProxmoxVirtualization),
    #[schema(title = "VCenter")]
    VCenter(VCenterVirtualization),
    #[schema(title = "ESXi")]
    ESXi(EsxiVirtualization),
    #[schema(title = "Libvirt")]
    Libvirt(LibvirtVirtualization),
    #[schema(title = "Docker")]
    Docker(ContainerHostVirtualization),
    #[schema(title = "Podman")]
    Podman(ContainerHostVirtualization),
    #[schema(title = "NetworkIdentity")]
    NetworkIdentity(NetworkIdentityVirtualization),
}

/// A container with its own identity on the LAN: a macvlan or ipvlan endpoint gives it a MAC and
/// an IP of its own, so it is a host under its runtime rather than a service on the runtime's
/// host. Containers on bridge networks stay services (`ServiceVirtualization`).
#[derive(Debug, Clone, Serialize, Validate, Deserialize, PartialEq, Eq, Hash, ToSchema)]
#[serde(from = "ContainerHostDetailsWire")]
pub struct ContainerHostVirtualization {
    /// Container name as reported by the runtime.
    pub container_name: Option<String>,
    /// Container ID as reported by the runtime.
    pub container_id: Option<String>,
    /// The orchestrator that started the container, and the slot it gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orchestration: Option<ContainerOrchestration>,
    /// Image reference the container was created from, as the runtime reports it
    /// (`glanceapp/glance:v0.7.4`). Absent from daemons older than v0.20.2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// The network driver that gives the container its own LAN address.
    pub network_type: ContainerNetworkType,
    /// Whether the container was running at the last scan.
    #[serde(default)]
    pub state: GuestState,
}

/// The JSON a daemon sends and a row holds. Daemons older than v0.20.2 send the Compose project as
/// a top-level `compose_project` (see `ContainerDetailsWire` for container services).
#[derive(Deserialize)]
struct ContainerHostDetailsWire {
    container_name: Option<String>,
    container_id: Option<String>,
    #[serde(default)]
    orchestration: Option<ContainerOrchestration>,
    #[serde(default)]
    compose_project: Option<String>,
    #[serde(default)]
    image: Option<String>,
    network_type: ContainerNetworkType,
    #[serde(default)]
    state: GuestState,
}

impl From<ContainerHostDetailsWire> for ContainerHostVirtualization {
    fn from(wire: ContainerHostDetailsWire) -> Self {
        Self {
            container_name: wire.container_name,
            container_id: wire.container_id,
            orchestration: ContainerOrchestration::or_legacy_compose_project(
                wire.orchestration,
                wire.compose_project,
            ),
            image: wire.image,
            network_type: wire.network_type,
            state: wire.state,
        }
    }
}

/// The container network drivers that put a container directly on the LAN.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    IntoStaticStr,
    EnumIter,
    VariantNames,
    ToSchema,
)]
pub enum ContainerNetworkType {
    /// A macvlan endpoint: its own MAC on the parent interface.
    MacVlan,
    /// An ipvlan endpoint: its own IP, sharing the parent interface's MAC.
    IpVlan,
}

impl ContainerNetworkType {
    /// Whether the endpoint puts a MAC of its own on the wire. An ipvlan endpoint answers ARP
    /// with its parent interface's MAC, so that MAC names the runtime's NIC, not the container.
    pub fn has_own_mac(&self) -> bool {
        match self {
            ContainerNetworkType::MacVlan => true,
            ContainerNetworkType::IpVlan => false,
        }
    }
}

impl HostVirtualization {
    /// Whether the guest was running at the last scan, for the guests whose manager reports it:
    /// Proxmox and libvirt guests and container hosts. `None` for vCenter and ESXi guests, whose
    /// integrations record no run state, and for network identities, which are not guests.
    pub fn guest_state(&self) -> Option<GuestState> {
        match self {
            Self::Proxmox(proxmox) => Some(proxmox.state),
            Self::Libvirt(libvirt) => Some(libvirt.state),
            Self::Docker(container) | Self::Podman(container) => Some(container.state),
            Self::VCenter(_) | Self::ESXi(_) | Self::NetworkIdentity(_) => None,
        }
    }

    /// The id its manager knows the guest by, which survives the guest moving between that
    /// manager's hosts: a Proxmox VMID, a libvirt domain UUID, a vCenter or ESXi VM id, a container ID. `None` for a
    /// network identity, which is its owner's interface rather than a guest, and for a guest
    /// assigned by hand (the UI writes no id).
    pub fn guest_id(&self) -> Option<&str> {
        match self {
            Self::Proxmox(p) => p.vm_id.as_deref(),
            Self::Libvirt(l) => l.vm_id.as_deref(),
            Self::VCenter(v) => v.vm_id.as_deref(),
            Self::ESXi(e) => e.vm_id.as_deref(),
            Self::Docker(c) | Self::Podman(c) => c.container_id.as_deref(),
            Self::NetworkIdentity(_) => None,
        }
    }

    /// What identifies a container host across its runtime recreating it. `None` for anything
    /// that is not a container.
    pub fn container_identity(&self) -> Option<ContainerIdentity<'_>> {
        match self {
            Self::Docker(c) | Self::Podman(c) => Some(ContainerIdentity {
                id: c.container_id.as_deref(),
                name: c.container_name.as_deref(),
                orchestration: c.orchestration.as_ref(),
            }),
            Self::Proxmox(_)
            | Self::Libvirt(_)
            | Self::VCenter(_)
            | Self::ESXi(_)
            | Self::NetworkIdentity(_) => None,
        }
    }

    /// Whether this host is a container under a runtime, rather than a machine.
    pub fn is_container(&self) -> bool {
        match self {
            HostVirtualization::Docker(_) | HostVirtualization::Podman(_) => true,
            HostVirtualization::Proxmox(_)
            | HostVirtualization::Libvirt(_)
            | HostVirtualization::VCenter(_)
            | HostVirtualization::ESXi(_)
            | HostVirtualization::NetworkIdentity(_) => false,
        }
    }

    /// Whether a MAC seen at this host's addresses identifies this host. False for a container
    /// whose endpoint shares its parent's MAC: every other host answering with that MAC is the
    /// runtime's, and matching on it would merge them into the container.
    pub fn macs_identify_host(&self) -> bool {
        match self {
            HostVirtualization::Docker(c) | HostVirtualization::Podman(c) => {
                c.network_type.has_own_mac()
            }
            HostVirtualization::Proxmox(_)
            | HostVirtualization::Libvirt(_)
            | HostVirtualization::VCenter(_)
            | HostVirtualization::ESXi(_)
            | HostVirtualization::NetworkIdentity(_) => true,
        }
    }
}

/// The kind of virtualization `host` carries that `integration` does not declare reporting
/// ([`CredentialIntegration::host_virtualizations`]), or `None` when it declares it or the host
/// carries none.
///
/// The declaration is what the docs list from, so a host an integration builds outside it means
/// the docs are wrong. Checked on every host an integration submits and in each integration's
/// mapping tests.
pub fn undeclared_virtualization(
    integration: CredentialIntegration,
    host: &Host,
) -> Option<HostVirtualizationDiscriminants> {
    let kind = HostVirtualizationDiscriminants::from(host.base.virtualization_metadata.as_ref()?);
    (!integration.host_virtualizations().contains(&kind)).then_some(kind)
}

/// An address and MAC that a host presents from an interface of its own beyond its configured
/// NICs: a macvlan shim, a virtual IP, a service given its own LAN address, an emulated device.
/// The reporting source proves only that the interface lives inside that host, not what it is,
/// so nothing here classifies it. The owner is the host's Network Identities service
/// (`HostBase::virtualization_service_id`), and the interface it sits on is
/// `HostBase::virtualization_interface_id`, both real columns with foreign keys. A stored row from
/// before the interface became a column still carries an `interface` name here, which is ignored.
#[derive(Debug, Clone, Serialize, Validate, Deserialize, PartialEq, Eq, Hash, ToSchema)]
pub struct NetworkIdentityVirtualization {}

#[derive(Debug, Clone, Serialize, Validate, Deserialize, PartialEq, Eq, Hash, ToSchema)]
pub struct ProxmoxVirtualization {
    /// Guest name as configured in Proxmox.
    pub vm_name: Option<String>,
    /// Proxmox VMID of the guest.
    pub vm_id: Option<String>,
    /// Whether the guest is a QEMU virtual machine or an LXC container. `None` when the guest was
    /// assigned by hand or recorded before the Proxmox integration reported it.
    #[serde(default)]
    pub guest_type: Option<ProxmoxGuestType>,
    /// Whether the guest was running at the last scan.
    #[serde(default)]
    pub state: GuestState,
}

/// The two kinds of guest a Proxmox VE node runs. Both are hosts with their own addresses, so
/// both hang off the node's Proxmox VE service the same way.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    IntoStaticStr,
    EnumIter,
    VariantNames,
    ToSchema,
)]
pub enum ProxmoxGuestType {
    /// A QEMU/KVM virtual machine.
    Qemu,
    /// An LXC system container.
    Lxc,
}

#[derive(Debug, Clone, Serialize, Validate, Deserialize, PartialEq, Eq, Hash, ToSchema)]
pub struct VCenterVirtualization {
    /// Guest name as configured in vCenter.
    pub vm_name: Option<String>,
    /// vCenter managed object ID of the guest.
    pub vm_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Validate, Deserialize, PartialEq, Eq, Hash, ToSchema)]
pub struct EsxiVirtualization {
    /// Guest name as configured on the ESXi host.
    pub vm_name: Option<String>,
    /// ESXi identifier of the guest.
    pub vm_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Validate, Deserialize, PartialEq, Eq, Hash, ToSchema)]
pub struct LibvirtVirtualization {
    /// Domain name as configured in libvirt.
    pub vm_name: Option<String>,
    /// libvirt domain UUID of the guest.
    pub vm_id: Option<String>,
    /// Whether the domain was running at the last scan. Hand-assigned guests read as running.
    #[serde(default)]
    pub state: GuestState,
}

// The virtualizing service is `Host::virtualization_service_id`, a real foreign key, rather than
// a field inside each of these payloads. Readers used to `match` a single variant to reach it —
// `get_host_is_virtualized_by` handled only Proxmox — so vCenter and ESXi guests silently had no
// hypervisor. A column has no variants to miss.

impl HasId for HostVirtualization {
    fn id(&self) -> &'static str {
        self.into()
    }
}

/// Metadata lives on the discriminant so it can be iterated into `host-virtualizations.json`
/// without inventing a payload per variant. The id is the serde `type` tag, the same string
/// `HostVirtualization::id()` returns.
impl HasId for HostVirtualizationDiscriminants {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for HostVirtualizationDiscriminants {
    fn color(&self) -> Color {
        Concept::Virtualization.color()
    }
    fn icon(&self) -> Icon {
        Concept::Virtualization.icon()
    }
}

impl TypeMetadataProvider for HostVirtualizationDiscriminants {
    fn name(&self) -> &'static str {
        match self {
            Self::Proxmox => "Proxmox",
            Self::VCenter => "vCenter",
            Self::ESXi => "ESXi",
            Self::Libvirt => "libvirt",
            Self::Docker => "Docker",
            Self::Podman => "Podman",
            Self::NetworkIdentity => "Network identity",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::Proxmox => "A host running as a Proxmox VM or LXC container",
            Self::VCenter => "A host running as a vCenter-managed VM",
            Self::ESXi => "A host running as an ESXi VM",
            Self::Libvirt => "A host running as a libvirt-managed KVM virtual machine",
            Self::Docker => "A host running as a Docker container with its own LAN address",
            Self::Podman => "A host running as a Podman container with its own LAN address",
            Self::NetworkIdentity => {
                "An address and MAC that another host presents on the network from one of its own interfaces"
            }
        }
    }

    /// The `HostVirtualizationState` id this type files under, so the frontend's filter extractor
    /// reads the mapping instead of keeping a copy of it.
    fn metadata(&self) -> serde_json::Value {
        serde_json::json!({ "virtualization_state": self.state().id() })
    }
}

impl HasId for ContainerNetworkType {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for ContainerNetworkType {
    fn color(&self) -> Color {
        Concept::Containerization.color()
    }
    fn icon(&self) -> Icon {
        Concept::Containerization.icon()
    }
}

impl TypeMetadataProvider for ContainerNetworkType {
    fn name(&self) -> &'static str {
        match self {
            Self::MacVlan => "macvlan",
            Self::IpVlan => "ipvlan",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::MacVlan => "Container on a macvlan network, with its own MAC and IP on the LAN",
            Self::IpVlan => "Container on an ipvlan network, with its own IP on the LAN",
        }
    }
}

impl HasId for ProxmoxGuestType {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for ProxmoxGuestType {
    fn color(&self) -> Color {
        Concept::Virtualization.color()
    }
    fn icon(&self) -> Icon {
        Concept::Virtualization.icon()
    }
}

impl TypeMetadataProvider for ProxmoxGuestType {
    fn name(&self) -> &'static str {
        match self {
            Self::Qemu => "VM",
            Self::Lxc => "LXC",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::Qemu => "QEMU virtual machine",
            Self::Lxc => "LXC container",
        }
    }
}

/// Coarse virtualization state used by the `Virtualization` metadata filter on Host. Each host
/// resolves to exactly one variant via `HasFilterValues`, from the type of its
/// `virtualization_metadata` ([`HostVirtualizationDiscriminants::state`]).
///
/// A container host and a network identity get states of their own rather than `Virtualized`:
/// the filter's colour marks Workloads cards, and an identity is an interface its owner presents,
/// not a guest it runs. The ids are persisted in hide-sets, so existing ones keep their spelling.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    IntoStaticStr,
    EnumIter,
    ToSchema,
)]
pub enum HostVirtualizationState {
    Virtualized,
    Containerized,
    NetworkIdentity,
    BareMetal,
}

impl HostVirtualizationState {
    pub fn from_host_virtualization(v: Option<&HostVirtualization>) -> Self {
        v.map_or(Self::BareMetal, |v| {
            HostVirtualizationDiscriminants::from(v).state()
        })
    }
}

impl HostVirtualizationDiscriminants {
    /// The filter state a host of this type falls under.
    pub fn state(&self) -> HostVirtualizationState {
        match self {
            Self::Proxmox | Self::Libvirt | Self::VCenter | Self::ESXi => {
                HostVirtualizationState::Virtualized
            }
            Self::Docker | Self::Podman => HostVirtualizationState::Containerized,
            Self::NetworkIdentity => HostVirtualizationState::NetworkIdentity,
        }
    }
}

impl HasId for HostVirtualizationState {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for HostVirtualizationState {
    fn color(&self) -> Color {
        match self {
            Self::Virtualized => Concept::Virtualization.color(),
            Self::Containerized => Concept::Containerization.color(),
            // The NetworkIdentity edge's colour, for the same reason: an identity is an interface.
            Self::NetworkIdentity => EntityDiscriminants::Interface.color(),
            Self::BareMetal => Color::Gray,
        }
    }
    fn icon(&self) -> Icon {
        match self {
            Self::Virtualized => Concept::Virtualization.icon(),
            Self::Containerized => Concept::Containerization.icon(),
            Self::NetworkIdentity => Icon::FingerprintPattern,
            Self::BareMetal => Icon::Server,
        }
    }
}

impl TypeMetadataProvider for HostVirtualizationState {
    fn name(&self) -> &'static str {
        match self {
            Self::Virtualized => "Virtualized",
            Self::Containerized => "Containerized",
            Self::NetworkIdentity => "Network identity",
            Self::BareMetal => "Bare metal",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::Virtualized => "Hosts running as virtual machines",
            Self::Containerized => "Containers with their own address on the LAN",
            Self::NetworkIdentity => {
                "Addresses another host presents on the network from one of its own interfaces"
            }
            Self::BareMetal => "Hosts running on physical hardware",
        }
    }
}

impl HasFilterValues for Host {
    fn filter_values(&self, _ctx: &FilterValueContext) -> BTreeMap<MetadataFilterType, String> {
        let mut values = BTreeMap::new();
        let state = HostVirtualizationState::from_host_virtualization(
            self.base.virtualization_metadata.as_ref(),
        );
        values.insert(MetadataFilterType::Virtualization, state.id().to_string());
        if let Some(guest_state) = self
            .base
            .virtualization_metadata
            .as_ref()
            .and_then(HostVirtualization::guest_state)
        {
            values.insert(MetadataFilterType::GuestState, guest_state.id().to_string());
        }
        values
    }
}

/// For tests that a guest's handling holds under every hypervisor.
#[cfg(test)]
impl HostVirtualizationDiscriminants {
    /// Every kind of guest a hypervisor runs.
    pub fn hypervisor_guests() -> impl Iterator<Item = Self> {
        use strum::IntoEnumIterator;
        Self::iter().filter(|k| k.state() == HostVirtualizationState::Virtualized)
    }

    /// A running guest of this kind, named `name` with the hypervisor's id `vm_id`.
    pub fn guest(self, name: &str, vm_id: &str) -> HostVirtualization {
        let (vm_name, vm_id) = (Some(name.to_string()), Some(vm_id.to_string()));
        match self {
            Self::Proxmox => HostVirtualization::Proxmox(ProxmoxVirtualization {
                vm_name,
                vm_id,
                guest_type: Some(ProxmoxGuestType::Qemu),
                state: GuestState::Running,
            }),
            Self::Libvirt => HostVirtualization::Libvirt(LibvirtVirtualization {
                vm_name,
                vm_id,
                state: GuestState::Running,
            }),
            Self::VCenter => HostVirtualization::VCenter(VCenterVirtualization { vm_name, vm_id }),
            Self::ESXi => HostVirtualization::ESXi(EsxiVirtualization { vm_name, vm_id }),
            Self::Docker | Self::Podman | Self::NetworkIdentity => {
                panic!("{self:?} is not a hypervisor's guest")
            }
        }
    }

    /// The id of the service definition whose service runs guests of this kind.
    pub fn manager_definition(self) -> &'static str {
        use crate::server::services::definitions::ServiceDefinitionRegistry;
        use crate::server::services::r#impl::definitions::{
            ServiceDefinitionExt, VirtualizationRole,
        };
        let role = Some(VirtualizationRole::Hypervisor { hosts: self });
        ServiceDefinitionRegistry::all_service_definitions()
            .into_iter()
            .find(|d| d.virtualization_role() == role)
            .map(|d| d.id())
            .unwrap_or_else(|| panic!("no service definition runs {self:?} guests"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::hosts::r#impl::base::HostBase;
    use std::collections::HashSet;
    use strum::IntoEnumIterator;

    fn identity_host() -> Host {
        Host::new(HostBase {
            virtualization_metadata: Some(HostVirtualization::NetworkIdentity(
                NetworkIdentityVirtualization {},
            )),
            ..Default::default()
        })
    }

    /// A host carrying a kind its integration declares passes; one it does not declare is named;
    /// a host with no virtualization is never a mismatch.
    #[test]
    fn a_host_outside_its_integrations_declaration_is_named() {
        let declaring = CredentialIntegration::iter()
            .find(|i| {
                i.host_virtualizations()
                    .contains(&HostVirtualizationDiscriminants::NetworkIdentity)
            })
            .expect("an integration reports network identities");
        let silent = CredentialIntegration::iter()
            .find(|i| i.host_virtualizations().is_empty())
            .expect("an integration reports no virtualization");

        assert_eq!(undeclared_virtualization(declaring, &identity_host()), None);
        assert_eq!(
            undeclared_virtualization(silent, &identity_host()),
            Some(HostVirtualizationDiscriminants::NetworkIdentity)
        );
        assert_eq!(
            undeclared_virtualization(silent, &Host::new(HostBase::default())),
            None
        );
    }

    /// Every filter chip except Bare metal names hosts some virtualization type produces, and no
    /// virtualized host files under Bare metal.
    #[test]
    fn every_virtualization_state_is_reachable_and_bare_metal_means_none() {
        let reached: HashSet<HostVirtualizationState> = HostVirtualizationDiscriminants::iter()
            .map(|d| d.state())
            .collect();
        assert!(!reached.contains(&HostVirtualizationState::BareMetal));
        for state in HostVirtualizationState::iter() {
            if state != HostVirtualizationState::BareMetal {
                assert!(
                    reached.contains(&state),
                    "{state:?} has no virtualization type"
                );
            }
        }
        assert_eq!(
            Host::new(HostBase::default()).filter_values(&FilterValueContext::default())
                [&MetadataFilterType::Virtualization],
            HostVirtualizationState::BareMetal.id()
        );
        assert_eq!(
            identity_host().filter_values(&FilterValueContext::default())
                [&MetadataFilterType::Virtualization],
            HostVirtualizationState::NetworkIdentity.id()
        );
    }

    #[test]
    fn host_virtualization_variants_round_trip_by_tag() {
        // The serde "type" tag is what the manual-assignment UI sends (sourced
        // from ServiceDefinition::virtualization_variant). Confirm each tag
        // deserializes and round-trips, and that the tag == HasId::id().
        for tag in ["Proxmox", "VCenter", "ESXi", "Libvirt"] {
            let json = format!(r#"{{"type":"{tag}","details":{{"vm_name":null,"vm_id":null}}}}"#);
            let v: HostVirtualization =
                serde_json::from_str(&json).unwrap_or_else(|e| panic!("{tag}: {e}"));
            assert_eq!(v.id(), tag, "id() must equal serde tag for {tag}");
            let reserialized = serde_json::to_value(&v).unwrap();
            assert_eq!(reserialized["type"], tag);
        }
    }

    #[test]
    fn host_virtualization_discriminant_static_str_matches_serde_tag() {
        // The discriminant's IntoStaticStr is what VirtualizationRole::variant_tag
        // derives from; it must equal the serde "type" tag above.
        assert_eq!(
            <&'static str>::from(HostVirtualizationDiscriminants::Proxmox),
            "Proxmox"
        );
        assert_eq!(
            <&'static str>::from(HostVirtualizationDiscriminants::VCenter),
            "VCenter"
        );
        assert_eq!(
            <&'static str>::from(HostVirtualizationDiscriminants::ESXi),
            "ESXi"
        );
    }
}
