//! Host updates and child (IP/port/service) synchronization.
use super::*;
use crate::server::interface_neighbors::r#impl::base::{InterfaceNeighborRow, discovery_covers};
use crate::server::shared::relations as R;

impl HostService {
    /// Update a host from an UpdateHostRequest
    /// Optionally syncs ip_addresses and ports if provided in the request.
    pub async fn update_from_request(
        &self,
        request: UpdateHostRequest,
        authentication: AuthenticatedEntity,
    ) -> Result<HostResponse> {
        // Get existing host
        let existing = self
            .get_by_id(&request.id)
            .await?
            .ok_or_else(|| anyhow!("Host '{}' not found", request.id))?;
        existing.require_confirmed()?;

        let site_id = existing.base.site_id;
        let UpdateHostRequest {
            id,
            name,
            hostname,
            description,
            virtualization_metadata,
            virtualization_service_id,
            virtualization_interface_id,
            tags,
            expected_updated_at: _,
            manufacturer,
            model,
            serial_number,
            asset_tag,
            sys_location,
            sys_contact,
            management_url,
            os,
            device_type,
            ip_addresses,
            ports,
            services,
            interfaces,
            interface_neighbours,
            credential_assignments,
        } = request;

        // Optimistic locking: check if host was modified since user loaded it
        // Compare at microsecond precision since PostgreSQL TIMESTAMPTZ truncates nanoseconds
        if let Some(expected) = request.expected_updated_at
            && existing.updated_at.timestamp_micros() != expected.timestamp_micros()
        {
            tracing::warn!(
                host_id = %id,
                expected = %expected,
                actual = %existing.updated_at,
                "Host update conflict - host was modified since user loaded it"
            );
            return Err(ValidationError::new(format!(
                "Host was modified by another process (possibly discovery). \
                     Please reload and try again. Expected: {}, Actual: {}",
                expected, existing.updated_at
            ))
            .into());
        }

        // Same reason as the create path: an unresolvable virtualizing service must come back as
        // a validation error, not a foreign-key 500.
        self.validate_virtualization_service(virtualization_service_id)
            .await?;
        self.validate_virtualization_interface(
            site_id,
            virtualization_service_id,
            virtualization_interface_id,
        )
        .await?;

        let mut updated_host = Host {
            id,
            created_at: existing.created_at,
            updated_at: crate::server::shared::clock::now(),
            valid_from: existing.valid_from,
            valid_to: existing.valid_to,
            lineage_id: existing.lineage_id,
            last_seen_at: existing.last_seen_at,
            last_discovery_id: existing.last_discovery_id,
            first_discovery_id: existing.first_discovery_id,
            dismissed_at: existing.dismissed_at,
            base: HostBase {
                // Carried over, then reconciled below — the request alone cannot say whether a
                // person renamed the host or merely saved some other field.
                name: existing.base.name.clone(),
                site_id,
                source: existing.base.source,
                // Carried over and reconciled below, for the same reason as the name.
                hostname: existing.base.hostname.clone(),
                description,
                virtualization_metadata,
                virtualization_service_id,
                virtualization_interface_id,
                tags: tags.clone(),
                // Preserve existing SNMP fields on update
                sys_descr: existing.base.sys_descr.clone(),
                sys_object_id: existing.base.sys_object_id.clone(),
                sys_location: existing.base.sys_location.clone(),
                sys_contact: existing.base.sys_contact.clone(),
                management_url: existing.base.management_url.clone(),
                chassis_id: existing.base.chassis_id.clone(),
                sys_name: existing.base.sys_name.clone(),
                manufacturer: existing.base.manufacturer.clone(),
                model: existing.base.model.clone(),
                serial_number: existing.base.serial_number.clone(),
                asset_tag: existing.base.asset_tag.clone(),
                firmware_revision: existing.base.firmware_revision.clone(),
                software_revision: existing.base.software_revision.clone(),
                os: existing.base.os.clone(),
                matched_device_type: existing.base.matched_device_type.clone(),
                spanning_tree: existing.base.spanning_tree.clone(),
                credential_assignments: credential_assignments
                    .unwrap_or_else(|| existing.base.credential_assignments.clone()),
            },
        };

        // Only an actual change of the name is a person naming the host. The edit modal PUTs the
        // whole object, so stamping `Manual` on every save would freeze a derived name — a host
        // named after its detected service could then never adopt its controller's name because
        // someone once edited its description.
        //
        // A blank name is a person handing naming back to discovery. `apply_name` would read it as
        // "no name to offer" and keep the stored one, so it is cleared explicitly.
        if name.trim().is_empty() {
            updated_host.base.clear_name();
        } else if updated_host.base.name.value().as_str() != name {
            updated_host.base.apply_name(HostName::manual(name));
        }

        // The same rule for the hostname: the edit modal sends the stored value back on every
        // save, so only an actual change is a person asserting one. Blank clears it.
        let requested_hostname = hostname
            .map(|h| h.trim().to_string())
            .filter(|h| !h.is_empty());
        if requested_hostname != attribution::text_of(&updated_host.base.hostname) {
            updated_host.base.hostname = requested_hostname
                .map(|h| Attributed::new(HostHostnameValue(h), AttributeSource::Manual));
        }

        // The device facts follow the same rule, and are left alone when the request omits them.
        let base = &mut updated_host.base;
        apply_typed_text(&mut base.manufacturer, manufacturer, HostManufacturerValue);
        apply_typed_text(&mut base.model, model, HostModelValue);
        apply_typed_text(
            &mut base.serial_number,
            serial_number,
            HostSerialNumberValue,
        );
        apply_typed_text(&mut base.asset_tag, asset_tag, HostAssetTagValue);
        apply_typed_text(&mut base.sys_location, sys_location, HostSysLocationValue);
        apply_typed_text(&mut base.sys_contact, sys_contact, HostSysContactValue);
        apply_typed_text(
            &mut base.management_url,
            management_url,
            HostManagementUrlValue,
        );
        if let Some(os) = os
            && base.os.as_ref().map(|v| &v.value().0) != Some(&os)
        {
            base.os = Some(Attributed::new(HostOsValue(os), AttributeSource::Manual));
        }
        if let Some(device_type) = device_type {
            base.matched_device_type =
                apply_typed_device_type(base.matched_device_type.take(), device_type);
        }

        if let Some(org_id) = authentication.organization_id() {
            self.entity_tag_service
                .set_tags(id, EntityDiscriminants::Host, tags, org_id)
                .await?;
        }

        let updated = self
            .update(
                &mut updated_host,
                authentication.clone(),
                UpdateReason::EntityRequested,
            )
            .await?;

        // Sync ip_addresses only if provided (None means preserve existing)
        if let Some(ip_addresses) = ip_addresses {
            self.sync_ip_addresses(&updated.id, &site_id, ip_addresses, authentication.clone())
                .await?;
        }

        // Sync ports only if provided (None means preserve existing)
        if let Some(ports) = ports {
            self.sync_ports(&updated.id, &site_id, ports, authentication.clone())
                .await?;
        }

        // Sync services only if provided (None means preserve existing)
        if let Some(services) = services {
            self.sync_services(&updated.id, &site_id, services, authentication.clone())
                .await?;
        }

        // Sync interfaces only if provided (None means preserve existing)
        if let Some(interfaces) = interfaces {
            self.sync_interfaces(&updated.id, &site_id, interfaces, authentication.clone())
                .await?;
        }

        // After the interfaces, since a person can set a neighbour on an interface this request
        // creates.
        if let Some(interface_neighbours) = interface_neighbours {
            self.sync_interface_neighbours(&updated.id, &site_id, interface_neighbours)
                .await?;
        }

        // Load fresh children after sync
        let (ip_addresses, ports, services, interfaces) =
            self.load_children_for_host(&updated.id).await?;

        Ok(HostResponse::from_host_with_children(
            updated,
            ip_addresses,
            ports,
            services,
            interfaces,
        ))
    }

