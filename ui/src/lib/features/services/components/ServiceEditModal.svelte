<script lang="ts">
	import { untrack } from 'svelte';
	import { createForm } from '@tanstack/svelte-form';
	import { validateForm } from '#lib/shared/components/forms/form-context.ts';
	import GenericModal from '#lib/shared/components/layout/GenericModal.svelte';
	import ModalHeaderIcon from '#lib/shared/components/layout/ModalHeaderIcon.svelte';
	import { serviceDefinitions } from '#lib/shared/stores/metadata.ts';
	import EntityMetadataSection from '#lib/shared/components/forms/EntityMetadataSection.svelte';
	import type { Service } from '../types/base';
	import type { ModalAction } from '#lib/shared/components/layout/modalActions.ts';
	import ServiceConfigPanel from '#lib/features/hosts/components/HostEditModal/Services/ServiceConfigPanel.svelte';
	import type { Host, HostFormData } from '#lib/features/hosts/types/base.ts';
	import { useIPAddressesQuery } from '#lib/features/ip-addresses/queries.ts';
	import { usePortsQuery } from '#lib/features/ports/queries.ts';
	import { useServicesCacheQuery } from '#lib/features/services/queries.ts';
	import {
		common_cancel,
		common_delete,
		common_deleting,
		common_updating,
		services_updateService
	} from '#lib/paraglide/messages.js';

	// TanStack Query hooks to get child entities for hydrating host form data
	const ipAddressesQuery = useIPAddressesQuery();
	const portsQuery = usePortsQuery();
	const servicesQuery = useServicesCacheQuery();
	let ipAddressesData = $derived(ipAddressesQuery.data ?? []);
	let portsData = $derived(portsQuery.data ?? []);
	let servicesData = $derived(servicesQuery.data ?? []);

	// Hydrate host to form data for ServiceConfigPanel
	function hydrateHostToFormData(host: Host): HostFormData {
		const hostInterfaces = ipAddressesData.filter((i) => i.host_id === host.id);
		const hostPorts = portsData.filter((p) => p.host_id === host.id);
		const hostServices = servicesData.filter((s) => s.host_id === host.id);

		return {
			...host,
			ip_addresses: hostInterfaces,
			ports: hostPorts,
			services: hostServices,
			// SNMP fields - spread from host, default to null if not present
			sys_descr: host.sys_descr,
			sys_object_id: host.sys_object_id,
			sys_location: host.sys_location,
			sys_contact: host.sys_contact,
			management_url: host.management_url,
			chassis_id: host.chassis_id,
			sys_name: host.sys_name,
			// Hardware identity - same treatment
			manufacturer: host.manufacturer,
			model: host.model,
			serial_number: host.serial_number,
			asset_tag: host.asset_tag,
			firmware_revision: host.firmware_revision,
			software_revision: host.software_revision,
			os: host.os ?? undefined,
			credential_assignments: host.credential_assignments ?? [],
			interfaces: [] // Interfaces not available in this context
		};
	}

	interface Props {
		service: Service;
		host: Host;
		isOpen?: boolean;
		onUpdate: (id: string, data: Service) => Promise<void> | void;
		onClose: () => void;
		onDelete?: ((id: string) => Promise<void> | void) | null;
		name?: string;
	}

	let {
		service,
		host,
		isOpen = false,
		onUpdate,
		onClose,
		onDelete = null,
		name = undefined
	}: Props = $props();

	let loading = $state(false);
	let deleting = $state(false);
	let formData = $state(untrack(() => service));
	// The type the editor opened with. A scan can change the stored one before the save.
	let openedType = untrack(() => service.service_definition);

	// Hydrate host to form data for ServiceConfigPanel
	let hostFormData = $derived(hydrateHostToFormData(host));

	let title = $derived(`Edit ${service.name}`);

	// TanStack Form for validation
	let form = createForm(() => ({
		defaultValues: {
			services: [formData]
		},
		onSubmit: async () => {
			// Actual submission handled by handleSubmit
		}
	}));

	function handleOpen() {
		formData = { ...service };
		openedType = service.service_definition;
		form.reset();
	}

	async function handleSubmit() {
		// Validate form first
		const isValid = await validateForm(form);
		if (!isValid) return;

		// Read name from form state (authoritative source for user input)
		// rather than formData, which may be stale due to createForm's
		// reactive callback re-evaluating on formData changes
		const formName = form.state.values.services?.[0]?.name;
		const serviceData: Service = {
			...formData,
			service_definition:
				formData.service_definition === openedType
					? service.service_definition
					: formData.service_definition,
			name: (formName ?? formData.name).trim()
		};

		loading = true;
		try {
			await onUpdate(service.id, serviceData);
			onClose();
		} finally {
			loading = false;
		}
	}

	async function handleDelete() {
		if (onDelete && service) {
			deleting = true;
			try {
				await onDelete(service.id);
			} finally {
				deleting = false;
			}
		}
	}

	function handleServiceUpdate(updatedService: Service) {
		formData = { ...updatedService };
	}

	let actions = $derived<ModalAction[]>([
		...(onDelete
			? [
					{
						role: 'danger' as const,
						label: deleting ? common_deleting() : common_delete(),
						onClick: handleDelete,
						disabled: deleting || loading
					}
				]
			: []),
		{ role: 'cancel', label: common_cancel(), onClick: onClose },
		{
			role: 'primary',
			label: loading ? common_updating() : services_updateService(),
			onClick: handleSubmit,
			disabled: loading || deleting
		}
	]);
</script>

<GenericModal
	{isOpen}
	{title}
	{name}
	entityId={service?.id}
	{form}
	{onClose}
	onOpen={handleOpen}
	size="xl"
	{actions}
>
	{#snippet headerIcon()}
		<ModalHeaderIcon
			Icon={serviceDefinitions.getIconComponent(service.service_definition)}
			color={serviceDefinitions.getColorHelper(service.service_definition).color}
		/>
	{/snippet}

	<!-- Content -->
	<div class="flex h-full flex-col overflow-hidden">
		<div class="min-h-0 flex-1 overflow-y-auto">
			<div class="space-y-8 p-6">
				<ServiceConfigPanel
					host={hostFormData}
					service={formData}
					{form}
					index={0}
					onChange={handleServiceUpdate}
				/>
			</div>
		</div>
		<EntityMetadataSection entities={[service]} />
	</div>
</GenericModal>
