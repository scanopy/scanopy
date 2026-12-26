<script lang="ts">
	import { ChevronRight, CircleCheck, Lock, X } from '@lucide/svelte';
	import { useRecordSetupItemMutation } from '#lib/features/organizations/queries.ts';
	import type { components } from '#lib/api/schema';
	import DiscoveryEstimation from '#lib/features/discovery/components/DiscoveryEstimation.svelte';
	import SessionProgress from '#lib/features/discovery/components/cards/SessionProgress.svelte';
	import { isFullScan } from '#lib/features/discovery/utils/fullScan.ts';
	import { setupItems } from '#lib/shared/stores/metadata.ts';
	import { trackEvent } from '#lib/shared/utils/analytics.ts';
	import { common_dismiss, gettingStarted_emailNotification } from '#lib/paraglide/messages.js';
	import { useCan } from '#lib/features/auth/access.ts';
	import { followAppPath } from '#lib/shared/stores/url-state.ts';
	import type { SetupListEntry } from '../setup-list';
	import { pendingTag, setupRowView, type PendingInstall } from '../setup-row-view';
	import Tag from '#lib/shared/components/data/Tag.svelte';
	import InstallStages from '#lib/shared/components/setup/InstallStages.svelte';
	import { diagnoseCommands } from '#lib/shared/components/setup/setup-method.ts';
	import SetupItemSummary from './SetupItemSummary.svelte';

	type DiscoveryUpdatePayload = components['schemas']['DiscoveryUpdatePayload'];

	let {
		entry,
		session = null,
		pending = null,
		hasEmail = false
	}: {
		entry: SetupListEntry;
		/** The running first scan, for a RunFirstScan row. */
		session?: DiscoveryUpdatePayload | null;
		/** The daemon or server an InstallDaemon or InstallServer row names, before it connects or runs. */
		pending?: PendingInstall | null;
		hasEmail?: boolean;
	} = $props();

	let item = $derived(entry.item);
	let done = $derived(entry.state === 'Done');
	/** A step waiting on an earlier one: shown disabled, with nothing to click. */
	let locked = $derived(entry.state === 'Locked');
	const can = useCan();
	/** A step the user can dismiss: a dismissable step, and Setup write (a Viewer has none). The
	 *  server lists only the steps whose resources the user can write, so that covers the rest. */
	let dismissable = $derived(
		setupItems.getMetadata(item.type).dismissable && can('Setup', 'Write')
	);
	const recordSetupItem = useRecordSetupItemMutation();
	/** A first-scan row whose scan is running shows its progress, with nothing to click. */
	let running = $derived(!done && !locked && item.type === 'RunFirstScan' && session !== null);
	/** An open first step, without which Scanopy maps nothing: tinted blue, as the sidebar's Setup
	 *  entry is while one is open. */
	let firstStep = $derived(!done && !locked && setupItems.getMetadata(item.type).first_step);
	const firstStepCardClass =
		'border-blue-500/40 bg-blue-500/5 hover:ring-blue-500/60 dark:bg-blue-500/10';
	let Icon = $derived(setupItems.getIconComponent(item.type));
	let iconColors = $derived(setupItems.getColorHelper(item.type));

	let view = $derived(setupRowView(item, done ? null : pending));

	function runFix() {
		trackEvent('setup_item_action_clicked', { item_type: item.type });
		followAppPath(entry.fix_path, { source: 'setup_tab' });
	}
</script>

{#snippet body()}
	<!-- The icon tile the app's other interactive cards use (SupportTab, ConfirmEntityModal). -->
	<div
		class="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg {done || locked
			? ''
			: iconColors.bg}"
	>
		{#if done}
			<CircleCheck class="h-5 w-5 text-success" />
		{:else if locked}
			<Lock class="h-5 w-5 text-tertiary" />
		{:else}
			<Icon class="h-5 w-5 {iconColors.icon}" />
		{/if}
	</div>
	<div class="min-w-0 flex-1 space-y-1">
		<SetupItemSummary {view} {done} />
		{#if !done && pending}
			<!-- The pending daemon's or server's status, and how far its install got. Its stages
			     keep their own links, over the card's button. -->
			<div class="pointer-events-auto relative z-10 space-y-2 pt-1">
				<Tag {...pendingTag(pending)} />
				{#if pending.report}
					<InstallStages
						target={pending.target}
						report={pending.report}
						diagnose={diagnoseCommands(
							pending.target,
							pending.target === 'daemon' ? pending.os : null,
							null
						)}
					/>
				{/if}
			</div>
		{/if}
		{#if running && session}
			<div class="space-y-1 pt-1">
				<DiscoveryEstimation
					phase={session.phase}
					hosts_discovered={session.hosts_discovered}
					estimated_remaining_secs={session.estimated_remaining_secs}
					is_full_scan={isFullScan(session.discovery_type)}
				/>
				<SessionProgress
					session_id={session.session_id}
					phase={session.phase}
					progress={session.progress}
				/>
				{#if hasEmail}
					<p class="text-xs text-secondary">{gettingStarted_emailNotification()}</p>
				{/if}
			</div>
		{/if}
	</div>
{/snippet}

<!-- An open row is an interactive card (`card` without `card-static` rings on hover, as the
     app's other clickable cards do). A transparent button covers the card and runs the fix; the
     content sits over it with pointer events off, except the entity chips, which keep their own
     tooltip and click. The label on the right says what the card click does. A done row, a locked
     row, and a first-scan row whose scan is running, is a static card that only reports. An open
     dismissable row also has an X that records it done. -->
<li>
	{#if done || locked || running}
		<div
			class="card card-static flex items-center gap-3 p-4 {done
				? 'opacity-70'
				: locked
					? 'opacity-50'
					: firstStep
						? firstStepCardClass
						: ''}"
		>
			{@render body()}
		</div>
	{:else}
		<div
			class="card relative flex cursor-pointer items-center gap-3 p-4 has-focus-visible:ring-2 has-focus-visible:ring-blue-500 {firstStep
				? firstStepCardClass
				: ''}"
		>
			<button
				type="button"
				class="absolute inset-0 cursor-pointer rounded-2xl focus-visible:outline-none"
				aria-label="{view.title}: {view.action}"
				onclick={runFix}
			></button>
			<div class="pointer-events-none relative flex min-w-0 flex-1 items-center gap-3">
				{@render body()}
				<span
					class="flex shrink-0 items-center gap-1 text-sm {firstStep
						? 'font-medium text-blue-700 dark:text-blue-300'
						: 'text-secondary'}"
				>
					{view.action}
					<ChevronRight size={16} />
				</span>
				{#if dismissable}
					<button
						type="button"
						class="btn-icon pointer-events-auto relative z-10 shrink-0 rounded-lg p-1"
						aria-label={common_dismiss()}
						title={common_dismiss()}
						onclick={(e) => {
							e.stopPropagation();
							recordSetupItem.mutate({ item: item.type, dismissed: true });
						}}
					>
						<X size={16} />
					</button>
				{/if}
			</div>
		</div>
	{/if}
</li>