    /// Sync ip_addresses for a host: delete removed, update existing, create new.
    /// Client provides UUIDs - if ID exists for this host, update; if not, create.
    async fn sync_ip_addresses(
        &self,
        host_id: &Uuid,
        site_id: &Uuid,
        inputs: Vec<IPAddressInput>,
        authentication: AuthenticatedEntity,
    ) -> Result<()> {
        use std::collections::HashSet;

        // Get existing ip_addresses for this host (needed for position resolution)
        let existing = self.ip_address_service.get_for_host(host_id).await?;
        let existing_ids: HashSet<Uuid> = existing.iter().map(|i| i.id).collect();

        // Resolve and validate positions
        let mut inputs = inputs;
        resolve_and_validate_input_positions(&mut inputs, &existing, "ip_address")
            .map_err(|e| ValidationError::new(e.message))?;

        // All input IDs (client-provided)
        let input_ids: HashSet<Uuid> = inputs.iter().map(|i| i.id).collect();

        // Delete ip_addresses that are not in the input list
        let to_delete: Vec<Uuid> = existing_ids.difference(&input_ids).copied().collect();
        if !to_delete.is_empty() {
            self.ip_address_service
                .delete_many(
                    &to_delete,
                    authentication.clone(),
                    DeletionReason::EntityRequested,
                )
                .await?;
        }

        // Process each input - create or update based on whether ID exists for this host
        for input in inputs {
            let id = input.id;
            let mut ip_address = input.into_ip_address(*host_id, *site_id);

            if existing_ids.contains(&id) {
                // Update existing interface - preserve created_at from existing
                if let Some(existing_iface) = existing.iter().find(|i| i.id == id) {
                    ip_address.preserve_immutable_fields(existing_iface);
                }

                self.ip_address_service
                    .update(
                        &mut ip_address,
                        authentication.clone(),
                        UpdateReason::EntityRequested,
                    )
                    .await?;
            } else {
                // Create new interface with client-provided ID
                self.ip_address_service
                    .create(ip_address, authentication.clone())
                    .await?;
            }
        }

        Ok(())
    }

