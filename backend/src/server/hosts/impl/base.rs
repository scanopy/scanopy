use crate::server::credentials::r#impl::types::CredentialAssignment;
use crate::server::hosts::r#impl::attributes::{
    HostAssetTagAttributed, HostChassisIdAttributed, HostFirmwareRevisionAttributed,
    HostHostnameAttributed, HostManagementUrlAttributed, HostManufacturerAttributed,
    HostMatchedDeviceTypeAttributed, HostModelAttributed, HostOsAttributed, HostOsValue,
    HostSerialNumberAttributed, HostSoftwareRevisionAttributed, HostSpanningTreeAttributed,
    HostSysContactAttributed, HostSysDescrAttributed, HostSysLocationAttributed,
    HostSysNameAttributed, HostSysObjectIdAttributed,
};
use crate::server::hosts::r#impl::name::{HostName, HostNameSources};
use crate::server::hosts::r#impl::os::recog::RecogDatabase;
use crate::server::hosts::r#impl::virtualization::HostVirtualization;
use crate::server::shared::attribution::{self, AttributeSource, Attributed};
use crate::server::shared::entities::ChangeTriggersTopologyStaleness;
use crate::server::shared::types::api::deserialize_empty_string_as_none;
use crate::server::shared::types::entities::EntitySource;
use crate::server::shared::types::metadata::HasId;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt::Display;
use std::hash::Hash;
use utoipa::ToSchema;
use uuid::Uuid;
use validator::Validate;

/// The 100-character cap the API has always enforced on a host name. A custom validator rather
/// than `#[validate(length)]` because the derive cannot see a length through [`HostName`].
fn validate_host_name(name: &HostName) -> Result<(), validator::ValidationError> {
    if name.value().as_str().chars().count() > 100 {
        return Err(validator::ValidationError::new("length"));
    }
    Ok(())
}

