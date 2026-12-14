<script lang="ts">
	import type { AnyFieldApi } from '@tanstack/svelte-form';
	import InlineWarning from '#lib/shared/components/feedback/InlineWarning.svelte';
	import TextInput from '#lib/shared/components/forms/input/TextInput.svelte';
	import { required } from '#lib/shared/components/forms/validators.ts';
	import FeatureCard from '../FeatureCard.svelte';
	import FeatureRow from '../FeatureRow.svelte';
	import { featureProps, type Feature } from '../server-setup-features.ts';
	import { rules } from '../server-setup-form.ts';
	import {
		settings_serverSetup_allServerSlotsTaken,
		settings_serverSetup_alreadyOnTitle,
		settings_serverSetup_choicesTitle,
		settings_serverSetup_serverNameHelp,
		settings_serverSetup_serverNameLabel
	} from '#lib/paraglide/messages.js';

	/** The features the deployment turns on, then the ones the user chooses. */
	interface Props {
		// eslint-disable-next-line @typescript-eslint/no-explicit-any
		form: { Field: any };
		onFeatures: Feature[];
		choiceFeatures: Feature[];
		airGapped: boolean;
		allServersTaken: boolean;
		productionLocked: boolean;
	}

	let { form, onFeatures, choiceFeatures, airGapped, allServersTaken, productionLocked }: Props =
		$props();
</script>

{#if allServersTaken}
	<InlineWarning title={settings_serverSetup_allServerSlotsTaken()} />
{/if}
<form.Field name="server_name" validators={rules(() => true, required)}>
	{#snippet children(field: AnyFieldApi)}
		<TextInput
			label={settings_serverSetup_serverNameLabel()}
			id="server-setup-name"
			helpText={settings_serverSetup_serverNameHelp()}
			{field}
		/>
	{/snippet}
</form.Field>
<section class="space-y-2">
	<h3 class="text-sm font-semibold text-primary">
		{settings_serverSetup_alreadyOnTitle()}
	</h3>
	<div class="card-static card divide-y divide-gray-200 p-0 dark:divide-gray-700">
		{#each onFeatures as feature (feature.field)}
			<form.Field name={feature.field}>
				{#snippet children(field: AnyFieldApi)}
					<FeatureRow {field} {...featureProps(feature, airGapped, productionLocked)} />
				{/snippet}
			</form.Field>
		{/each}
	</div>
</section>
<section class="space-y-2">
	<h3 class="text-sm font-semibold text-primary">{settings_serverSetup_choicesTitle()}</h3>
	<div class="grid gap-3">
		{#each choiceFeatures as feature (feature.field)}
			<form.Field name={feature.field}>
				{#snippet children(field: AnyFieldApi)}
					<FeatureCard {field} {...featureProps(feature, airGapped, productionLocked)} />
				{/snippet}
			</form.Field>
		{/each}
	</div>
</section>