    /// Sync ports for a host: delete removed, create new, update existing.
    /// Client provides UUIDs - if ID exists for this host, update; if not, create.
    async fn sync_ports(
        &self,
        host_id: &Uuid,
        site_id: &Uuid,
        inputs: Vec<PortInput>,
        authentication: AuthenticatedEntity,
    ) -> Result<()> {
        use std::collections::HashSet;

        // Get existing ports for this host
        let existing = self.port_service.get_for_host(host_id).await?;
        let existing_ids: HashSet<Uuid> = existing.iter().map(|p| p.id).collect();

        // All input IDs (client-provided)
        let input_ids: HashSet<Uuid> = inputs.iter().map(|p| p.id).collect();

        // Delete ports that are not in the input list
        let to_delete: Vec<Uuid> = existing_ids.difference(&input_ids).copied().collect();
        if !to_delete.is_empty() {
            self.port_service
                .delete_many(
                    &to_delete,
                    authentication.clone(),
                    DeletionReason::EntityRequested,
                )
                .await?;
        }

        // Process each input - create or update based on whether ID exists for this host
        for input in inputs {
            let id = input.id;
            let mut port = input.into_port(*host_id, *site_id);

            if existing_ids.contains(&id) {
                // Update existing port - preserve created_at from existing
                if let Some(existing_port) = existing.iter().find(|p| p.id == id) {
                    port.preserve_immutable_fields(existing_port);
                }

                self.port_service
                    .update(
                        &mut port,
                        authentication.clone(),
                        UpdateReason::EntityRequested,
                    )
                    .await?;
            } else {
                // Create new port with client-provided ID
                self.port_service
                    .create(port, authentication.clone())
                    .await?;
            }
        }

        Ok(())
    }

