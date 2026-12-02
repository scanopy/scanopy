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
</script>

<script lang="ts">
	import CodeContainer from '#lib/shared/components/data/CodeContainer.svelte';
	import DocsHint from '#lib/shared/components/feedback/DocsHint.svelte';
	import InlineWarning from '#lib/shared/components/feedback/InlineWarning.svelte';
	import {
		daemons_offline_docsHint,
		daemons_offline_docsLinkText,
		daemons_offline_hostHasInternet,
		daemons_offline_hostLabel,
		daemons_offline_hostNoInternet,
		daemons_offline_fromServer,
		daemons_offline_mismatchBody,
		daemons_offline_mismatchTitle,
		daemons_offline_missingBody,
		daemons_offline_missingTitle,
		daemons_offline_publicUrlBody,
		daemons_offline_publicUrlFeature,
		daemons_offline_publicUrlTitle
	} from '#lib/paraglide/messages.js';

	const DOCS_URL =
		'https://scanopy.net/docs/setting-up-daemons/installing-daemons/#hosts-with-no-internet-access';

	interface Props {
		/** The daemon host has no internet access. */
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

	const options = [
		{ id: false, label: () => daemons_offline_hostHasInternet() },
		{ id: true, label: () => daemons_offline_hostNoInternet() }
	];
</script>

{#if bundle}
	<div class="flex flex-wrap items-center gap-2">
		<span class="text-sm text-secondary">{daemons_offline_hostLabel()}</span>
		<div class="flex gap-1">
			{#each options as option (option.id)}
				<button
					type="button"
					class="btn-sm btn-secondary {offline === option.id ? 'ring-primary ring-2' : ''}"
					aria-pressed={offline === option.id}
					onclick={() => onOfflineChange(option.id)}
				>
					{option.label()}
				</button>
			{/each}
		</div>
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
		{:else}
			<p class="text-sm text-secondary">{daemons_offline_fromServer({ version: bundleVersion })}</p>
		{/if}
		<DocsHint
			text={daemons_offline_docsHint()}
			href={DOCS_URL}
			linkText={daemons_offline_docsLinkText()}
		/>
	{/if}
{/if}
