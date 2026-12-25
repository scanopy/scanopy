<script lang="ts">
	import type { AnyFormApi } from '@tanstack/form-core';
	import type { AnyFieldApi } from '@tanstack/svelte-form';
	import type { FormValue } from '#lib/shared/components/forms/validators.ts';
	import { url, urlWithoutPort } from '#lib/shared/components/forms/validators.ts';
	import Checkbox from '#lib/shared/components/forms/input/Checkbox.svelte';
	import TextInput from '#lib/shared/components/forms/input/TextInput.svelte';
	import InlineDanger from '#lib/shared/components/feedback/InlineDanger.svelte';

	import InlineSuccess from '#lib/shared/components/feedback/InlineSuccess.svelte';
	import DocsHint from '#lib/shared/components/feedback/DocsHint.svelte';
	import InlineWarning from '#lib/shared/components/feedback/InlineWarning.svelte';
	import SelectSite from '#lib/features/sites/components/SelectSite.svelte';
	import RadioGroup from '#lib/shared/components/forms/input/RadioGroup.svelte';
	import OsSelector from '../../OsSelector.svelte';
	import { DEFAULT_DAEMON_PORT, isHttpUrl, isHttpsUrl, type DaemonOS } from '../../../utils';
	import { fieldDefs } from '../../../config';
	import type { components } from '#lib/api/schema';
	import { daemonReachProblems } from '#lib/shared/stores/metadata.ts';
	import { useConfigQuery, isCloud } from '#lib/shared/stores/config-query.ts';
	import { docsUrl } from '#lib/shared/utils/docs.ts';
	import {
		common_name,
		common_port,
		daemons_config_behindProxy,
		daemons_config_behindProxyHelp,
		daemons_config_behindProxyHelpCloud,
		daemons_config_daemonUrl,
		daemons_config_daemonUrlHelpNoPort,
		daemons_config_mode,
		daemons_config_modeDaemonPollHelp,
		daemons_config_modeServerPollHelp,
		daemons_mode_daemonPoll,
		daemons_mode_serverPoll,
		daemons_config_namePlaceholder,
		daemons_config_portHelpServerPoll,
		daemons_siteCannotChange,
		daemons_docsPlanning,
		daemons_docsPlanningLinkText,
		daemons_docsPollingMode,
		common_daemonConnectionGuideLinkText,
		daemons_httpDaemonUrlWarning,
		daemons_configureReachabilityFailed,
		daemons_portReachable,
		daemons_osHelp,
		daemons_osLocked,
		daemons_daemonPollNeedsPublicUrl,
		daemons_daemonPollNeedsPublicUrlTitle,
		common_publicUrlUnsetDocsHint,
		errors_daemon_url_requires_https,
		settings_serverSetup_configLinkText
	} from '#lib/paraglide/messages.js';

	interface Props {
		form: Pick<AnyFormApi, 'setFieldValue' | 'getFieldMeta' | 'validateField'> & {
			// The component's type depends on the form's values, which this step doesn't know.
			// eslint-disable-next-line @typescript-eslint/no-explicit-any
			Field: any;
		};
		formValues: Record<string, string | number | boolean>;
		selectedSiteId: string;
		onSiteChange: (id: string) => void;
		onNameInput?: () => void;
		/** Daemon identity is frozen once Configure is left — the record is provisioned from it. */
		identityLocked: boolean;
		isFirstDaemon?: boolean;
		onReachabilityChange?: (reachable: boolean | null) => void;
		reachabilityResult?: components['schemas']['TestReachabilityResponse'] | null;
		/** The OS the daemon will run on. Chosen here because the integrations set up next read
		 *  files on that machine, and their paths are written for its OS. */
		selectedOS: DaemonOS;
		onOsSelect: (os: DaemonOS) => void;
		/** Fixed once integrations were created for the chosen OS. */
		osLocked?: boolean;
	}

	let {
		form,
		formValues,
		selectedSiteId,
		onSiteChange,
		onNameInput,
		identityLocked,
		isFirstDaemon = false,
		onReachabilityChange,
		reachabilityResult = $bindable(null),
		selectedOS,
		onOsSelect,
		osLocked = false
	}: Props = $props();

	// Get validators for a field
	function getValidators(fieldId: string) {
		const def = fieldDefs.find((d) => d.id === fieldId);
		if (!def?.validators || def.validators.length === 0) return {};

		return {
			onBlur: ({ value }: { value: FormValue }) => {
				for (const validator of def.validators!) {
					const error = validator(value);
					if (error) return error;
				}
				return undefined;
			}
		};
	}

	let nameDef = fieldDefs.find((d) => d.id === 'name')!;
	let modeDef = fieldDefs.find((d) => d.id === 'mode')!;
	let daemonUrlDef = fieldDefs.find((d) => d.id === 'daemonUrl')!;
	let daemonPortDef = fieldDefs.find((d) => d.id === 'daemonPort')!;

	const configQuery = useConfigQuery();
	// Read when the field validates, so it holds for a config that arrives later.
	let requiresHttps = $derived(configQuery.data?.daemon_url_requires_https ?? false);
	const daemonUrlValidators = {
		onBlur: ({ value, fieldApi }: { value: FormValue; fieldApi: AnyFieldApi }) =>
			getValidators(daemonUrlDef.id).onBlur?.({ value }) ??
			(fieldApi.form.getFieldValue('behindProxy') && !isHttpUrl(String(value ?? ''))
				? url(value)
				: urlWithoutPort(value)) ??
			(requiresHttps && !isHttpsUrl(String(value ?? ''))
				? errors_daemon_url_requires_https()
				: undefined)
	};

	// Which addresses are valid depends on the proxy checkbox, so an address already entered is
	// checked again when it changes.
	function recheckDaemonUrl() {
		if (form.getFieldMeta(daemonUrlDef.id)?.isTouched) {
			form.validateField(daemonUrlDef.id, 'blur');
		}
	}

	let isServerPoll = $derived(formValues.mode === 'server_poll');

	// A Daemon Poll daemon dials the server at its configured address. When that was never set,
	// the install command would point the daemon at localhost, so only Server Poll is offered.
	let daemonPollBlocked = $derived(configQuery.data?.public_url_mismatched ?? false);
	$effect(() => {
		if (daemonPollBlocked && !identityLocked && formValues.mode === 'daemon_poll') {
			form.setFieldValue(modeDef.id, 'server_poll');
		}
	});
	let daemonUrl = $derived(String(formValues.daemonUrl ?? ''));
	let daemonPort = $derived(Number(formValues.daemonPort) || DEFAULT_DAEMON_PORT);
	let showHttpWarning = $derived.by(() => {
		if (requiresHttps) return false;
		try {
			const parsed = new URL(daemonUrl);
			if (parsed.protocol !== 'http:') return false;
			const host = parsed.hostname;
			if (host === 'localhost' || host === '127.0.0.1' || host === '::1') return false;
			// Suppress while user is still typing a localhost address
			if ('localhost'.startsWith(host) || '127.0.0.1'.startsWith(host)) return false;
			return true;
		} catch {
			// URL is incomplete/invalid — don't show warning yet
			return false;
		}
	});

	// Reset reachability when URL or port changes
	let prevUrlPort = $state('');
	$effect(() => {
		const key = `${daemonUrl}:${daemonPort}:${formValues.behindProxy}`;
		if (key !== prevUrlPort) {
			prevUrlPort = key;
			reachabilityResult = null;
			onReachabilityChange?.(null);
		}
	});