    /// Sync the interfaces a person made on a host: delete removed, update existing, create new.
    /// Client provides UUIDs - if ID exists for this host, update; if not, create.
    ///
    /// An interface a scan or integration reported is left as it is, named in the list or not:
    /// the input carries none of its discovered fields (forwarding table, VLANs, sources), so
    /// writing it back from the input would erase them.
    async fn sync_interfaces(
        &self,
        host_id: &Uuid,
        site_id: &Uuid,
        inputs: Vec<InterfaceInput>,
        authentication: AuthenticatedEntity,
    ) -> Result<()> {
        use std::collections::HashSet;

        // Get existing interfaces for this host, and those of them a person made
        let existing = self.interface_service.get_for_host(host_id).await?;
        let existing_ids: HashSet<Uuid> = existing.iter().map(|i| i.id).collect();
        let manual_ids: HashSet<Uuid> = existing
            .iter()
            .filter(|i| i.base.interface_source == AttributeSource::Manual)
            .map(|i| i.id)
            .collect();
        let inputs: Vec<InterfaceInput> = inputs
            .into_iter()
            .filter(|i| !existing_ids.contains(&i.id) || manual_ids.contains(&i.id))
            .collect();

        // All input IDs (client-provided)
        let input_ids: HashSet<Uuid> = inputs.iter().map(|i| i.id).collect();

        // Delete person-made interfaces that are not in the input list
        let to_delete: Vec<Uuid> = manual_ids.difference(&input_ids).copied().collect();
        if !to_delete.is_empty() {
            self.interface_service
                .delete_many(
                    &to_delete,
                    authentication.clone(),
                    DeletionReason::EntityRequested,
                )
                .await?;
        }

        // Process each input - create or update based on whether ID exists for this host
        for input in inputs {
            let id = input.id;
            let mut interface = input.into_interface(*host_id, *site_id);

            if existing_ids.contains(&id) {
                // Update existing interface - preserve created_at from existing
                if let Some(existing_iface) = existing.iter().find(|i| i.id == id) {
                    interface.preserve_immutable_fields(existing_iface);
                }

                self.interface_service
                    .update(
                        &mut interface,
                        authentication.clone(),
                        UpdateReason::EntityRequested,
                    )
                    .await?;
            } else {
                // Create new interface with client-provided ID
                self.interface_service
                    .create(interface, authentication.clone())
                    .await?;
            }
        }

        Ok(())
    }

    /// Make each listed interface's person-set neighbours match its list: rows missing from it
    /// are removed, new devices are set. A changed device interface is a different link, so its
    /// old row goes and a new one is set. Neighbours discovery resolved are never touched.
    async fn sync_interface_neighbours(
        &self,
        host_id: &Uuid,
        site_id: &Uuid,
        inputs: Vec<InterfaceNeighboursInput>,
    ) -> Result<()> {
        use std::collections::HashSet;

        let own_interfaces: HashSet<Uuid> = self
            .interface_service
            .get_for_host(host_id)
            .await?
            .into_iter()
            .map(|i| i.id)
            .collect();
        let now = crate::server::shared::clock::now();

        // Every port is checked before any is written, so a refused save changes nothing.
        let mut checked = Vec::with_capacity(inputs.len());
        for input in inputs {
            if !own_interfaces.contains(&input.interface_id) {
                return Err(ValidationError::new(format!(
                    "Interface {} is not one of this host's interfaces",
                    input.interface_id
                ))
                .into());
            }
            let stored = self
                .interface_neighbor_service
                .resolved_for_interface(&input.interface_id)
                .await?;
            self.check_set_devices(&input, &stored).await?;
            checked.push((input, stored));
        }

        for (input, stored) in checked {
            let desired: HashSet<Neighbor> = input
                .neighbours
                .iter()
                .map(|n| match n.interface_id {
                    Some(far_interface) => Neighbor::Interface(far_interface),
                    None => Neighbor::Host(n.host_id),
                })
                .collect();

            let mut kept: HashSet<Neighbor> = HashSet::new();
            for row in stored
                .iter()
                .filter(|row| row.source == AttributeSource::Manual)
            {
                if desired.contains(&row.neighbor) {
                    kept.insert(row.neighbor);
                } else {
                    self.interface_neighbor_service
                        .remove_manual_neighbor(input.interface_id, row.id)
                        .await?;
                }
            }
            for neighbor in desired.difference(&kept) {
                self.interface_neighbor_service
                    .set_manual_neighbor(*site_id, input.interface_id, *neighbor, now)
                    .await?;
            }
        }
        Ok(())
    }