/// Base data for a Host entity (stored in database).
/// Child entities (ip_addresses, ports, services) are stored in their own tables
/// and queried by `host_id`. They are NOT stored on the host.
#[derive(Debug, Clone, Serialize, Validate, Deserialize, Eq, PartialEq, Hash, ToSchema)]
pub struct HostBase {
    /// The host's name, together with the rung of the naming ladder that produced it.
    ///
    /// Serialises as the two flat keys `name` and `name_source`, so the wire format is a bare
    /// string exactly as it has always been. Assign only through [`HostBase::apply_name`].
    #[serde(
        flatten,
        deserialize_with = "crate::server::hosts::r#impl::name::deserialize_host_name"
    )]
    #[schema(value_type = HostName)]
    #[validate(custom(function = "validate_host_name"))]
    pub name: HostName,
    /// The site this entity belongs to.
    pub site_id: Uuid,
    /// The host's hostname, with the source that produced it.
    ///
    /// An identifier rather than a name, so it is never copied into `name`: see the placement rule
    /// in [`super::name`]. Two flat wire keys, `hostname` and `hostname_source`, so a daemon that
    /// sends only `hostname` still deserialises, at `Unspecified`.
    #[serde(flatten, deserialize_with = "attribution::optional")]
    #[schema(value_type = HostHostnameAttributed)]
    pub hostname: Option<HostHostnameAttributed>,
    /// Free-text notes about the host.
    #[validate(length(min = 0, max = 500))]
    #[serde(deserialize_with = "deserialize_empty_string_as_none")]
    #[schema(required)]
    pub description: Option<String>,
    /// How this host came to be known — discovered, imported, or created by hand.
    #[schema(read_only)]
    pub source: EntitySource,
    /// How the host is virtualized, when it is a VM or container guest. A provider from a newer
    /// daemon reads as `None` instead of rejecting the host.
    #[schema(required)]
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::deserialize_lenient_option"
    )]
    pub virtualization_metadata: Option<HostVirtualization>,
    /// The service doing the virtualizing — the hypervisor this VM runs on.
    ///
    /// Its own column with a foreign key rather than a field inside
    /// [`HostVirtualization`]: a reference that no longer resolves now fails the write instead of
    /// surviving as a value nothing matches, and `ON DELETE SET NULL` clears it when the
    /// hypervisor service goes away (GH #650).
    #[schema(required)]
    pub virtualization_service_id: Option<Uuid>,
    /// The interface on the virtualizing host that presents this one, for a host whose
    /// virtualizer presents it from an interface of its own (a network identity). Its own column
    /// with a foreign key for the same reason as `virtualization_service_id`; `ON DELETE SET NULL`
    /// clears it when the interface goes away.
    #[serde(default)]
    #[schema(required)]
    pub virtualization_interface_id: Option<Uuid>,
    /// Tags assigned to this entity.
    #[serde(default)]
    #[schema(required)]
    pub tags: Vec<Uuid>,
    // Discovered attributes. Each carries the source that produced it, as two flat wire keys —
    // `model` and `model_source` — so the payload shape a daemon sends is unchanged except for the
    // rung riding alongside. Assign only through `Attributed::apply`.
    /// SNMP sysDescr.0 - full system description
    #[serde(flatten, deserialize_with = "attribution::optional")]
    #[schema(value_type = HostSysDescrAttributed)]
    pub sys_descr: Option<HostSysDescrAttributed>,
    /// SNMP sysObjectID.0 - vendor OID for device identification
    #[serde(flatten, deserialize_with = "attribution::optional")]
    #[schema(value_type = HostSysObjectIdAttributed)]
    pub sys_object_id: Option<HostSysObjectIdAttributed>,
    /// SNMP sysLocation.0 - physical location
    #[serde(flatten, deserialize_with = "attribution::optional")]
    #[schema(value_type = HostSysLocationAttributed)]
    pub sys_location: Option<HostSysLocationAttributed>,
    /// SNMP sysContact.0 - admin contact info
    #[serde(flatten, deserialize_with = "attribution::optional")]
    #[schema(value_type = HostSysContactAttributed)]
    pub sys_contact: Option<HostSysContactAttributed>,
    /// URL for device management interface (manual or discovered)
    #[serde(flatten, deserialize_with = "attribution::optional")]
    #[schema(value_type = HostManagementUrlAttributed)]
    pub management_url: Option<HostManagementUrlAttributed>,
    /// LLDP lldpLocChassisId - globally unique device identifier for deduplication
    #[serde(flatten, deserialize_with = "attribution::optional")]
    #[schema(value_type = HostChassisIdAttributed)]
    pub chassis_id: Option<HostChassisIdAttributed>,
    /// SNMP sysName.0 - administratively-assigned hostname
    #[serde(flatten, deserialize_with = "attribution::optional")]
    #[schema(value_type = HostSysNameAttributed)]
    pub sys_name: Option<HostSysNameAttributed>,
    /// ENTITY-MIB entPhysicalMfgName - hardware manufacturer
    #[serde(flatten, deserialize_with = "attribution::optional")]
    #[schema(value_type = HostManufacturerAttributed)]
    pub manufacturer: Option<HostManufacturerAttributed>,
    /// ENTITY-MIB entPhysicalModelName - hardware model
    #[serde(flatten, deserialize_with = "attribution::optional")]
    #[schema(value_type = HostModelAttributed)]
    pub model: Option<HostModelAttributed>,
    /// ENTITY-MIB entPhysicalSerialNum - hardware serial number
    #[serde(flatten, deserialize_with = "attribution::optional")]
    #[schema(value_type = HostSerialNumberAttributed)]
    pub serial_number: Option<HostSerialNumberAttributed>,
    /// The organization's asset tag: ENTITY-MIB entPhysicalAssetID, or typed in by a person.
    #[serde(flatten, deserialize_with = "attribution::optional")]
    #[schema(value_type = HostAssetTagAttributed)]
    pub asset_tag: Option<HostAssetTagAttributed>,
    /// Firmware revision of the device as a whole — ENTITY-MIB `entPhysicalFirmwareRev`.
    ///
    /// Written by whichever source read it — a controller's REST inventory, an industrial probe's
    /// identity response, and `entPhysicalFirmwareRev`. Before this column existed each of those
    /// had nowhere to put a version it had already read, and two of them flattened it into
    /// `sys_descr` as prose.
    ///
    /// Device-level rather than per-module: everything downstream is host-shaped, and the NCCoE
    /// asset-inventory minimum says "product version", singular.
    #[serde(flatten, deserialize_with = "attribution::optional")]
    #[schema(value_type = HostFirmwareRevisionAttributed)]
    pub firmware_revision: Option<HostFirmwareRevisionAttributed>,
    /// Software revision of the device as a whole — ENTITY-MIB `entPhysicalSoftwareRev`.
    ///
    /// Its own field rather than sharing `firmware_revision`, because RFC 4133 defines `.9` and
    /// `.10` as distinct objects: on a Cisco chassis they are the bootloader and the IOS version,
    /// and one column holding either with nothing recording which cannot tell them apart. Only
    /// ENTITY-MIB writes it — every other source reports a single version, which is the firmware.
    #[serde(flatten, deserialize_with = "attribution::optional")]
    #[schema(value_type = HostSoftwareRevisionAttributed)]
    pub software_revision: Option<HostSoftwareRevisionAttributed>,
    /// The host's operating system, from whichever source read or matched it. See
    /// [`HostOsValue`](super::attributes::HostOsValue) for who writes it and how they rank.
    #[serde(flatten, deserialize_with = "attribution::optional")]
    #[schema(value_type = HostOsAttributed)]
    pub os: Option<HostOsAttributed>,
    /// The device class a fingerprint of something the host emitted names. One rung of the
    /// device type the host shows; see
    /// [`HostMatchedDeviceTypeValue`](super::attributes::HostMatchedDeviceTypeValue).
    #[serde(flatten, deserialize_with = "attribution::optional")]
    #[schema(value_type = HostMatchedDeviceTypeAttributed)]
    pub matched_device_type: Option<HostMatchedDeviceTypeAttributed>,
    /// The bridge's spanning tree state, read over SNMP. See
    /// [`HostSpanningTreeValue`](super::attributes::HostSpanningTreeValue).
    #[serde(flatten, deserialize_with = "attribution::optional")]
    #[schema(value_type = HostSpanningTreeAttributed)]
    pub spanning_tree: Option<HostSpanningTreeAttributed>,
    /// Credential assignments for this host (hydrated from junction table).
    #[serde(default)]
    #[schema(required)]
    pub credential_assignments: Vec<CredentialAssignment>,
}

