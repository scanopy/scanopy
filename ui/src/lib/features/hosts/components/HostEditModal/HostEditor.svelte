<script lang="ts">
	import { hostIcon } from '#lib/features/hosts/host-icon.ts';
	import { createForm } from '@tanstack/svelte-form';
	import { validateForm, clearStaleFieldInfo } from '#lib/shared/components/forms/form-context.ts';
	import { Info } from '@lucide/svelte';
	import { hostDisplayName } from '../../host-display-name';
	import { nameToSubmit, overrideOf } from '../../host-identity';
	import type {
		Host,
		ConnectedDevice,
		HostFormData,
		ServiceToSave,
		Interface,
		CreateHostWithServicesRequest,
		UpdateHostWithServicesRequest
	} from '#lib/features/hosts/types/base.ts';
	import {
		formDataToHostPrimitive,
		hydrateHostToFormData,
		createEmptyHostFormData
	} from '#lib/features/hosts/queries.ts';
	import { createQuery, useQueryClient } from '@tanstack/svelte-query';
	import { queryKeys } from '#lib/api/query-client.ts';
	import DetailsForm from './Details/HostDetailsForm.svelte';
	import { deviceFactsToSubmit, deviceLabelDefaults } from './Details/device-labels';
	import GenericModal from '#lib/shared/components/layout/GenericModal.svelte';
	import type { ModalAction } from '#lib/shared/components/layout/modalActions.ts';
	import IPAddressesForm from './IPAddresses/IPAddressesForm.svelte';
	import ServicesForm from './Services/ServicesForm.svelte';
	import { concepts, entities, serviceDefinitions } from '#lib/shared/stores/metadata.ts';
	import type { Service } from '#lib/features/services/types/base.ts';
	import ModalHeaderIcon from '#lib/shared/components/layout/ModalHeaderIcon.svelte';
	import { useSitesQuery } from '#lib/features/sites/queries.ts';
	import PortsForm from './Ports/PortsForm.svelte';
	import VirtualizationForm from './Virtualization/VirtualizationForm.svelte';
	import SnmpForm from './Snmp/SnmpForm.svelte';
	import InterfacesForm from './Interfaces/InterfacesForm.svelte';
	import EntityMetadataSection from '#lib/shared/components/forms/EntityMetadataSection.svelte';
	import { SvelteMap } from 'svelte/reactivity';
	import {
		common_back,
		common_cancel,
		common_delete,
		common_deleting,
		common_details,
		common_credentials,
		common_editName,
		common_interfaces,
		common_ipAddresses,
		common_next,
		common_ports,
		common_saving,
		common_serviceConfiguration,
		common_services,
		common_workloads,
		hosts_createHost,
		hosts_editor_basicInfo,
		hosts_editor_interfacesDesc,
		hosts_editor_credentialsTabDesc,
		hosts_editor_updateHost,
		hosts_editor_workloadsDesc,
		hosts_interfaces_subtitle,
		hosts_validation_interfaceIndex,
		hosts_validation_portField,
		hosts_validation_serviceIndex,
		common_validation_entityField
	} from '#lib/paraglide/messages.js';

	interface Props {
		host?: Host | null;
		isOpen?: boolean;
		onCreate: (data: CreateHostWithServicesRequest) => Promise<void> | void;
		onUpdate: (data: UpdateHostWithServicesRequest) => Promise<void> | void;
		onClose: () => void;
		onDelete?: ((host: Host) => Promise<void> | void) | null;
		name?: string;
	}

	let {
		host = null,
		isOpen = false,
		onCreate,
		onUpdate,
		onClose,
		onDelete = null,
		name = undefined
	}: Props = $props();

	// TanStack Query hooks
	const queryClient = useQueryClient();
	const sitesQuery = useSitesQuery();
	let sitesData = $derived(sitesQuery.data ?? []);
	let defaultSiteId = $derived(sitesData[0]?.id ?? '');

	// Subscribe to interfaces cache for this host - reactive to cache updates. Discovery owns most
	// interfaces, so they bypass formData and are read straight from the cache; the ones a person
	// adds or removes are staged in `stagedInterfaces` below
	const interfacesQuery = createQuery(() => ({
		queryKey: [...queryKeys.interfaces.all, 'forHost', host?.id ?? 'none'],
		queryFn: () => {
			const allInterfaces = queryClient.getQueryData<Interface[]>(queryKeys.interfaces.all) ?? [];
			return allInterfaces.filter((e) => e.host_id === host?.id);
		},
		enabled: !!host && isOpen,
		// Check cache frequently since we're reading from another query's cache
		staleTime: 1000,
		refetchInterval: 2000 // Poll while modal is open
	}));

	// The interface list a person edited in the Interfaces tab, saved with the host. `null` until
	// they add or remove one, so a save that didn't touch interfaces leaves them as they are.
	let stagedInterfaces = $state<Interface[] | null>(null);
	let hostInterfaces = $derived(stagedInterfaces ?? interfacesQuery.data ?? []);
	// The devices a person set at the other end of each interface, by interface id, saved with the
	// host. An interface is listed once they change its devices; one not listed keeps what is stored.
	let stagedConnectedDevices = $state<Record<string, ConnectedDevice[]> | null>(null);

	// What the save sends: the staged lists of interfaces the host still has, so a port removed
	// in this form doesn't take a device list with it to the server.
	function connectedDevicesToSubmit(): Record<string, ConnectedDevice[]> | null {
		if (!stagedConnectedDevices) return null;
		const present = new Set(hostInterfaces.map((i) => i.id));
		return Object.fromEntries(
			Object.entries(stagedConnectedDevices).filter(([interfaceId]) => present.has(interfaceId))
		);
	}

	let loading = $state(false);
	let deleting = $state(false);

	let isEditing = $derived(host !== null);
	let title = $derived(
		isEditing ? common_editName({ name: host ? hostDisplayName(host) : '' }) : hosts_createHost()
	);

	// formData holds structural data (ids, site_id, tags, etc.)
	// Form fields (name, hostname, description, interface IPs, port numbers) are synced at submission
	let formData = $state<HostFormData>(createEmptyHostFormData());
	// The service types the form opened with. A scan can change one before the save, so the save
	// names a type only where the form's differs from this.
	let openedServiceTypes = new Map<string, string>();

	function servicesToSubmit(): ServiceToSave[] {
		return formData.services.map(({ service_definition, ...service }) =>
			openedServiceTypes.get(service.id) === service_definition
				? service
				: { ...service, service_definition }
		);
	}

	// Sync form field values to formData structure
	function syncFormValuesToFormData(values: typeof form.state.values) {
		// The Name field edits only the override; map it back to the stored name the API takes.
		formData.name = nameToSubmit({
			override: values.name,
			savedName: host?.name ?? '',
			nameSource: host?.name_source
		});
		formData.hostname = values.hostname;
		formData.description = values.description;

		// Sync interface field values (ip, mac, name) to formData.ip_addresses
		if (values.ip_addresses && formData.ip_addresses) {
			for (let i = 0; i < formData.ip_addresses.length && i < values.ip_addresses.length; i++) {
				const formIface = values.ip_addresses[i];
				const dataIface = formData.ip_addresses[i];
				if (formIface && dataIface) {
					dataIface.ip_address = formIface.ip_address ?? '';
					dataIface.mac_address = formIface.mac_address ?? undefined;
					dataIface.name = formIface.name ?? null;
				}
			}
		}

		// Sync port field values (number, protocol) to formData.ports
		if (values.ports && formData.ports) {
			for (let i = 0; i < formData.ports.length && i < values.ports.length; i++) {
				const formPort = values.ports[i];
				const dataPort = formData.ports[i];
				if (formPort && dataPort) {
					dataPort.number = formPort.number;
					dataPort.protocol = formPort.protocol;
				}
			}
		}
	}

	// Perform the actual submission - defined as a separate function so it
	// has access to latest state (TanStack Form's onSubmit captures state at creation time)
	async function performSubmission(value: typeof form.state.values) {
		// Sync form values to formData structure
		syncFormValuesToFormData(value);

		loading = true;
		try {
			if (isEditing) {
				// Update existing host
				const hostPrimitive = formDataToHostPrimitive(formData);
				const promises = [
					onUpdate({
						host: hostPrimitive,
						ip_addresses: formData.ip_addresses,
						ports: formData.ports,
						services: servicesToSubmit(),
						interfaces: stagedInterfaces,
						interface_neighbours: connectedDevicesToSubmit(),
						facts: deviceFactsToSubmit(value, formData)
					})
				];

				// VM managed hosts - only update host fields, not children
				for (const updatedHost of vmManagedHostUpdates.values()) {
					promises.push(
						onUpdate({
							host: updatedHost,
							ip_addresses: null,
							ports: null,
							services: null
						})
					);
				}

				await Promise.all(promises);
				handleClose();
			} else {
				// Create and close
				await onCreate({ host: formData, services: formData.services });
				handleClose();
			}
		} catch {
			// The API client reports the failure.
		} finally {
			loading = false;
		}
	}

	// TanStack Form - onSubmit delegates to performSubmission for access to latest state
	// Note: We intentionally do NOT recreate the form on modal open. Reassigning `form` causes
	// Field components to remain bound to the old form (TanStack Form is not reactive to Svelte).
	// Instead, we use form.reset() which properly resets values, validation, and touched state.
	// Fields unmount when modal closes ({#if isOpen} in GenericModal) and re-register on open.
	let form = createForm(() => ({
		defaultValues: {
			name: overrideOf(formData.name, formData.name_source),
			hostname: formData.hostname || '',
			description: formData.description || '',
			ip_addresses: formData.ip_addresses || [],
			ports: formData.ports || [],
			services: formData.services || [],
			credential_mode: ((formData.credential_assignments?.length ?? 0) > 0
				? 'override'
				: 'default') as 'default' | 'override',
			...deviceLabelDefaults(formData)
		},
		onSubmit: async ({ value }) => {
			await performSubmission(value);
		}
	}));

	// Initialize form data when host changes or modal opens
	let modalInitialized = $state(false);
	function handleOpen() {
		modalInitialized = true;
		lastHostId = host?.id ?? null;
		resetForm();
	}

	async function handleDelete() {
		if (onDelete && host) {
			deleting = true;
			try {
				await onDelete(host);
			} finally {
				deleting = false;
			}
		}
	}

	// Track host ID to detect when host changes WHILE modal is already open
	// Initial open is handled by handleOpen(), so we check modalInitialized.
	let lastHostId = $state<string | null>(null);
	$effect(() => {
		const currentHostId = host?.id ?? null;
		// Only reset if modal was already initialized and host changed
		if (isOpen && modalInitialized && currentHostId !== lastHostId) {
			const currentTab = activeTab;
			resetForm();
			activeTab = currentTab; // Preserve tab position
			lastHostId = currentHostId;
		}
		// Reset flag when modal closes
		if (!isOpen) {
			modalInitialized = false;
		}
	});

	let vmManagerServices = $derived(
		(formData.services || []).filter(
			(s) => serviceDefinitions.getMetadata(s.service_definition).manages_virtualization != null
		)
	);

	function handleVirtualizationServiceChange(updatedService: Service) {
		// Find the actual index in formData.services
		const actualIndex = formData.services.findIndex((s) => s.id === updatedService.id);
		if (actualIndex >= 0) {
			const updatedServices = [...formData.services];
			updatedServices[actualIndex] = updatedService;
			formData.services = updatedServices;
		}
	}

	let vmManagedHostUpdates: SvelteMap<string, Host> = new SvelteMap();

	function handleVirtualizationHostChange(updatedHost: Host) {
		// This is another host; ie not the current
		// Hold on to updates and only make them on submit
		vmManagedHostUpdates.set(updatedHost.id, updatedHost);
	}

	// Tab management
	let activeTab = $state('details');
	let furthestReached = $state(0);

	// Sub-entity deep link: when navigating to a specific interface/port/interface
	let pendingSubEntityId = $state<string | null>(null);

	function handleSubEntityNavigation(subEntityId: string) {
		pendingSubEntityId = subEntityId;
	}
	// Get site for passing to SNMP form
	let currentSite = $derived(sitesData.find((n) => n.id === formData.site_id) ?? null);

	let tabs = $derived([
		{
			id: 'details',
			label: common_details(),
			icon: Info,
			description: hosts_editor_basicInfo()
		},
		{
			id: 'snmp',
			label: common_credentials(),
			icon: entities.getIconComponent('Credential'),
			description: hosts_editor_credentialsTabDesc(),
			disabled: !isEditing && furthestReached < 1
		},
		...(isEditing
			? [
					{
						id: 'interfaces',
						label: common_interfaces(),
						icon: entities.getIconComponent('Interface'),
						description: hosts_interfaces_subtitle()
					}
				]
			: []),
		{
			id: 'ip-addresses',
			label: common_ipAddresses(),
			icon: entities.getIconComponent('IPAddress'),
			description: hosts_editor_interfacesDesc(),
			disabled: !isEditing && furthestReached < 2
		},
		{
			id: 'ports',
			label: common_ports(),
			icon: entities.getIconComponent('Port'),
			description: common_serviceConfiguration(),
			disabled: !isEditing && furthestReached < 3
		},
		{
			id: 'services',
			label: common_services(),
			icon: entities.getIconComponent('Service'),
			description: common_serviceConfiguration(),
			disabled: !isEditing && furthestReached < 4
		},
		...(isEditing
			? [
					{
						id: 'workloads',
						label: common_workloads(),
						icon: concepts.getIconComponent('Workloads'),
						description: hosts_editor_workloadsDesc()
					}
				]
			: [])
	]);

	let enabledTabs = $derived(tabs.filter((t) => !t.disabled));
	let currentEnabledIndex = $derived(enabledTabs.findIndex((t) => t.id === activeTab));

	function nextTab() {
		if (currentEnabledIndex < enabledTabs.length - 1) {
			activeTab = enabledTabs[currentEnabledIndex + 1].id;
		}
	}

	function previousTab() {
		if (currentEnabledIndex > 0) {
			activeTab = enabledTabs[currentEnabledIndex - 1].id;
		}
	}

	function resetForm() {
		stagedInterfaces = null;
		stagedConnectedDevices = null;
		// Hydrate host to HostFormData for form editing (includes interfaces, ports, services)
		formData = host
			? hydrateHostToFormData(host, queryClient)
			: createEmptyHostFormData(defaultSiteId);
		openedServiceTypes = new Map(formData.services.map((s) => [s.id, s.service_definition]));

		// Sort services by position
		if (formData.services) {
			formData.services = formData.services.sort((a, b) => (a.position ?? 0) - (b.position ?? 0));
		}

		// Reset TanStack form
		form.reset({
			name: overrideOf(formData.name, formData.name_source),
			hostname: formData.hostname || '',
			description: formData.description || '',
			ip_addresses: formData.ip_addresses || [],
			ports: formData.ports || [],
			services: formData.services || [],
			credential_mode: (formData.credential_assignments?.length ?? 0) > 0 ? 'override' : 'default',
			...deviceLabelDefaults(formData)
		});

		// Clear stale field registrations from previous modal sessions to prevent
		// fieldMetaDerived from carrying over stale validation errors
		clearStaleFieldInfo(form);

		activeTab = 'details'; // Reset to first tab
		furthestReached = 0;
	}

	// Wizard steps for progressive unlock in create mode
	const wizardSteps = ['details', 'snmp', 'ip-addresses', 'ports', 'services'];
	let isLastWizardStep = $derived(activeTab === wizardSteps[wizardSteps.length - 1]);

	// Resolve form field paths to human-readable names for error messages
	function resolveFieldName(fieldPath: string): string {
		const serviceMatch = fieldPath.match(/^services\[(\d+)]\.(.+)$/);
		if (serviceMatch) {
			const index = parseInt(serviceMatch[1]);
			const field = serviceMatch[2].replace(/_/g, ' ');
			const service = formData.services[index];
			const name =
				service?.name ||
				serviceDefinitions.getItem(service?.service_definition)?.name ||
				hosts_validation_serviceIndex({ index: index + 1 });
			return common_validation_entityField({ name, field });
		}

		const ifaceMatch = fieldPath.match(/^interfaces\[(\d+)]\.(.+)$/);
		if (ifaceMatch) {
			const index = parseInt(ifaceMatch[1]);
			const field = ifaceMatch[2].replace(/_/g, ' ');
			const iface = formData.ip_addresses[index];
			const name =
				iface?.name || iface?.ip_address || hosts_validation_interfaceIndex({ index: index + 1 });
			return common_validation_entityField({ name, field });
		}

		const portMatch = fieldPath.match(/^ports\[(\d+)]\.(.+)$/);
		if (portMatch) {
			const index = parseInt(portMatch[1]);
			const field = portMatch[2].replace(/_/g, ' ');
			return hosts_validation_portField({ index: index + 1, field });
		}

		return fieldPath.replace(/_/g, ' ');
	}

	// Handle form-based submission for create flow with steps
	async function handleFormSubmit() {
		if (isEditing || isLastWizardStep) {
			const isValid = await validateForm(form, undefined, resolveFieldName);
			if (isValid) {
				await form.handleSubmit();
			}
		} else {
			// Validate all fields before advancing to next tab
			const isValid = await validateForm(form, undefined, resolveFieldName);
			if (isValid) {
				const wizardIndex = wizardSteps.indexOf(activeTab);
				if (wizardIndex >= 0 && wizardIndex + 1 > furthestReached) {
					furthestReached = wizardIndex + 1;
				}
				nextTab();
			}
		}
	}

	function handleClose() {
		activeTab = 'details';
		furthestReached = 0;
		onClose();
	}

	function handleFormCancel() {
		if (isEditing || currentEnabledIndex === 0) {
			handleClose();
		} else {
			previousTab();
		}
	}

	// Dynamic labels based on create/edit mode and tab position
	let saveLabel = $derived(
		isEditing ? hosts_editor_updateHost() : isLastWizardStep ? hosts_createHost() : common_next()
	);
	let cancelLabel = $derived(isEditing ? common_cancel() : common_back());
	let showCancel = $derived(isEditing ? true : currentEnabledIndex !== 0);
	let isWizardNext = $derived(!isEditing && !isLastWizardStep);

	let actions = $derived<ModalAction[]>([
		...(isEditing && onDelete
			? [
					{
						role: 'danger' as const,
						label: deleting ? common_deleting() : common_delete(),
						onClick: handleDelete,
						disabled: deleting || loading
					}
				]
			: []),
		...(showCancel
			? [
					{
						role: isEditing ? ('cancel' as const) : ('secondary' as const),
						label: cancelLabel,
						onClick: handleFormCancel,
						disabled: loading || deleting
					}
				]
			: []),
		{
			role: 'primary',
			label: loading ? common_saving() : saveLabel,
			onClick: handleFormSubmit,
			disabled: loading || deleting,
			large: isWizardNext
		}
	]);