    /// Refuses a port's list of person-set devices when it names one device twice, or when a
    /// new or changed entry repeats a link discovery already found there (see
    /// [`discovery_covers`]). An entry already stored passes as it is: discovery reaching it
    /// after it was set raises the "Discovered too" warning instead, and must not block saving
    /// the host.
    async fn check_set_devices(
        &self,
        input: &InterfaceNeighboursInput,
        stored: &[InterfaceNeighborRow],
    ) -> Result<()> {
        let mut devices = HashSet::new();
        if !input.neighbours.iter().all(|n| devices.insert(n.host_id)) {
            return Err(ValidationError::new(
                "A device can be set once per port. Change its interface instead",
            )
            .into());
        }

        let (manual, found): (Vec<&InterfaceNeighborRow>, Vec<&InterfaceNeighborRow>) = stored
            .iter()
            .partition(|row| row.source == AttributeSource::Manual);
        let far_interface_ids: Vec<Uuid> = found
            .iter()
            .filter_map(|row| row.neighbor.interface_id())
            .collect();
        let host_of_interface: HashMap<Uuid, Uuid> = if far_interface_ids.is_empty() {
            HashMap::new()
        } else {
            self.interface_service
                .get_all(StorableFilter::<Interface>::new_from_entity_ids(
                    &far_interface_ids,
                ))
                .await?
                .into_iter()
                .map(|i| (i.id, i.base.host_id))
                .collect()
        };
        let discovered: Vec<(Uuid, Option<Uuid>)> = found
            .iter()
            .filter_map(|row| match row.neighbor {
                Neighbor::Host(host) => Some((host, None)),
                Neighbor::Interface(id) => host_of_interface.get(&id).map(|h| (*h, Some(id))),
            })
            .collect();

        for entry in &input.neighbours {
            let neighbor = match entry.interface_id {
                Some(far_interface) => Neighbor::Interface(far_interface),
                None => Neighbor::Host(entry.host_id),
            };
            let already_stored = manual.iter().any(|row| row.neighbor == neighbor);
            if !already_stored
                && discovered
                    .iter()
                    .any(|found| discovery_covers(*found, (entry.host_id, entry.interface_id)))
            {
                return Err(ValidationError::new(
                    "Discovery already connects this device to that port",
                )
                .into());
            }
        }
        Ok(())
    }

    /// Sync services for a host: delete removed, update existing, create new.
    /// Client provides UUIDs - if ID exists for this host, update; if not, create.
    async fn sync_services(
        &self,
        host_id: &Uuid,
        site_id: &Uuid,
        inputs: Vec<ServiceInput>,
        authentication: AuthenticatedEntity,
    ) -> Result<()> {
        use std::collections::HashSet;

        // Get existing services for this host (needed for position resolution)
        let existing = self
            .service_service
            .get_for(&R::SERVICE_HOST.at(*host_id))
            .await?;
        let existing_ids: HashSet<Uuid> = existing.iter().map(|s| s.id).collect();

        // Checked before anything is written: the services below are saved one by one.
        if inputs
            .iter()
            .any(|i| i.service_definition.is_none() && !existing_ids.contains(&i.id))
        {
            return Err(ValidationError::new("A new service needs a service_definition").into());
        }

        // Resolve and validate positions
        let mut inputs = inputs;
        resolve_and_validate_input_positions(&mut inputs, &existing, "service")
            .map_err(|e| ValidationError::new(e.message))?;

        // All input IDs (client-provided)
        let input_ids: HashSet<Uuid> = inputs.iter().map(|s| s.id).collect();

        // Delete services that are not in the input list
        let to_delete: Vec<Uuid> = existing_ids.difference(&input_ids).copied().collect();
        if !to_delete.is_empty() {
            self.service_service
                .delete_many(
                    &to_delete,
                    authentication.clone(),
                    DeletionReason::EntityRequested,
                )
                .await?;
        }
        // Deleting a runtime deletes its containers. One still in the form went with it, so it
        // is neither updated nor recreated.
        let existing_ids: HashSet<Uuid> = if to_delete.is_empty() {
            existing_ids
        } else {
            let live: HashSet<Uuid> = self
                .service_service
                .get_for(&R::SERVICE_HOST.at(*host_id))
                .await?
                .iter()
                .map(|s| s.id)
                .collect();
            inputs.retain(|input| !existing_ids.contains(&input.id) || live.contains(&input.id));
            live
        };

        // Partition inputs: services losing port bindings must be processed first.
        // This ensures bindings are freed in DB before other services try to claim them,
        // which is required for port transfers between services to work correctly.
        let (losing_bindings, others): (Vec<_>, Vec<_>) = inputs.into_iter().partition(|input| {
            if let Some(existing_svc) = existing.iter().find(|s| s.id == input.id) {
                // Get current port binding keys (port_id, ip_address_id)
                let current_ports: HashSet<_> = existing_svc
                    .base
                    .bindings
                    .iter()
                    .filter_map(|b| match &b.base.binding_type {
                        BindingType::Port {
                            port_id,
                            ip_address_id,
                        } => Some((*port_id, *ip_address_id)),
                        _ => None,
                    })
                    .collect();

                // Get input port binding keys
                let input_ports: HashSet<_> = input
                    .bindings
                    .iter()
                    .filter_map(|b| match b {
                        BindingInput::Port {
                            port_id,
                            ip_address_id,
                            ..
                        } => Some((*port_id, *ip_address_id)),
                        _ => None,
                    })
                    .collect();

                // Service is "losing" if it has ports in DB that aren't in input
                current_ports.difference(&input_ports).next().is_some()
            } else {
                false // New service, not losing anything
            }
        });

        // Process losing-bindings services first, then others
        let ordered_inputs = losing_bindings.into_iter().chain(others);

        // Process each input - create or update based on whether ID exists for this host
        for input in ordered_inputs {
            let id = input.id;
            // For new services, source is Manual (API-created)
            // For existing services, we'll preserve their source below
            let stored = existing.iter().find(|s| s.id == id);
            let mut service =
                input.into_service(*host_id, *site_id, EntitySource::Manual, stored)?;

            if existing_ids.contains(&id) {
                // Update existing service - preserve immutable fields
                if let Some(existing_svc) = stored {
                    service.preserve_immutable_fields(existing_svc);
                    // Also preserve source - can't change via API
                    service.base.source = existing_svc.base.source.clone();
                }

                self.service_service
                    .update(
                        &mut service,
                        authentication.clone(),
                        UpdateReason::EntityRequested,
                    )
                    .await?;
            } else {
                // Create new service with client-provided ID
                self.service_service
                    .create(service, authentication.clone())
                    .await?;
            }
        }

        Ok(())
    }
}

