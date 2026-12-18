//! Constructor, query helpers, response builders, and child loading.
use super::*;

impl HostService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        storage: Arc<GenericPostgresStorage<Host>>,
        ip_address_service: Arc<IPAddressService>,
        port_service: Arc<PortService>,
        service_service: Arc<ServiceService>,
        interface_service: Arc<InterfaceService>,
        interface_neighbor_service: Arc<InterfaceNeighborService>,
        daemon_service: Arc<DaemonService>,
        credential_service: Arc<CredentialService>,
        subnet_service: Arc<SubnetService>,
        vlan_service: Arc<VlanService>,
        site_service: Arc<SiteService>,
        organization_service: Arc<OrganizationService>,
        event_bus: Arc<EventBus>,
        entity_tag_service: Arc<EntityTagService>,
        tag_service: Arc<crate::server::tags::service::TagService>,
        warning_service: Arc<crate::server::discovery_warnings::service::DiscoveryWarningService>,
    ) -> Self {
        Self {
            storage,
            ip_address_service,
            port_service,
            service_service,
            interface_service,
            interface_neighbor_service,
            daemon_service,
            credential_service,
            subnet_service,
            vlan_service,
            site_service,
            organization_service,
            event_bus,
            entity_tag_service,
            tag_service,
            warning_service,
        }
    }

    /// Get ports for a specific host
    pub async fn get_ports_for_host(&self, host_id: &Uuid) -> Result<Vec<Port>> {
        self.port_service.get_for_host(host_id).await
    }

    /// Get ip_addresses for a specific host
    pub async fn get_ip_addresses_for_host(&self, host_id: &Uuid) -> Result<Vec<IPAddress>> {
        self.ip_address_service.get_for_host(host_id).await
    }

    // =========================================================================
    // HostResponse builders (load children for API responses)
    // =========================================================================

    /// Get a single host with all children hydrated for API response
    pub async fn get_host_response(&self, id: &Uuid) -> Result<Option<HostResponse>> {
        let mut host = match self.get_by_id(id).await? {
            Some(h) => h,
            None => return Ok(None),
        };

        // Hydrate tags from junction table
        let tags = self
            .entity_tag_service
            .get_tags(id, &EntityDiscriminants::Host)
            .await?;
        host.base.tags = tags;

        let (ip_addresses, ports, services, interfaces) =
            self.load_children_for_host(&host.id).await?;
        let mut response = [HostResponse::from_host_with_children(
            host,
            ip_addresses,
            ports,
            services,
            interfaces,
        )];
        self.place_in_virtualization_trees(&mut response).await?;
        self.place_in_tiers(&mut response, None).await?;
        self.fill_unconfirmed_evidence(&mut response).await?;
        let [response] = response;
        Ok(Some(response))
    }

    /// Get all hosts with all children hydrated for API response
    pub async fn get_all_host_responses(
        &self,
        filter: StorableFilter<Host>,
    ) -> Result<Vec<HostResponse>> {
        let hosts = self.get_all(filter).await?;
        if hosts.is_empty() {
            return Ok(vec![]);
        }

        let host_ids: Vec<Uuid> = hosts.iter().map(|h| h.id).collect();
        let (ip_addresses_map, ports_map, services_map, interfaces_map) =
            self.load_children_for_hosts(&host_ids, None).await?;

        // Hydrate tags from junction table
        let tags_map = self
            .entity_tag_service
            .get_tags_map(&host_ids, EntityDiscriminants::Host, None)
            .await?;

        let responses = hosts
            .into_iter()
            .map(|mut host| {
                // Apply hydrated tags
                if let Some(tags) = tags_map.get(&host.id) {
                    host.base.tags = tags.clone();
                }
                let ip_addresses = ip_addresses_map.get(&host.id).cloned().unwrap_or_default();
                let ports = ports_map.get(&host.id).cloned().unwrap_or_default();
                let services = services_map.get(&host.id).cloned().unwrap_or_default();
                let interfaces = interfaces_map.get(&host.id).cloned().unwrap_or_default();
                HostResponse::from_host_with_children(
                    host,
                    ip_addresses,
                    ports,
                    services,
                    interfaces,
                )
            })
            .collect::<Vec<_>>();
        let mut responses = responses;
        self.place_in_virtualization_trees(&mut responses).await?;
        self.place_in_tiers(&mut responses, None).await?;
        self.fill_unconfirmed_evidence(&mut responses).await?;

        Ok(responses)
    }

    /// Get paginated hosts for API response, with children hydrated unless
    /// `include_children` is false.
    ///
    /// The child collections dominate the payload — a host list carrying them is
    /// an order of magnitude larger than one without — so callers that only need
    /// host identity (name pickers, id→name lookups, counts) pass `false` and
    /// skip the ports, services and interfaces. Tags are hydrated either
    /// way: they live on the host row's own junction table, callers filter and
    /// label by them, and they cost one query for the whole page.
    ///
    /// IP addresses are loaded either way too. The last rung of the
    /// [`Host::display_name`] ladder is the host's address, so without them every
    /// host titled by its IP came back with no `display_name` and rendered as
    /// "Unnamed host" in every picker fed by this path. They stay on the response
    /// because pickers show and search them.
    ///
    /// [`Host::display_name`]: crate::server::hosts::r#impl::base::Host::display_name
    ///
    /// Supports custom ordering via the `order_by` parameter.
    pub async fn get_all_host_responses_paginated(
        &self,
        filter: StorableFilter<Host>,
        order_by: &str,
        at: Option<DateTime<Utc>>,
        include_children: bool,
    ) -> Result<PaginatedResult<HostResponse>> {
        let result = self.storage().get_paginated(filter, order_by).await?;
        Ok(PaginatedResult {
            items: self
                .host_responses(result.items, at, include_children)
                .await?,
            total_count: result.total_count,
        })
    }

    /// Responses for `hosts`, in their order: children, tags and tree placement hydrated.
    pub(crate) async fn host_responses(
        &self,
        hosts: Vec<Host>,
        at: Option<DateTime<Utc>>,
        include_children: bool,
    ) -> Result<Vec<HostResponse>> {
        if hosts.is_empty() {
            return Ok(vec![]);
        }

        let host_ids: Vec<Uuid> = hosts.iter().map(|h| h.id).collect();
        // Hydrate children as-of the same instant as the host rows so a snapshot
        // view shows a coherent point-in-time host + children bundle.
        let (ip_addresses_map, ports_map, services_map, interfaces_map) = if include_children {
            self.load_children_for_hosts(&host_ids, at).await?
        } else {
            (
                self.ip_address_service.get_for_hosts(&host_ids, at).await?,
                Default::default(),
                Default::default(),
                Default::default(),
            )
        };
        // The device type is read off a host's services, which a children-less response leaves
        // out. Load them anyway for the device type alone, so a picker, a hover card and global search
        // draw the same icon as the host list. Like the IP addresses above: one query per page.
        let children_less_device_types: HashMap<
            Uuid,
            crate::server::hosts::r#impl::device_type::DeviceType,
        > = if include_children {
            HashMap::new()
        } else {
            let services_for_device_types = self.load_services_for_hosts(&host_ids, at).await?;
            hosts
                .iter()
                .map(|h| {
                    let services = services_for_device_types.get(&h.id).into_iter().flatten();
                    let ip_addresses = ip_addresses_map.get(&h.id).into_iter().flatten();
                    (h.id, h.device_type(services, ip_addresses))
                })
                .collect()
        };

        // Hydrate tags from junction table
        let tags_map = self
            .entity_tag_service
            .get_tags_map(&host_ids, EntityDiscriminants::Host, None)
            .await?;

        let responses = hosts
            .into_iter()
            .map(|mut host| {
                // Apply hydrated tags
                if let Some(tags) = tags_map.get(&host.id) {
                    host.base.tags = tags.clone();
                }
                let ip_addresses = ip_addresses_map.get(&host.id).cloned().unwrap_or_default();
                let ports = ports_map.get(&host.id).cloned().unwrap_or_default();
                let services = services_map.get(&host.id).cloned().unwrap_or_default();
                let interfaces = interfaces_map.get(&host.id).cloned().unwrap_or_default();
                let device_type = children_less_device_types.get(&host.id).copied();
                let mut response = HostResponse::from_host_with_children(
                    host,
                    ip_addresses,
                    ports,
                    services,
                    interfaces,
                );
                if let Some(device_type) = device_type {
                    response.device_type = device_type;
                }
                response
            })
            .collect::<Vec<_>>();
        let mut responses = responses;
        self.place_in_virtualization_trees(&mut responses).await?;
        self.place_in_tiers(&mut responses, at).await?;
        self.fill_unconfirmed_evidence(&mut responses).await?;
        Ok(responses)
    }

    /// Load all children for a single host.
    pub(crate) async fn load_children_for_host(
        &self,
        host_id: &Uuid,
    ) -> Result<(Vec<IPAddress>, Vec<Port>, Vec<Service>, Vec<Interface>)> {
        let ip_addresses = self.ip_address_service.get_for_host(host_id).await?;
        let ports = self.port_service.get_for_host(host_id).await?;
        // SCD2: live services only.
        let services = self
            .service_service
            .get_all_ordered(
                StorableFilter::<Service>::new_from_host_ids(&[*host_id]).live(),
                "position ASC",
            )
            .await?;
        let interfaces = self.interface_service.get_for_host(host_id).await?;

        Ok((ip_addresses, ports, services, interfaces))
    }

    /// Batch load all children for multiple hosts.
    /// `at = None` loads live children; `Some(t)` loads SCD2 state as of `t`.
    async fn load_children_for_hosts(
        &self,
        host_ids: &[Uuid],
        at: Option<DateTime<Utc>>,
    ) -> Result<(
        HashMap<Uuid, Vec<IPAddress>>,
        HashMap<Uuid, Vec<Port>>,
        HashMap<Uuid, Vec<Service>>,
        HashMap<Uuid, Vec<Interface>>,
    )> {
        let ip_addresses_map = self.ip_address_service.get_for_hosts(host_ids, at).await?;
        let ports_map = self.port_service.get_for_hosts(host_ids, at).await?;
        let services_map = self.load_services_for_hosts(host_ids, at).await?;

        // Load interfaces and group by host_id
        let mut interfaces_map = self.interface_service.get_for_hosts(host_ids, at).await?;
        // Sort each host's entries by if_index
        for entries in interfaces_map.values_mut() {
            entries.sort_by_key(|e| e.base.if_index);
        }

        Ok((ip_addresses_map, ports_map, services_map, interfaces_map))
    }

    /// Each host's services, ordered by position.
    async fn load_services_for_hosts(
        &self,
        host_ids: &[Uuid],
        at: Option<DateTime<Utc>>,
    ) -> Result<HashMap<Uuid, Vec<Service>>> {
        let services = self
            .service_service
            .get_all_ordered(
                StorableFilter::<Service>::new_from_host_ids(host_ids).live_or_as_of(at),
                "position ASC",
            )
            .await?;

        let mut services_map: HashMap<Uuid, Vec<Service>> = HashMap::new();
        for service in services {
            services_map
                .entry(service.base.host_id)
                .or_default()
                .push(service);
        }
        Ok(services_map)
    }
}