</script>

<GenericModal
	{isOpen}
	{title}
	{name}
	entityId={host?.id}
	{form}
	unsavedState={() => formData}
	onClose={handleClose}
	onOpen={handleOpen}
	onSubEntityNavigation={handleSubEntityNavigation}
	size="full"
	showCloseButton={true}
	{tabs}
	{activeTab}
	tabStyle={isEditing ? 'tabs' : 'stepper'}
	onTabChange={(tabId) => (activeTab = tabId)}
	{actions}
>
	{#snippet headerIcon()}
		<ModalHeaderIcon Icon={hostIcon(host)} color={entities.getColorString('Host')} />
	{/snippet}

	<form
		onsubmit={(e) => {
			e.preventDefault();
			e.stopPropagation();
			handleFormSubmit();
		}}
		class="flex min-h-0 flex-1 flex-col"
	>
		<!-- Content -->
		<div class="min-h-0 flex-1 overflow-hidden">
			<!-- Details Tab -->
			{#if activeTab === 'details'}
				<div class="flex h-full flex-col">
					<div class="min-h-0 flex-1 overflow-y-auto">
						<DetailsForm {form} bind:formData {isEditing} />
					</div>
					{#if isEditing && host}
						<EntityMetadataSection entities={[host]} />
					{/if}
				</div>
			{/if}

			<!-- IP Addresses Tab -->
			{#if activeTab === 'ip-addresses'}
				<div class="flex h-full flex-col">
					<IPAddressesForm
						bind:formData
						{form}
						{isEditing}
						currentServices={formData.services}
						onServicesChange={(services) => (formData.services = services)}
						bind:targetEntityId={pendingSubEntityId}
					/>
				</div>
			{/if}

			<!-- Ports Tab -->
			{#if activeTab === 'ports'}
				<div class="flex h-full flex-col">
					<PortsForm
						bind:formData
						{form}
						currentServices={formData.services}
						onServicesChange={(services) => (formData.services = services)}
						bind:targetEntityId={pendingSubEntityId}
					/>
				</div>
			{/if}

			<!-- Services Tab -->
			{#if activeTab === 'services'}
				<div class="flex h-full flex-col">
					<ServicesForm bind:formData {form} />
				</div>
			{/if}

			<!-- Virtualization Tab -->
			{#if activeTab === 'workloads'}
				<div class="flex h-full flex-col">
					<VirtualizationForm
						virtualizationManagerServices={vmManagerServices}
						managedHostUpdates={vmManagedHostUpdates}
						editedServices={formData.services}
						onServiceChange={handleVirtualizationServiceChange}
						onVirtualizedHostChange={handleVirtualizationHostChange}
					/>
				</div>
			{/if}

			<!-- SNMP Tab -->
			{#if activeTab === 'snmp'}
				<div class="flex h-full flex-col">
					<SnmpForm bind:formData site={currentSite} />
				</div>
			{/if}

			<!-- Interfaces Tab -->
			{#if activeTab === 'interfaces'}
				<div class="flex h-full flex-col">
					<InterfacesForm
						interfaces={hostInterfaces}
						hostId={formData.id}
						siteId={formData.site_id}
						onChange={(interfaces) => (stagedInterfaces = interfaces)}
						connectedDevices={stagedConnectedDevices}
						onConnectedDevicesChange={(interfaceId, devices) =>
							(stagedConnectedDevices = {
								...(stagedConnectedDevices ?? {}),
								[interfaceId]: devices
							})}
						bind:targetEntityId={pendingSubEntityId}
					/>
				</div>
			{/if}
		</div>
	</form>
</GenericModal>
