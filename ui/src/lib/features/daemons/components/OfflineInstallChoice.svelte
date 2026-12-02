<script lang="ts" module>
	import type { components } from '#lib/api/schema';

	export type DaemonBundleStatus = components['schemas']['DaemonBundleStatus'];

	/**
	 * Whether offline commands can be built: the server holds a bundle and has a public URL for
	 * daemon hosts to download it from.
	 */
	export function offlineCommandsReady(
		bundle: DaemonBundleStatus | null | undefined,
		publicUrlConfigured: boolean
	): boolean {
		return bundle?.contents.type === 'present' && publicUrlConfigured;
	}

	/** The docs section on installing a daemon on an air-gapped host. */
	export const OFFLINE_DOCS_URL =
		'https://scanopy.net/docs/setting-up-daemons/installing-daemons/#hosts-with-no-internet-access';
</script>

<script lang="ts">
	import CodeContainer from '#lib/shared/components/data/CodeContainer.svelte';
	import InlineWarning from '#lib/shared/components/feedback/InlineWarning.svelte';
	import SegmentedControl from '#lib/shared/components/forms/SegmentedControl.svelte';
	import {
		common_airGapped,
		common_online,
		daemons_offline_airGappedTooltip,
		daemons_offline_hostLabel,
		daemons_offline_onlineTooltip,
		daemons_offline_mismatchBody,
		daemons_offline_mismatchTitle,
		daemons_offline_missingBody,
		daemons_offline_missingTitle,
		daemons_offline_publicUrlBody,
		daemons_offline_publicUrlFeature,
		daemons_offline_publicUrlTitle
	} from '#lib/paraglide/messages.js';

	interface Props {
		/** The daemon host is air-gapped: it reaches this server and not the internet. */
		offline: boolean;
		onOfflineChange: (offline: boolean) => void;
		/** The server's bundle. `null` on Scanopy Cloud, which never offers the choice. */
		bundle: DaemonBundleStatus | null | undefined;
		publicUrl: string;
		publicUrlConfigured: boolean;
	}

	let { offline, onOfflineChange, bundle, publicUrl, publicUrlConfigured }: Props = $props();

	let bundleVersion = $derived(
		bundle?.contents.type === 'present' ? bundle.contents.version : null
	);
	let mismatched = $derived(bundleVersion !== null && bundleVersion !== bundle?.server_version);

	const AIR_GAPPED = 'air_gapped';
	let options = $derived([
		{ value: 'online', label: common_online(), tooltip: daemons_offline_onlineTooltip() },
		{ value: AIR_GAPPED, label: common_airGapped(), tooltip: daemons_offline_airGappedTooltip() }
	]);
</script>

{#if bundle}
	<div class="flex flex-wrap items-center gap-2">
		<span class="text-sm text-secondary">{daemons_offline_hostLabel()}</span>
		<SegmentedControl
			{options}
			selected={offline ? AIR_GAPPED : 'online'}
			onchange={(value) => onOfflineChange(value === AIR_GAPPED)}
			size="md"
		/>
	</div>

	{#if offline}
		{#if !publicUrlConfigured}
			<InlineWarning
				title={daemons_offline_publicUrlTitle()}
				body={daemons_offline_publicUrlBody({
					features: daemons_offline_publicUrlFeature(),
					url: publicUrl
				})}
			/>
		{:else if bundleVersion === null}
			<InlineWarning
				title={daemons_offline_missingTitle()}
				body={daemons_offline_missingBody({ path: bundle.path })}
			/>
			<CodeContainer
				language="bash"
				expandable={false}
				maxHeight=""
				code={bundle.download_command}
			/>
		{:else if mismatched}
			<InlineWarning
				title={daemons_offline_mismatchTitle()}
				body={daemons_offline_mismatchBody({
					bundleVersion,
					serverVersion: bundle.server_version,
					path: bundle.path
				})}
			/>
			<CodeContainer
				language="bash"
				expandable={false}
				maxHeight=""
				code={bundle.download_command}
			/>
		{/if}
	{/if}
{/if}