impl Default for HostBase {
    fn default() -> Self {
        Self {
            name: HostName::unnamed(),
            site_id: Uuid::nil(),
            hostname: None,
            description: None,
            source: EntitySource::Unknown,
            virtualization_metadata: None,
            virtualization_service_id: None,
            virtualization_interface_id: None,
            tags: Vec::new(),
            sys_descr: None,
            sys_object_id: None,
            sys_location: None,
            sys_contact: None,
            management_url: None,
            chassis_id: None,
            sys_name: None,
            manufacturer: None,
            model: None,
            serial_number: None,
            asset_tag: None,
            firmware_revision: None,
            software_revision: None,
            os: None,
            matched_device_type: None,
            spanning_tree: None,
            credential_assignments: Vec::new(),
        }
    }
}

/// The primary-address subquery the last rung of
/// [`display_name_sql`](crate::server::hosts::r#impl::name_ladder::display_name_sql) resolves
/// through, joined against whichever alias holds the `hosts` row.
///
/// `last_seen_at DESC, position ASC` over live rows is what makes the SQL faithful: it is the
/// choice [`Host::name_ladder`] makes for its address rung, so a host whose lease moved is sorted
/// under the address it is titled by, not the stale one it still holds.
macro_rules! host_primary_address_join {
    ($hosts:literal) => {
        concat!(
            "LEFT JOIN (\
                SELECT DISTINCT ON (host_id) host_id, ip_address \
                FROM ip_addresses \
                WHERE valid_to IS NULL \
                ORDER BY host_id, last_seen_at DESC, position ASC\
            ) AS primary_interface ON ",
            $hosts,
            ".id = primary_interface.host_id"
        )
    };
}
pub(crate) use host_primary_address_join;