use crate::server::hosts::r#impl::device_type::DeviceType;

impl HostService {
    /// A person vouches for an unconfirmed host: it becomes `Manual`, which is what a host a
    /// person created is. Confirming an already confirmed host is refused, as there is nothing
    /// to settle.
    pub async fn confirm_host(
        &self,
        id: Uuid,
        authentication: AuthenticatedEntity,
    ) -> Result<HostResponse> {
        let host = self.unconfirmed_host(id).await?;
        let [response] = self
            .confirm_hosts(vec![host], authentication)
            .await?
            .try_into()
            .map_err(|_| anyhow!("Host '{}' not found", id))?;
        Ok(response)
    }

    /// A person sets an unconfirmed host aside. The row stays, so the next scan sees its MAC or
    /// chassis id and does not mint it again; lists, topology and warnings leave it out. A scan
    /// that reaches the device clears the dismissal (`preserve_immutable_fields`).
    pub async fn dismiss_host(
        &self,
        id: Uuid,
        authentication: AuthenticatedEntity,
    ) -> Result<HostResponse> {
        let host = self.unconfirmed_host(id).await?;
        let [response] = self
            .dismiss_hosts(vec![host], authentication)
            .await?
            .try_into()
            .map_err(|_| anyhow!("Host '{}' not found", id))?;
        Ok(response)
    }

    /// `confirm_host` for several hosts the caller has already checked access to. Nothing is
    /// written unless every host is unconfirmed.
    pub async fn confirm_hosts(
        &self,
        hosts: Vec<Host>,
        authentication: AuthenticatedEntity,
    ) -> Result<Vec<HostResponse>> {
        self.settle_unconfirmed(hosts, authentication, |host| {
            host.base.source = EntitySource::Manual;
            host.dismissed_at = None;
        })
        .await
    }

    /// `dismiss_host` for several hosts the caller has already checked access to. Nothing is
    /// written unless every host is unconfirmed.
    pub async fn dismiss_hosts(
        &self,
        hosts: Vec<Host>,
        authentication: AuthenticatedEntity,
    ) -> Result<Vec<HostResponse>> {
        let now = crate::server::shared::clock::now();
        self.settle_unconfirmed(hosts, authentication, |host| {
            host.dismissed_at = Some(now);
        })
        .await
    }

    async fn unconfirmed_host(&self, id: Uuid) -> Result<Host> {
        self.get_by_id(&id)
            .await?
            .ok_or_else(|| anyhow!("Host '{}' not found", id))
    }

