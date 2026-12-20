<script lang="ts" module>
	import type { components } from '#lib/api/schema';
	import type {
		ConnectedDevice,
		Host,
		Interface,
		IPAddress
	} from '#lib/features/hosts/types/base.ts';
	import { hostDisplayName } from '#lib/features/hosts/host-display-name.ts';
	import { hostTile } from '#lib/features/hosts/host-icon.ts';
	import { interfaceDisplayName } from '#lib/features/hosts/interface-display-name.ts';
	import { discoveryProtocols, entities } from '#lib/shared/stores/metadata.ts';
	import { attributeSourceTag, type AttributeSource } from '#lib/shared/utils/attribute-source.ts';
	import { hosts_interfaces_anyInterface } from '#lib/paraglide/messages.js';
	import type { EntityDisplayComponent } from '../types';
	import type { TagProps } from '../../../data/types';
	import ConnectedDeviceInlineEditor from './ConnectedDeviceInlineEditor.svelte';
	import { HostDisplay } from './HostDisplay.svelte';

	/** A device at the other end of an interface's link, discovered or set by a person. */
	export interface ConnectedDeviceItem extends ConnectedDevice {
		/** How the link is known: LLDP, CDP, the forwarding table, or set by a person. */
		protocol: components['schemas']['DiscoveryProtocol'] | null;
		/** What reported it. `Manual` for a device a person set. */
		source: AttributeSource;
		/** Set or found on the far device, not this port, so changed there. */
		far_end?: boolean;
	}

	/** What a connected-device row reads to name the device and its interface. */
	export interface ConnectedDeviceDisplayContext {
		hosts: Host[];
		interfaces: Interface[];
		/** Addresses on the site, for each device's hostname-and-addresses line. */
		ipAddresses: IPAddress[];
		/** Each saved row's warnings, by row id, already worded. A staged row has none yet. */
		warnings: Map<string, ConnectedDeviceWarning[]>;
		/** What discovery links on the port, which a person's entry can't repeat. */
		discoveredLinks: DiscoveredLink[];
	}

	/** A device discovery found on the port, and its interface when discovery named one. */
	export interface DiscoveredLink {
		host_id: string;
		interface_id: string | null;
	}

	/** Whether discovery links the device on the port at all, which rules out "Any interface". */
	export function discoveryLinks(links: DiscoveredLink[], hostId: string): boolean {
		return links.some((l) => l.host_id === hostId);
	}

	/** A warning on a row: a short tag beside how the link is known, and what to do about it. */
	export interface ConnectedDeviceWarning {
		tag: string;
		remedy: string;
	}

	export const ConnectedDeviceDisplay: EntityDisplayComponent<
		ConnectedDeviceItem,
		ConnectedDeviceDisplayContext
	> = {
		getId: (device) => device.id,
		getLabel: (device, context) => {
			const host = context?.hosts.find((h) => h.id === device.host_id);
			return host ? hostDisplayName(host) : '';
		},
		getDescription: (device, context) => {
			const far = device.interface_id
				? context?.interfaces.find((i) => i.id === device.interface_id)
				: null;
			// A device a person set without picking a port says so; a discovered one names its port
			// when discovery resolved it.
			const interfaceName = far
				? interfaceDisplayName(far)
				: device.source === 'Manual'
					? hosts_interfaces_anyInterface()
					: '';
			const host = context?.hosts.find((h) => h.id === device.host_id);
			const identity = host
				? HostDisplay.getDescription!(host, { ipAddresses: context?.ipAddresses ?? [] })
				: '';
			return [interfaceName, identity].filter(Boolean).join(' · ');
		},
		getIcon: (device, context) => {
			const host = context?.hosts.find((h) => h.id === device.host_id);
			return host ? hostTile(host) : entities.getIconComponent('Host');
		},
		getIconColor: () => entities.getColorHelper('Host').icon,
		// How the link is known, and for a discovered one, what reported it. A device a person set
		// is said once, by its protocol tag.
		// A warning adds its own tag after them, with what to do about it on hover.
		getTags: (device, context) => [
			...(device.protocol ? [discoveryProtocols.getTag(device.protocol)] : []),
			...(device.source === 'Manual' ? [] : [attributeSourceTag(device.source)]),
			...(context?.warnings.get(device.id) ?? []).map((w): TagProps => ({
				label: w.tag,
				color: 'Yellow',
				title: w.remedy
			}))
		],
		supportsInlineEdit: true,
		InlineEditorComponent: ConnectedDeviceInlineEditor
	};
</script>

<script lang="ts">
	import ListSelectItem from '../ListSelectItem.svelte';

	export let item: ConnectedDeviceItem;
	export let context: ConnectedDeviceDisplayContext;
</script>

<ListSelectItem {item} {context} displayComponent={ConnectedDeviceDisplay} />