/// The join for a query whose `hosts` row is the `hosts` table itself.
///
/// A shared `const` so the two order fields that need it cannot drift into two subqueries that
/// claim the same `primary_interface` alias while selecting different rows. `apply_ordering`
/// compares the two `join_sql()` results for equality before adding the second, so a copy-pasted
/// duplicate would still dedupe today — but only for exactly as long as the copies stay identical.
pub const PRIMARY_INTERFACE_JOIN: &str = host_primary_address_join!("hosts");

/// Each host's lowest MAC across its live IP addresses and interfaces, as `host_mac.mac_address`.
///
/// `DISTINCT ON` rather than `MIN` because Postgres has no `min(macaddr)`. One row per host keeps
/// the paginated COUNT and page slices correct; a host with no MAC gets no row, so the LEFT JOIN
/// leaves it NULL.
pub const HOST_MAC_JOIN: &str = "LEFT JOIN (\
        SELECT DISTINCT ON (host_id) host_id, mac_address \
        FROM (\
            SELECT host_id, mac_address FROM ip_addresses \
            WHERE valid_to IS NULL AND mac_address IS NOT NULL \
            UNION ALL \
            SELECT host_id, mac_address FROM interfaces \
            WHERE valid_to IS NULL AND mac_address IS NOT NULL\
        ) AS host_macs \
        ORDER BY host_id, mac_address ASC\
    ) AS host_mac ON hosts.id = host_mac.host_id";

impl HostBase {
    /// Assign the host's name if `candidate` is at least as authoritative as what is stored.
    /// Returns whether anything changed.
    ///
    /// **This and [`Self::clear_name`] are the only places the name and its source are written.**
    /// The ordering lives entirely in [`AttributeSource::rank`], so there is no per-call-site
    /// precedence to keep in sync — a caller only has to say where its name came from.
    ///
    /// Equal rank from the same source wins, which is what makes a re-sync idempotent in the useful
    /// direction: a controller rename propagates on the next discovery, while a lower rung (reverse
    /// DNS, a detected service, an address) never displaces it, and nothing displaces
    /// [`AttributeSource::Manual`].
    pub fn apply_name(&mut self, candidate: HostName) -> bool {
        self.name.apply_in_place(candidate)
    }

    /// Drop the stored name. Returns whether anything changed.
    ///
    /// A person clearing the name field. The host then displays the next rung of
    /// [`Host::name_ladder`], and the next discovery can name it again, because a blank incumbent
    /// never blocks [`Self::apply_name`].
    ///
    /// Separate from `apply_name` because that applier reads a blank candidate as a scan that
    /// learned no name, and keeps what is stored. Here the blank is the instruction.
    pub fn clear_name(&mut self) -> bool {
        if self.name.is_blank() {
            return false;
        }
        self.name = HostName::unnamed();
        true
    }

