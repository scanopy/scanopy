<script lang="ts">
	import { useSubnetsQuery } from '#lib/features/subnets/queries.ts';
	import { SubnetDisplay } from '#lib/shared/components/forms/selection/display/SubnetDisplay.svelte';
	import ListManager from '#lib/shared/components/forms/selection/ListManager.svelte';
	import type { Discovery } from '../../types/base';
	import InlineWarning from '#lib/shared/components/feedback/InlineWarning.svelte';
	import DocsHint from '#lib/shared/components/feedback/DocsHint.svelte';
	import { entities, subnetTypes } from '#lib/shared/stores/metadata.ts';
	import EntityTag from '#lib/shared/components/data/EntityTag.svelte';
	import MessageWithSlots, { slot } from '#lib/shared/components/data/MessageWithSlots.svelte';
	import type { Daemon } from '#lib/features/daemons/types/base.ts';
	import type { SubnetResponse } from '#lib/features/subnets/types/base.ts';
	import { disabledWhen, entityRef } from '#lib/shared/components/data/types.ts';
	import { docsUrl } from '#lib/shared/utils/docs.ts';
	import { replacedDaemonNetworks, withRoutedTarget } from '../../utils/targets';
	import {
		common_subnets,
		discovery_daemonHostMissing,
		discovery_daemonHostMissingHelp,
		discovery_daemonNetworkAlwaysScanned,
		discovery_daemonNetworkReplaced,
		discovery_leaveOutNetwork,
		discovery_leaveOutNetworkLinkText,
		discovery_planningDaemonsLinkText,
		discovery_routedNetworksFaster,
		discovery_routedNetworksLarge,
		discovery_selectSubnet,
		discovery_targetsEmpty,
		discovery_targetsHelp,
		discovery_targetsRoutedHelp
	} from '#lib/paraglide/messages.js';

	interface Props {
		formData: Discovery;
		daemonHostId: string | null;
		daemon: Daemon;
	}

	let { formData = $bindable(), daemonHostId, daemon }: Props = $props();

	const subnetsQuery = useSubnetsQuery();

	let subnetsData = $derived(subnetsQuery.data ?? []);
	let hasTargets = $derived(
		formData.discovery_type.type === 'Network' || formData.discovery_type.type === 'Unified'
	);
	let routedIds = $derived(
		formData.discovery_type.type === 'Network' || formData.discovery_type.type === 'Unified'
			? (formData.discovery_type.subnet_ids ?? [])
			: []
	);

	function scanEligible(s: SubnetResponse): boolean {
		return subnetTypes.getMetadata(s.subnet_type).network_scan_discovery_eligible;
	}

	function isDaemonNetwork(s: { id: string }): boolean {
		return daemon.interfaced_subnet_ids.includes(s.id);
	}

	// The daemon's own networks lead the list and can't be removed. A routed target inside one
	// replaces it for this scan.
	let daemonNetworks = $derived(subnetsData.filter((s) => isDaemonNetwork(s) && scanEligible(s)));

	let routedSubnets = $derived(
		routedIds
			.map((id) => subnetsData.find((s) => s.id === id))
			.filter((s): s is SubnetResponse => s !== undefined && !isDaemonNetwork(s))
	);

	let replaced = $derived(replacedDaemonNetworks(daemonNetworks, routedSubnets));

	let items = $derived([...daemonNetworks, ...routedSubnets]);

	let availableSubnets = $derived(
		subnetsData.filter(
			(s) =>
				s.site_id == formData.site_id &&
				!routedIds.includes(s.id) &&
				!isDaemonNetwork(s) &&
				scanEligible(s)
		)
	);

	function getCidrPrefix(cidr: string): number | null {
		const parts = cidr.split('/');
		if (parts.length !== 2) return null;
		const prefix = parseInt(parts[1], 10);
		return isNaN(prefix) ? null : prefix;
	}

	function formatIpCount(count: number): string {
		if (count >= 1_000_000) return `~${Math.round(count / 1_000_000)}M IPs`;
		if (count >= 1_000) return `~${Math.round(count / 1_000)}K IPs`;
		return `${count} IPs`;
	}

	// Routed networks are probed address by address, so a large one takes hours.
	let largeRoutedSubnets = $derived(
		routedSubnets
			.filter((s) => {
				const prefix = getCidrPrefix(s.cidr);
				return prefix !== null && prefix <= 12;
			})
			.map((s) => {
				const prefix = getCidrPrefix(s.cidr)!;
				const ipCount = Math.pow(2, 32 - prefix);
				const name = s.name !== s.cidr ? s.name + ` (${s.cidr})` : s.cidr;
				return `${name} — ${formatIpCount(ipCount)}`;
			})
	);

	function handleRemove(index: number) {
		const removed = items[index];
		if (!removed || isDaemonNetwork(removed)) return;
		if (formData.discovery_type.type === 'Network' || formData.discovery_type.type === 'Unified') {
			formData.discovery_type = {
				...formData.discovery_type,
				subnet_ids: routedIds.filter((id) => id !== removed.id)
			};
		}
	}