    async fn settle_unconfirmed(
        &self,
        hosts: Vec<Host>,
        authentication: AuthenticatedEntity,
        settle: impl Fn(&mut Host),
    ) -> Result<Vec<HostResponse>> {
        let several = hosts.len() > 1;
        for host in &hosts {
            if !host.base.source.confirmation().is_unconfirmed() {
                let message = if several {
                    // An unconfirmed host is rarely named by an address, so the ladder without
                    // them names it as the list does.
                    let name = host
                        .display_name(std::iter::empty())
                        .unwrap_or_else(|| host.id.to_string());
                    format!("\"{name}\" is already confirmed. Leave it out of the selection.")
                } else {
                    "This host is already confirmed.".to_string()
                };
                return Err(ValidationError::new(&message).into());
            }
        }
        let ids: Vec<Uuid> = hosts.iter().map(|h| h.id).collect();
        for mut host in hosts {
            settle(&mut host);
            self.update(
                &mut host,
                authentication.clone(),
                UpdateReason::EntityRequested,
            )
            .await?;
        }
        let mut responses = Vec::with_capacity(ids.len());
        for id in &ids {
            responses.push(
                self.get_host_response(id)
                    .await?
                    .ok_or_else(|| anyhow!("Host '{}' not found", id))?,
            );
        }
        Ok(responses)
    }
}

/// A text fact a person may type: `None` leaves the stored value, blank clears it, and a value
/// that differs from the stored one is recorded as `Manual`. The edit modal sends every fact back
/// on each save, so an unchanged value keeps the source that produced it.
fn apply_typed_text<V>(
    slot: &mut Option<Attributed<V>>,
    requested: Option<String>,
    wrap: impl Fn(String) -> V,
) where
    V: crate::server::shared::attribution::AttributeValue + std::fmt::Display,
{
    let Some(requested) = requested else {
        return;
    };
    let requested = requested.trim().to_string();
    if requested.is_empty() {
        *slot = None;
    } else if attribution::text_of(slot).as_deref() != Some(requested.as_str()) {
        *slot = Some(Attributed::new(wrap(requested), AttributeSource::Manual));
    }
}

/// The device type a person chose. `Unidentified` hands it back to discovery by clearing a typed
/// value; any other choice is recorded as `Manual`, which `Host::device_type` ranks above every
/// inference.
fn apply_typed_device_type(
    stored: Option<HostMatchedDeviceTypeAttributed>,
    requested: DeviceType,
) -> Option<HostMatchedDeviceTypeAttributed> {
    if requested == DeviceType::Unidentified {
        return stored.filter(|v| v.source() != AttributeSource::Manual);
    }
    if stored
        .as_ref()
        .is_some_and(|v| v.value().0 == requested && v.source() == AttributeSource::Manual)
    {
        return stored;
    }
    Some(Attributed::new(
        HostMatchedDeviceTypeValue(requested),
        AttributeSource::Manual,
    ))
}

#[cfg(test)]
mod typed_fact_tests {
    use super::*;

    fn read() -> Option<Attributed<HostManufacturerValue>> {
        Some(Attributed::new(
            HostManufacturerValue("Hirschmann".into()),
            AttributeSource::ForwardingTable,
        ))
    }

    #[test]
    fn an_omitted_fact_keeps_what_discovery_read() {
        let mut slot = read();
        apply_typed_text(&mut slot, None, HostManufacturerValue);
        assert_eq!(slot, read());
    }

    #[test]
    fn a_fact_sent_back_unchanged_keeps_its_source() {
        let mut slot = read();
        apply_typed_text(&mut slot, Some("Hirschmann".into()), HostManufacturerValue);
        assert_eq!(slot, read());
    }

    #[test]
    fn a_typed_fact_is_manual_and_a_blank_one_clears() {
        let mut slot = None;
        apply_typed_text(&mut slot, Some("Hirschmann".into()), HostManufacturerValue);
        assert_eq!(
            slot.as_ref().map(|v| v.source()),
            Some(AttributeSource::Manual)
        );
        apply_typed_text(&mut slot, Some("  ".into()), HostManufacturerValue);
        assert_eq!(slot, None);
    }

    #[test]
    fn choosing_unidentified_hands_a_typed_device_type_back_to_discovery() {
        let typed = apply_typed_device_type(None, DeviceType::Switch);
        assert_eq!(
            typed.as_ref().map(|v| v.source()),
            Some(AttributeSource::Manual)
        );
        assert_eq!(
            apply_typed_device_type(typed, DeviceType::Unidentified),
            None
        );
    }
}