    /// Merge every discovered attribute from `incoming`, returning whether anything changed.
    ///
    /// Rank-based, not first-write-wins. Before provenance this was an `is_none()` gate, so
    /// whichever source reached a field first owned it permanently and a better reading could never
    /// land — on a switch answering both SNMP and EtherNet/IP, precedence was decided by which
    /// probe happened to finish first. What protects a value a person entered is now
    /// [`AttributeSource::Manual`] outranking everything discovery can write, rather than the
    /// accident of having got there first.
    ///
    /// **The destructure below is the point of this method.** These arms used to be written out
    /// one per field at the single call site, and a field added to `HostBase` without one compiled
    /// perfectly and then silently dropped that field on every re-scan — collected, stored once,
    /// and never refreshed. Here a new field fails to compile until it is classified: either it is
    /// a discovered attribute and gets merged, or it is named in the ignore list because something
    /// else owns it (`name` has its own entry point above, `tags` and `credential_assignments` are
    /// user state).
    pub fn apply_attributes_from(&mut self, incoming: &HostBase) -> bool {
        let HostBase {
            // Not attributes: owned by the naming ladder, by the user, or by the row itself.
            // Virtualization has its own fill-when-empty entry point below.
            name: _,
            site_id: _,
            description: _,
            source: _,
            virtualization_metadata: _,
            virtualization_service_id: _,
            virtualization_interface_id: _,
            tags: _,
            credential_assignments: _,
            // Discovered attributes.
            hostname,
            sys_descr,
            sys_object_id,
            sys_location,
            sys_contact,
            management_url,
            chassis_id,
            sys_name,
            manufacturer,
            model,
            serial_number,
            asset_tag,
            firmware_revision,
            software_revision,
            os,
            matched_device_type,
            spanning_tree,
        } = incoming;

        // A macro rather than a closure: each field is a different carrier type, so every call is
        // monomorphised separately and picks up that field's own blank rule and refreshable policy.
        let mut changed = false;
        macro_rules! merge {
            ($($field:ident),* $(,)?) => {
                $(
                    if let Some(candidate) = $field
                        && Attributed::apply(&mut self.$field, candidate.clone())
                    {
                        changed = true;
                    }
                )*
            };
        }
        merge!(
            hostname,
            sys_descr,
            sys_object_id,
            sys_location,
            sys_contact,
            management_url,
            chassis_id,
            sys_name,
            manufacturer,
            model,
            serial_number,
            asset_tag,
            firmware_revision,
            software_revision,
            os,
            matched_device_type,
            spanning_tree,
        );
        changed
    }

    /// Take the incoming hypervisor link when this host has none, returning whether it changed.
    ///
    /// Fill-when-empty rather than rank-merged: the owner carries no provenance, and a hypervisor
    /// assigned through the UI must survive every rescan. When the incoming report names the
    /// owner the host already has, its metadata refreshes (a renamed guest).
    ///
    /// A different owner moves the link only for the same guest moving: the stored metadata and
    /// the report name the same manager's guest id ([`HostVirtualization::guest_id`]), which
    /// survives a live migration (a Proxmox VMID is cluster-wide and follows the guest from node to
    /// node, as a vCenter VM id does across ESXi hosts; a container ID is the same container
    /// whichever runtime service reports it). A hand assignment never carries a guest
    /// id (the UI writes `vm_id: null`), so it is never moved.
    pub fn fill_virtualization_from(&mut self, incoming: &HostBase) -> bool {
        let Some(incoming_owner) = incoming.virtualization_service_id else {
            return false;
        };
        let take = match self.virtualization_service_id {
            None => true,
            Some(owner) if owner == incoming_owner => {
                (incoming.virtualization_metadata.is_some()
                    && self.virtualization_metadata != incoming.virtualization_metadata)
                    || (incoming.virtualization_interface_id.is_some()
                        && self.virtualization_interface_id != incoming.virtualization_interface_id)
            }
            Some(_) => {
                // Keyed by variant too, so a VMID never matches a container ID. A network identity
                // names no guest id, so an owned identity never moves.
                let guest_id = |v: &Option<HostVirtualization>| {
                    let v = v.as_ref()?;
                    Some((v.id(), v.guest_id()?.to_string()))
                };
                guest_id(&self.virtualization_metadata)
                    .is_some_and(|id| Some(id) == guest_id(&incoming.virtualization_metadata))
            }
        };
        if take {
            // The presenting interface belongs to the owner: a new owner brings its own (or none),
            // and the same owner keeps the stored one unless the report names another.
            if self.virtualization_service_id != Some(incoming_owner)
                || incoming.virtualization_interface_id.is_some()
            {
                self.virtualization_interface_id = incoming.virtualization_interface_id;
            }
            self.virtualization_service_id = Some(incoming_owner);
            self.virtualization_metadata = incoming.virtualization_metadata.clone();
        }
        take
    }

