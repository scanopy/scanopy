<script lang="ts">
	import { Link2Off } from '@lucide/svelte';
	import AppBanner from './AppBanner.svelte';
	import { docsUrl } from '#lib/shared/utils/docs.ts';
	import {
		publicUrlBanner_both,
		publicUrlBanner_email,
		publicUrlBanner_oidc,
		settings_serverSetup_configLinkText
	} from '#lib/paraglide/messages.js';

	/**
	 * The server never had `SCANOPY_PUBLIC_URL` set, so links it builds point at the localhost
	 * default. Shown only when a feature that sends those links is on: with email, new users
	 * can't open their verification link; with OIDC, the provider rejects the callback.
	 */
	let { url, email, oidc }: { url: string; email: boolean; oidc: boolean } = $props();

	let body = $derived(
		email && oidc
			? publicUrlBanner_both({ url })
			: email
				? publicUrlBanner_email({ url })
				: publicUrlBanner_oidc({ url })
	);
</script>

<AppBanner variant="warning" icon={Link2Off} {body}>
	{#snippet actions()}
		<!-- eslint-disable svelte/no-navigation-without-resolve -->
		<a
			href={docsUrl('/docs/reference/server-configuration/')}
			target="_blank"
			rel="noopener noreferrer"
			class="ml-2 rounded-sm px-2 py-0.5 text-xs font-medium underline hover:no-underline"
		>
			{settings_serverSetup_configLinkText()}
		</a>
		<!-- eslint-enable svelte/no-navigation-without-resolve -->
	{/snippet}
</AppBanner>
