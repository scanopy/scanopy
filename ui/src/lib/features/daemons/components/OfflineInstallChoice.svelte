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
	import InlineInfo from '#lib/shared/components/feedback/InlineInfo.svelte';
	import InlineWarning from '#lib/shared/components/feedback/InlineWarning.svelte';
	import DocsHint from '#lib/shared/components/feedback/DocsHint.svelte';
	import {
		daemons_offline_docsHint,
		daemons_offline_docsLinkText,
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
		/** The server's bundle. `null` on Scanopy Cloud, which never offers the choice. */
		bundle: DaemonBundleStatus | null | undefined;
		publicUrl: string;
		publicUrlConfigured: boolean;
	}

	let { offline, bundle, publicUrl, publicUrlConfigured }: Props = $props();

	let bundleVersion = $derived(
		bundle?.contents.type === 'present' ? bundle.contents.version : null
	);
	let mismatched = $derived(bundleVersion !== null && bundleVersion !== bundle?.server_version);
</script>

{#snippet guide()}
	<DocsHint
		class="mt-1"
		text={daemons_offline_docsHint()}
		href={OFFLINE_DOCS_URL}
		linkText={daemons_offline_docsLinkText()}
	/>
{/snippet}

{#if bundle && offline}
	{#if !publicUrlConfigured}
		<InlineWarning
			title={daemons_offline_publicUrlTitle()}
			body={daemons_offline_publicUrlBody({
				features: daemons_offline_publicUrlFeature(),
				url: publicUrl
			})}
		/>
	{:else if bundleVersion === null}
		<InlineInfo
			title={daemons_offline_missingTitle()}
			body={daemons_offline_missingBody({ path: bundle.path })}
		>
			{@render guide()}
		</InlineInfo>
		<CodeContainer
			showLineNumbers={false}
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
		>
			{@render guide()}
		</InlineWarning>
		<CodeContainer
			showLineNumbers={false}
			language="bash"
			expandable={false}
			maxHeight=""
			code={bundle.download_command}
		/>
	{/if}
{/if}