</script>

<div class="space-y-4">
	<DocsHint
		text={daemons_docsPlanning()}
		href="https://scanopy.net/docs/plan-your-deployment/daemons/"
		linkText={daemons_docsPlanningLinkText()}
	/>

	{#if !isFirstDaemon}
		<SelectSite
			{selectedSiteId}
			onSiteChange={(id) => onSiteChange(id)}
			disabled={identityLocked}
			disabledReason={daemons_siteCannotChange()}
		/>
	{/if}

	<!-- Name -->
	<div oninput={() => onNameInput?.()}>
		<form.Field name={nameDef.id} validators={getValidators(nameDef.id)}>
			{#snippet children(field: AnyFieldApi)}
				<TextInput
					label={common_name()}
					{field}
					id={nameDef.id}
					placeholder={daemons_config_namePlaceholder()}
					required={true}
				/>
			{/snippet}
		</form.Field>
	</div>

	<!-- Mode -->
	<form.Field name={modeDef.id}>
		{#snippet children(field: AnyFieldApi)}
			<RadioGroup
				label={daemons_config_mode()}
				id="daemon-mode"
				{field}
				options={[
					{
						value: 'daemon_poll',
						label: daemons_mode_daemonPoll(),
						helpText: daemonPollBlocked
							? daemons_daemonPollNeedsPublicUrl({ url: configQuery.data?.public_url ?? '' })
							: daemons_config_modeDaemonPollHelp(),
						disabled: daemonPollBlocked
					},
					{
						value: 'server_poll',
						label: daemons_mode_serverPoll(),
						helpText: daemons_config_modeServerPollHelp()
					}
				]}
				disabled={identityLocked}
			/>
		{/snippet}
	</form.Field>

	{#if daemonPollBlocked && !identityLocked}
		<InlineWarning title={daemons_daemonPollNeedsPublicUrlTitle()}>
			<DocsHint
				text={common_publicUrlUnsetDocsHint()}
				href={docsUrl('/docs/reference/server-configuration/')}
				linkText={settings_serverSetup_configLinkText()}
			/>
		</InlineWarning>
	{/if}

	<DocsHint
		text={daemons_docsPollingMode()}
		href="https://scanopy.net/docs/plan-your-deployment/daemons/#choosing-a-polling-mode"
		linkText={common_daemonConnectionGuideLinkText()}
	/>

	<!-- Server Poll: URL + Port side-by-side with port forwarding hint -->
	{#if isServerPoll}
		<div class="grid grid-cols-[1fr_auto] gap-4">
			<form.Field name={daemonUrlDef.id} validators={daemonUrlValidators}>
				{#snippet children(field: AnyFieldApi)}
					<TextInput
						label={daemons_config_daemonUrl()}
						{field}
						id={daemonUrlDef.id}
						placeholder={String(
							typeof daemonUrlDef.placeholder === 'function'
								? daemonUrlDef.placeholder()
								: (daemonUrlDef.placeholder ?? '')
						)}
						required={true}
						helpText={daemons_config_daemonUrlHelpNoPort()}
					/>
				{/snippet}
			</form.Field>

			<div class="w-48">
				<form.Field name={daemonPortDef.id} validators={getValidators(daemonPortDef.id)}>
					{#snippet children(field: AnyFieldApi)}
						<TextInput
							label={common_port()}
							{field}
							id={daemonPortDef.id}
							type="number"
							placeholder={String(daemonPortDef.placeholder ?? '')}
							helpText={daemons_config_portHelpServerPoll()}
						/>
					{/snippet}
				</form.Field>
			</div>
		</div>

		{#if showHttpWarning}
			<InlineWarning title="" body={daemons_httpDaemonUrlWarning()} />
		{/if}

		{#if !isHttpUrl(daemonUrl)}
			<form.Field name="behindProxy" listeners={{ onChange: recheckDaemonUrl }}>
				{#snippet children(field: AnyFieldApi)}
					<Checkbox
						label={daemons_config_behindProxy()}
						{field}
						id="behindProxy"
						helpText={configQuery.data && isCloud(configQuery.data)
							? daemons_config_behindProxyHelpCloud()
							: daemons_config_behindProxyHelp()}
					/>
				{/snippet}
			</form.Field>
		{/if}

		<!-- Reachability result (driven by parent) -->
		{#if reachabilityResult}
			{#if reachabilityResult.reachable}
				<InlineSuccess title={daemons_portReachable()} />
			{:else}
				<InlineDanger
					title={reachabilityResult.error ?? 'Port is not reachable'}
					body={reachabilityResult.problem &&
					daemonReachProblems.getMetadata(reachabilityResult.problem).is_proxy_certificate
						? daemonReachProblems.getDescription(reachabilityResult.problem)
						: daemons_configureReachabilityFailed()}
				/>
			{/if}
		{/if}
	{/if}

	<div class="space-y-2">
		<OsSelector
			{selectedOS}
			{onOsSelect}
			showMethods={false}
			osDisabled={osLocked}
			minimumOsTarget="daemon"
		/>
		<p class="text-xs text-muted">{osLocked ? daemons_osLocked() : daemons_osHelp()}</p>
	</div>
</div>
