<script lang="ts">
	import posthog from 'posthog-js';
	import { type CookiePreferences, COOKIE_NAME, getGdprPreferences } from './CookieConsent.svelte';
	import {
		applyAttributionToPosthog,
		clearFirstTouch,
		persistFirstTouch
	} from '#lib/shared/utils/first-touch.ts';
	import { setCookie } from '#lib/shared/utils/cookies.ts';
	import InfoCard from '#lib/shared/components/data/InfoCard.svelte';
	import MessageWithLinks from '#lib/shared/components/data/MessageWithLinks.svelte';
	import { slot } from '#lib/shared/components/data/MessageWithSlots.svelte';
	import { PRIVACY_URL } from '#lib/shared/utils/site-links.ts';
	import {
		common_analytics,
		common_marketing,
		common_necessary,
		cookies_acceptAll,
		cookies_alwaysOn,
		cookies_analyticsDesc,
		cookies_marketingDesc,
		cookies_necessaryDesc,
		cookies_preferencesDesc,
		auth_privacyLinkText,
		cookies_rejectAll,
		cookies_savePreferences
	} from '#lib/paraglide/messages.js';

	let { onSave, hidden = false }: { onSave?: () => void; hidden?: boolean } = $props();

	const COOKIE_DAYS = 365;

	let preferences: CookiePreferences = $state({
		necessary: true,
		analytics: false,
		marketing: false,
		...getGdprPreferences()
	});

	function applyPreferences() {
		// The first-touch cookie exists only while analytics consent does.
		if (preferences.analytics) persistFirstTouch();
		else clearFirstTouch();
		if (posthog.__loaded) {
			if (preferences.analytics) {
				posthog.opt_in_capturing();
				applyAttributionToPosthog(posthog);
			} else {
				posthog.opt_out_capturing();
			}
		}
	}

	function savePreferences() {
		setCookie(COOKIE_NAME, JSON.stringify(preferences), COOKIE_DAYS);
		applyPreferences();
		onSave?.();
	}

	export function acceptAll() {
		preferences = { necessary: true, analytics: true, marketing: true };
		savePreferences();
	}

	export function rejectAll() {
		preferences = { necessary: true, analytics: false, marketing: false };
		savePreferences();
	}
</script>

{#if hidden}
	<!-- Hidden instance used only for acceptAll/rejectAll methods -->
{:else}
	<div class="space-y-4">
		<p class="text-sm text-secondary">
			<MessageWithLinks
				text={cookies_preferencesDesc({ privacy: slot('privacy') })}
				links={{ privacy: { href: PRIVACY_URL, label: auth_privacyLinkText() } }}
			/>
		</p>

		<div class="space-y-3">
			<!-- Necessary -->
			<InfoCard variant="compact">
				<div class="flex items-center justify-between">
					<label class="flex cursor-pointer items-center gap-3">
						<input type="checkbox" checked disabled class="accent-blue-600" />
						<span class="text-sm font-medium text-primary">{common_necessary()}</span>
					</label>
					<span class="text-xs tracking-wider text-tertiary uppercase">{cookies_alwaysOn()}</span>
				</div>
				<p class="text-xs leading-relaxed text-secondary">{cookies_necessaryDesc()}</p>
			</InfoCard>

			<!-- Analytics -->
			<InfoCard variant="compact">
				<div class="flex items-center justify-between">
					<label class="flex cursor-pointer items-center gap-3">
						<input type="checkbox" bind:checked={preferences.analytics} class="accent-blue-600" />
						<span class="text-sm font-medium text-primary">{common_analytics()}</span>
					</label>
				</div>
				<p class="text-xs leading-relaxed text-secondary">{cookies_analyticsDesc()}</p>
			</InfoCard>

			<!-- Marketing -->
			<InfoCard variant="compact">
				<div class="flex items-center justify-between">
					<label class="flex cursor-pointer items-center gap-3">
						<input type="checkbox" bind:checked={preferences.marketing} class="accent-blue-600" />
						<span class="text-sm font-medium text-primary">{common_marketing()}</span>
					</label>
				</div>
				<p class="text-xs leading-relaxed text-secondary">{cookies_marketingDesc()}</p>
			</InfoCard>
		</div>

		<div class="flex flex-wrap justify-end gap-2 border-t border-(--color-border) pt-3">
			<button type="button" onclick={rejectAll} class="btn-secondary">{cookies_rejectAll()}</button>
			<button type="button" onclick={acceptAll} class="btn-secondary">{cookies_acceptAll()}</button>
			<button type="button" onclick={savePreferences} class="btn-primary">
				{cookies_savePreferences()}
			</button>
		</div>
	</div>
{/if}