    /// Name an OS from the SNMP system strings this payload carries, matched against Recog.
    ///
    /// Matched on the server, so SNMP hosts reported by daemons that predate host OS get one from
    /// their next scan. `sysObjectID` is tried first, because Recog matches it together with
    /// `sysDescr` and those fingerprints name the Windows release; `sysDescr` alone covers the rest.
    /// `Attributed::apply` keeps any stronger reading the payload already carries, such as an SSH
    /// script's. Returns whether the OS changed.
    pub fn match_os_from_system_strings(&mut self) -> bool {
        let Some(descr) = self.sys_descr.as_ref().map(|d| d.value().0.clone()) else {
            return false;
        };
        let by_object_id = self.sys_object_id.as_ref().and_then(|oid| {
            let oid = oid.value().0.trim_start_matches('.');
            RecogDatabase::SnmpSysObjectId
                .os(&format!("{oid} {descr}"))
                .map(|os| (os, AttributeSource::SysObjectIdMatch))
        });
        let matched = by_object_id.or_else(|| {
            RecogDatabase::SnmpSysDescr
                .os(&descr)
                .map(|os| (os, AttributeSource::SysDescrMatch))
        });
        match matched {
            Some((os, source)) => {
                Attributed::apply(&mut self.os, Attributed::new(HostOsValue(os), source))
            }
            None => false,
        }
    }

    /// Refuse a daemon payload's claim that a person typed this name into Scanopy, keeping the
    /// name itself. Returns whether anything changed.
    ///
    /// A single source rather than a rank ceiling, because `Manual` is the only claim a daemon
    /// cannot make: every other source is something a daemon legitimately observed, and demoting
    /// by rank would strip the provenance off every inbound name rather than the one that is not
    /// a daemon's to assert.
    ///
    /// The value survives at `Unspecified` — the claim told us nothing believable about where the
    /// name came from, and nothing believable is exactly what `Unspecified` means. It keeps the
    /// name while letting the next real reading correct the rung.
    pub fn reject_manual_name_claim(&mut self) -> bool {
        if self.name.source() != AttributeSource::Manual {
            return false;
        }
        self.name = self.name.clone().clamped_to(AttributeSource::Unspecified);
        true
    }

    /// [`Self::reject_manual_name_claim`] for every other attributed fact. A person can type a
    /// manufacturer, a device type or a location, and `Manual` outranks every scan, so a payload
    /// claiming it would freeze the value against the person's own edits. Returns whether
    /// anything changed.
    pub fn reject_manual_attribute_claims(&mut self) -> bool {
        fn clamp<T: crate::server::shared::attribution::AttributeValue>(
            slot: &mut Option<Attributed<T>>,
        ) -> bool {
            match slot.take() {
                Some(v) if v.source() == AttributeSource::Manual => {
                    *slot = Some(v.clamped_to(AttributeSource::Unspecified));
                    true
                }
                other => {
                    *slot = other;
                    false
                }
            }
        }
        let mut rejected = false;
        rejected |= clamp(&mut self.hostname);
        rejected |= clamp(&mut self.sys_descr);
        rejected |= clamp(&mut self.sys_object_id);
        rejected |= clamp(&mut self.sys_location);
        rejected |= clamp(&mut self.sys_contact);
        rejected |= clamp(&mut self.management_url);
        rejected |= clamp(&mut self.chassis_id);
        rejected |= clamp(&mut self.sys_name);
        rejected |= clamp(&mut self.manufacturer);
        rejected |= clamp(&mut self.model);
        rejected |= clamp(&mut self.serial_number);
        rejected |= clamp(&mut self.asset_tag);
        rejected |= clamp(&mut self.firmware_revision);
        rejected |= clamp(&mut self.software_revision);
        rejected |= clamp(&mut self.os);
        rejected |= clamp(&mut self.matched_device_type);
        rejected |= clamp(&mut self.spanning_tree);
        rejected
    }