</script>

{#snippet targetsHelp()}
	<div class="flex flex-wrap items-baseline gap-x-1 text-xs">
		<span>{discovery_targetsHelp()}</span>
		<span>{discovery_targetsRoutedHelp()}</span>
	</div>
{/snippet}

<div class="space-y-4">
	{#if daemonHostId == null}
		<InlineWarning title={discovery_daemonHostMissing()} body={discovery_daemonHostMissingHelp()} />
	{/if}

	{#if hasTargets}
		{#if largeRoutedSubnets.length > 0}
			<InlineWarning
				title=""
				body={discovery_routedNetworksLarge({ subnets: largeRoutedSubnets.join('\n') })}
			>
				<DocsHint
					class="mt-1"
					text={discovery_routedNetworksFaster()}
					href={docsUrl('/docs/plan-your-deployment/daemons/')}
					linkText={discovery_planningDaemonsLinkText()}
				/>
			</InlineWarning>
		{/if}
		<ListManager
			label={common_subnets()}
			helpSnippet={targetsHelp}
			placeholder={discovery_selectSubnet()}
			emptyMessage={discovery_targetsEmpty()}
			allowReorder={false}
			allowItemEdit={false}
			showSearch={true}
			options={availableSubnets}
			{items}
			optionDisplayComponent={SubnetDisplay}
			itemDisplayComponent={SubnetDisplay}
			itemRemoveUnavailable={(s) =>
				disabledWhen(isDaemonNetwork(s), discovery_daemonNetworkAlwaysScanned())}
			onAdd={(id) => (formData = withRoutedTarget(formData, id))}
			onRemove={handleRemove}
		>
			<!-- Why a daemon network can't be removed, with the docs on leaving it out. -->
			{#snippet itemRemoveUnavailablePopover()}
				<div class="max-w-xs space-y-1 px-3 py-2">
					<p class="text-xs text-secondary">{discovery_daemonNetworkAlwaysScanned()}</p>
					<DocsHint
						text={discovery_leaveOutNetwork()}
						href={docsUrl('/docs/using-scanopy/discovery/#scan-subnets')}
						linkText={discovery_leaveOutNetworkLinkText()}
					/>
				</div>
			{/snippet}
			<!-- A daemon network replaced by a subnet inside it says what this scan sweeps instead. -->
			{#snippet itemExpandedSnippet({ item })}
				{@const inside = isDaemonNetwork(item) ? replaced.get(item.id) : undefined}
				{#if inside}
					<p class="w-full text-xs leading-6 text-secondary">
						<MessageWithSlots text={discovery_daemonNetworkReplaced({ subnets: slot('subnets') })}>
							{#snippet part()}
								<span class="inline-flex flex-wrap gap-1 align-middle">
									{#each inside as subnet (subnet.id)}
										<EntityTag
											entityRef={entityRef('Subnet', subnet.id, subnet)}
											label={subnet.name}
											icon={entities.getIconComponent('Subnet')}
											color={entities.getColorHelper('Subnet').color}
										/>
									{/each}
								</span>
							{/snippet}
						</MessageWithSlots>
					</p>
				{/if}
			{/snippet}
		</ListManager>
	{/if}
</div>
