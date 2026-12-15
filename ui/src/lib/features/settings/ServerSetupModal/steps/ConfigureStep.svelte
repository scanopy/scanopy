<script lang="ts">
	import type { AnyFieldApi } from '@tanstack/svelte-form';
	import { Contact, Database, Globe, Mail } from '@lucide/svelte';
	import TextInput from '#lib/shared/components/forms/input/TextInput.svelte';
	import DocsHint from '#lib/shared/components/feedback/DocsHint.svelte';
	import InlineInfo from '#lib/shared/components/feedback/InlineInfo.svelte';
	import {
		email as emailFormat,
		hostnameFormat,
		port,
		required
	} from '#lib/shared/components/forms/validators.ts';
	import { entities } from '#lib/shared/stores/metadata.ts';
	import { docsUrl } from '#lib/shared/utils/docs.ts';
	import type { IconComponent } from '#lib/shared/utils/types.ts';
	import {
		databasePart,
		plain,
		retentionDays,
		rules,
		serverUrl,
		smtpPasswordRule,
		type SetupFormValues
	} from '../server-setup-form.ts';
	import {
		daemons_config_serverUrl,
		settings_serverSetup_configLinkText,
		settings_serverSetup_contactEmailLabel,
		settings_serverSetup_databaseHostLabel,
		settings_serverSetup_databaseNameHelp,
		settings_serverSetup_databaseNameLabel,
		settings_serverSetup_databasePasswordLabel,
		settings_serverSetup_databasePortLabel,
		settings_serverSetup_databaseUsernameLabel,
		settings_serverSetup_defaultsHint,
		settings_serverSetup_featureAdminContactTitle,
		settings_serverSetup_featureEmailTitle,
		settings_serverSetup_featureExternalDatabaseTitle,
		settings_serverSetup_featureRetentionTitle,
		settings_serverSetup_passwordsStayInBrowser,
		settings_serverSetup_passwordHelp,
		settings_serverSetup_publicUrlBlank,
		settings_serverSetup_publicUrlHelp,
		settings_serverSetup_publicUrlTitle,
		settings_serverSetup_retentionLabel,
		settings_serverSetup_serverNameHelp,
		settings_serverSetup_serverNameLabel,
		settings_serverSetup_serverNameTitle,
		settings_serverSetup_smtpFromLabel,
		settings_serverSetup_smtpPasswordLabel,
		settings_serverSetup_smtpPortLabel,
		settings_serverSetup_smtpRelayLabel,
		settings_serverSetup_smtpUsernameLabel
	} from '#lib/paraglide/messages.js';

	/** The settings the chosen features need: the server's address, SMTP, the database, the
	 *  contact address and snapshot retention. */
	interface Props {
		// eslint-disable-next-line @typescript-eslint/no-explicit-any
		form: { Field: any };
		values: SetupFormValues;
		needsPublicUrl: boolean;
		publicUrlBlank: boolean;
		/** The chosen features that need the address, joined for the blank-address note. */
		publicUrlUses: string;
		adminContactShown: boolean;
	}

	let { form, values, needsPublicUrl, publicUrlBlank, publicUrlUses, adminContactShown }: Props =
		$props();
</script>