    /// Drop a name that is really an identifier copied into `name`. Returns whether anything
    /// changed.
    ///
    /// Daemons up to v0.17.14 sent the hostname again as the name, and the address as an
    /// `OwnAddress` name. The same payload carries each in its own column, which is where the
    /// placement rule in [`super::name`] keeps identifiers, so the copy is dropped rather than
    /// stored twice.
    pub fn drop_identifier_copy(&mut self) -> bool {
        if !crate::server::hosts::r#impl::name::is_identifier_copy(self.name.source()) {
            return false;
        }
        self.name = HostName::unnamed();
        true
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Eq, Default, ToSchema, Validate)]
#[schema(example = crate::server::shared::types::examples::host)]
pub struct Host {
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
    /// SCD2: when this row version became live. Equal to `created_at` for
    /// rows that have never ridden a snapshot; advanced to the snapshot's
    /// `taken_at` for live rows after a site snapshot fires.
    #[serde(default)]
    #[schema(read_only)]
    pub valid_from: DateTime<Utc>,
    /// SCD2: when this row was closed by a snapshot. NULL = currently live.
    #[serde(default)]
    #[schema(read_only)]
    pub valid_to: Option<DateTime<Utc>>,
    /// Lineage pointer on closed historical rows back to the live row whose
    /// state they capture. NULL on live rows.
    #[serde(default)]
    #[schema(read_only)]
    pub lineage_id: Option<Uuid>,
    /// Last successful natural-key match by daemon discovery against this
    /// live row. Refreshed every scan, regardless of field changes.
    #[serde(default)]
    #[schema(read_only)]
    pub last_seen_at: DateTime<Utc>,
    /// Discovery (historical row) that last touched this entity. Populated
    /// post-terminal by the per-entity-service subscriber on
    /// `DiscoveryProcessed`. NULL until the first successful discovery
    /// session terminates after this row was created.
    #[serde(default)]
    #[schema(read_only)]
    pub last_discovery_id: Option<Uuid>,
    /// Discovery (historical row) that first observed this entity. Set once
    /// (post-terminal); immutable thereafter via the `IS NULL` guard in
    /// `update_discovery_fks`.
    #[serde(default)]
    #[schema(read_only)]
    pub first_discovery_id: Option<Uuid>,
    /// When a person dismissed this unconfirmed host. A dismissed host is left out of lists,
    /// topology and warnings, and its MAC or chassis id is not minted again. Cleared when a scan
    /// reaches the device.
    #[serde(default)]
    #[schema(read_only)]
    pub dismissed_at: Option<DateTime<Utc>>,
    #[serde(flatten)]
    #[validate(nested)]
    pub base: HostBase,
}

impl Hash for Host {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl PartialEq for Host {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Display for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {:?}", self.base.name, self.id)
    }
}

impl Host {
    /// Refuse a change to a host that is still unconfirmed. Until a person confirms, merges or
    /// dismisses it, those are the only things to do with it, so editing, deleting, rescanning or
    /// merging another host into it are turned away rather than half-settling it.
    pub fn require_confirmed(
        &self,
    ) -> Result<(), crate::server::shared::types::api::ValidationError> {
        if self.base.source.confirmation().is_unconfirmed() {
            return Err(crate::server::shared::types::api::ValidationError::new(
                "This host is unconfirmed. Confirm, merge or dismiss it first.",
            ));
        }
        Ok(())
    }

    pub fn new(base: HostBase) -> Self {
        let now = crate::server::shared::clock::now();
        Self {
            id: uuid::Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            dismissed_at: None,
            base,
        }
    }
}

impl crate::server::shared::events::log::EntityLog for Host {}

impl ChangeTriggersTopologyStaleness<Host> for Host {
    fn triggers_staleness(&self, other: Option<Host>) -> bool {
        if let Some(other_host) = other {
            // The value only: a better source for the same hostname redraws nothing.
            attribution::text_of(&self.base.hostname)
                != attribution::text_of(&other_host.base.hostname)
                || self.base.virtualization_metadata != other_host.base.virtualization_metadata
                || self.base.virtualization_service_id != other_host.base.virtualization_service_id
                || self.base.virtualization_interface_id
                    != other_host.base.virtualization_interface_id
        } else {
            true
        }
    }
}

#[cfg(test)]
#[path = "tests/base_tests.rs"]
mod tests;
