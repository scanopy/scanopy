<script lang="ts">
	import { Link2Off } from '@lucide/svelte';
	import AppBanner from './AppBanner.svelte';
	import { docsUrl } from '#lib/shared/utils/docs.ts';
	import { joinList } from '#lib/i18n/list.ts';
	import {
		publicUrlBanner_body,
		publicUrlBanner_bodyWithEmail,
		publicUrlBanner_daemonCommands,
		settings_serverSetup_publicUrlUseEmail,
		publicUrlBanner_invites,
		publicUrlBanner_oidc,
		settings_serverSetup_configLinkText
	} from '#lib/paraglide/messages.js';

	/**
	 * The server never had `SCANOPY_PUBLIC_URL` set, so links it builds point at the localhost
	 * default. Names each feature that builds one: invite links and daemon install commands on
	 * every server, and email links and OIDC sign-in where they're set up. With email, new users
	 * also can't open their verification link.
	 */
	let { url, email, oidc }: { url: string; email: boolean; oidc: boolean } = $props();

	let features = $derived(
		joinList(
			[
				publicUrlBanner_invites(),
				publicUrlBanner_daemonCommands(),
				...(email ? [settings_serverSetup_publicUrlUseEmail()] : []),
				...(oidc ? [publicUrlBanner_oidc()] : [])
			],
			'conjunction'
		)
	);
	let body = $derived(
		email
			? publicUrlBanner_bodyWithEmail({ features, url })
			: publicUrlBanner_body({ features, url })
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