{#snippet sectionHeading(Icon: IconComponent, title: string)}
	<div class="flex items-center gap-2">
		<Icon class="h-4 w-4 text-secondary" />
		<h3 class="text-sm font-semibold text-primary">{title}</h3>
	</div>
{/snippet}

<section class="card-static card space-y-3 p-4">
	{@render sectionHeading(
		entities.getIconComponent('Server'),
		settings_serverSetup_serverNameTitle()
	)}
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
</section>
<!-- Passwords are filled in here, so where one can be typed, say it never leaves the browser. -->
{#if values.send_email || values.external_database}
	<InlineInfo title={settings_serverSetup_passwordsStayInBrowser()} />
{/if}
{#if needsPublicUrl}
	<section class="card-static card space-y-3 p-4">
		{@render sectionHeading(Globe as IconComponent, settings_serverSetup_publicUrlTitle())}
		<form.Field name="public_url" validators={rules(() => needsPublicUrl, serverUrl)}>
			{#snippet children(field: AnyFieldApi)}
				<TextInput
					label={daemons_config_serverUrl()}
					id="server-setup-public-url"
					placeholder="http://your-server:60072"
					helpText={settings_serverSetup_publicUrlHelp()}
					{field}
				/>
			{/snippet}
		</form.Field>
		{#if publicUrlBlank}
			<InlineInfo title={settings_serverSetup_publicUrlBlank({ features: publicUrlUses })} />
		{/if}
	</section>
{/if}

{#if values.send_email}
	<section class="card-static card space-y-3 p-4">
		{@render sectionHeading(Mail as IconComponent, settings_serverSetup_featureEmailTitle())}
		<div class="grid gap-4 sm:grid-cols-2">
			<form.Field
				name="smtp_relay"
				validators={rules(() => values.send_email, required, hostnameFormat)}
			>
				{#snippet children(field: AnyFieldApi)}
					<TextInput
						label={settings_serverSetup_smtpRelayLabel()}
						id="server-setup-smtp-relay"
						placeholder="smtp.example.com"
						required
						{field}
					/>
				{/snippet}
			</form.Field>
			<form.Field name="smtp_port" validators={rules(() => values.send_email, port)}>
				{#snippet children(field: AnyFieldApi)}
					<TextInput
						label={settings_serverSetup_smtpPortLabel()}
						id="server-setup-smtp-port"
						type="number"
						placeholder="465"
						{field}
					/>
				{/snippet}
			</form.Field>
			<form.Field name="smtp_username" validators={rules(() => values.send_email, required, plain)}>
				{#snippet children(field: AnyFieldApi)}
					<TextInput
						label={settings_serverSetup_smtpUsernameLabel()}
						id="server-setup-smtp-username"
						{field}
					/>
				{/snippet}
			</form.Field>
			<form.Field
				name="smtp_email"
				validators={rules(() => values.send_email, required, emailFormat)}
			>
				{#snippet children(field: AnyFieldApi)}
					<TextInput
						label={settings_serverSetup_smtpFromLabel()}
						id="server-setup-smtp-from"
						placeholder="scanopy@example.com"
						{field}
					/>
				{/snippet}
			</form.Field>
			<form.Field
				name="smtp_password"
				validators={rules(() => values.send_email, smtpPasswordRule)}
			>
				{#snippet children(field: AnyFieldApi)}
					<TextInput
						label={settings_serverSetup_smtpPasswordLabel()}
						id="server-setup-smtp-password"
						type="password"
						autocomplete="new-password"
						helpText={settings_serverSetup_passwordHelp()}
						{field}
					/>
				{/snippet}
			</form.Field>
		</div>
	</section>
{/if}

{#if values.external_database}
	<section class="card-static card space-y-3 p-4">
		{@render sectionHeading(
			Database as IconComponent,
			settings_serverSetup_featureExternalDatabaseTitle()
		)}
		<div class="grid gap-4 sm:grid-cols-2">
			<form.Field
				name="database_host"
				validators={rules(() => values.external_database, required, hostnameFormat)}
			>
				{#snippet children(field: AnyFieldApi)}
					<TextInput
						label={settings_serverSetup_databaseHostLabel()}
						id="server-setup-database-host"
						placeholder="db.example.com"
						required
						{field}
					/>
				{/snippet}
			</form.Field>
			<form.Field name="database_port" validators={rules(() => values.external_database, port)}>
				{#snippet children(field: AnyFieldApi)}
					<TextInput
						label={settings_serverSetup_databasePortLabel()}
						id="server-setup-database-port"
						type="number"
						placeholder="5432"
						{field}
					/>
				{/snippet}
			</form.Field>
			<form.Field
				name="database_name"
				validators={rules(() => values.external_database, required, databasePart)}
			>
				{#snippet children(field: AnyFieldApi)}
					<TextInput
						label={settings_serverSetup_databaseNameLabel()}
						id="server-setup-database-name"
						helpText={settings_serverSetup_databaseNameHelp()}
						required
						{field}
					/>
				{/snippet}
			</form.Field>
			<form.Field
				name="database_username"
				validators={rules(() => values.external_database, required, databasePart)}
			>
				{#snippet children(field: AnyFieldApi)}
					<TextInput
						label={settings_serverSetup_databaseUsernameLabel()}
						id="server-setup-database-username"
						required
						{field}
					/>
				{/snippet}
			</form.Field>
			<form.Field name="database_password">
				{#snippet children(field: AnyFieldApi)}
					<TextInput
						label={settings_serverSetup_databasePasswordLabel()}
						id="server-setup-database-password"
						type="password"
						autocomplete="new-password"
						helpText={settings_serverSetup_passwordHelp()}
						{field}
					/>
				{/snippet}
			</form.Field>
		</div>
	</section>
{/if}

{#if adminContactShown}
	<section class="card-static card space-y-3 p-4">
		{@render sectionHeading(
			Contact as IconComponent,
			settings_serverSetup_featureAdminContactTitle()
		)}
		<form.Field
			name="server_admin_contact_email"
			validators={rules(() => adminContactShown, required, emailFormat)}
		>
			{#snippet children(field: AnyFieldApi)}
				<TextInput
					label={settings_serverSetup_contactEmailLabel()}
					id="server-setup-contact-email"
					placeholder="it@example.com"
					required
					{field}
				/>
			{/snippet}
		</form.Field>
	</section>
{/if}

{#if values.retention}
	<section class="card-static card space-y-3 p-4">
		{@render sectionHeading(
			entities.getIconComponent('Snapshot'),
			settings_serverSetup_featureRetentionTitle()
		)}
		<form.Field
			name="snapshot_retention_days_override"
			validators={rules(() => values.retention, required, retentionDays)}
		>
			{#snippet children(field: AnyFieldApi)}
				<TextInput
					label={settings_serverSetup_retentionLabel()}
					id="server-setup-retention"
					type="number"
					placeholder="90"
					required
					{field}
				/>
			{/snippet}
		</form.Field>
	</section>
{/if}

<DocsHint
	text={settings_serverSetup_defaultsHint()}
	href={docsUrl('/docs/reference/server-configuration/')}
	linkText={settings_serverSetup_configLinkText()}
/>
