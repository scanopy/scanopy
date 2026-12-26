<script lang="ts">
	import { getLocalDateTimeMin } from '#lib/shared/utils/formatting.ts';
	import { createForm } from '@tanstack/svelte-form';
	import { submitForm } from '#lib/shared/components/forms/form-context.ts';
	import { required, max } from '#lib/shared/components/forms/validators.ts';
	import GenericModal from '#lib/shared/components/layout/GenericModal.svelte';
	import ModalHeaderIcon from '#lib/shared/components/layout/ModalHeaderIcon.svelte';
	import { pushError } from '#lib/shared/stores/feedback.ts';
	import { apiKeyTypes, billingPlans, entities } from '#lib/shared/stores/metadata.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import TextInput from '#lib/shared/components/forms/input/TextInput.svelte';
	import DateInput from '#lib/shared/components/forms/input/DateInput.svelte';
	import RadioGroup from '#lib/shared/components/forms/input/RadioGroup.svelte';
	import Checkbox from '#lib/shared/components/forms/input/Checkbox.svelte';
	import TagPickerInline from '#lib/features/tags/components/TagPickerInline.svelte';
	import EntityMetadataSection from '#lib/shared/components/forms/EntityMetadataSection.svelte';

	// Shared components
	import ApiKeyGenerator from '#lib/shared/components/api-keys/ApiKeyGenerator.svelte';
	import PermissionSelect from '#lib/shared/components/api-keys/PermissionSelect.svelte';
	import RoleAccessSummary from '#lib/shared/components/api-keys/RoleAccessSummary.svelte';
	import SiteAccessSelect from '#lib/shared/components/api-keys/SiteAccessSelect.svelte';
	import CodeContainer from '#lib/shared/components/data/CodeContainer.svelte';
	import CollapsibleSection from '#lib/shared/components/data/CollapsibleSection.svelte';
	import InlineWarning from '#lib/shared/components/feedback/InlineWarning.svelte';
	import ConnectAgentCommand from '#lib/shared/components/setup/ConnectAgentCommand.svelte';
	import {
		mcpCommands,
		mcpWindowsHint,
		DEFAULT_CLI,
		type CliSource
	} from '#lib/shared/components/setup/setup-method.ts';
	import type { components } from '#lib/api/schema';

	import type { UserApiKey } from '../queries';
	import type { ModalAction } from '#lib/shared/components/layout/modalActions.ts';
	import {
		USER_KEY_TYPES,
		mcpShipped,
		createEmptyUserApiKeyFormData,
		useCreateUserApiKeyMutation,
		useRotateUserApiKeyMutation
	} from '../queries';
	import {
		common_tags,
		common_apiKeyNameHelp,
		common_close,
		common_delete,
		common_deleting,
		common_editName,
		common_enableApiKey,
		common_expirationDateOptional,
		common_expirationNeverHelp,
		common_name,
		common_nameRequired,
		common_siteRequired,
		common_permissions,
		common_save,
		common_saving,
		common_type,
		userApiKeys_connectAgentHint,
		userApiKeys_connectAgentHintNpm,
		common_key,
		daemons_config_serverUrl,
		userApiKeys_connectWithoutCli,
		userApiKeys_connectWithoutCliDesc,
		userApiKeys_createApiKey,
		userApiKeys_enableHelp,
		userApiKeys_mcpCommandOnceBody,
		userApiKeys_mcpCommandOnceTitle,
		userApiKeys_namePlaceholder,
		userApiKeys_permissionsHelp,
		userApiKeys_verifyEmailToCreate
	} from '#lib/paraglide/messages.js';
	import EmailVerificationNotice from '#lib/features/auth/components/EmailVerificationNotice.svelte';

	interface Props {
		isOpen?: boolean;
		onClose: () => void;
		onUpdate: (data: UserApiKey) => Promise<void> | void;
		onDelete?: ((id: string) => Promise<void> | void) | null;
		apiKey?: UserApiKey | null;
		name?: string;
	}

	let {
		isOpen = false,
		onClose,
		onUpdate,
		onDelete = null,
		apiKey = null,
		name = undefined
	}: Props = $props();

	const organizationQuery = useOrganizationQuery();
	/** Whether this org can create MCP keys: the plan has the MCP server, and it has shipped. */
	let offersMcp = $derived(
		mcpShipped() &&
			billingPlans.getMetadata(organizationQuery.data?.plan?.type ?? null).features?.mcp_server ===
				true
	);

	// Mutations
	const createMutation = useCreateUserApiKeyMutation();
	const rotateMutation = useRotateUserApiKeyMutation();

	let loading = $state(false);
	let deleting = $state(false);
	let generatedKey = $state<string | null>(null);
	/** For a new or rotated MCP key, the command that connects an AI agent with it. */
	let connectAgent = $state<components['schemas']['McpInstallCommands'] | null>(null);
	let connectCli = $state<CliSource>(DEFAULT_CLI);
	let connectHint = $derived(
		connectCli === 'npm' ? userApiKeys_connectAgentHintNpm() : userApiKeys_connectAgentHint()
	);

	let isEditing = $derived(apiKey !== null);
	let title = $derived(
		isEditing ? common_editName({ name: apiKey?.name ?? '' }) : userApiKeys_createApiKey()
	);

	const today = getLocalDateTimeMin();

	function getDefaultValues(): UserApiKey {
		return apiKey ? { ...apiKey } : createEmptyUserApiKeyFormData();
	}

	// Create form
	const form = createForm(() => ({
		defaultValues: createEmptyUserApiKeyFormData(),
		onSubmit: async ({ value }) => {
			loading = true;
			try {
				if (isEditing) {
					await onUpdate(value as UserApiKey);
				}
			} finally {
				loading = false;
			}
		}
	}));

	// Mirrored from the form store for SiteAccessSelect: form.state.values is not tracked by $derived.
	let permissionsValue = $state(createEmptyUserApiKeyFormData().permissions);
	// `null` is All sites.
	let keyTypeValue = $state(createEmptyUserApiKeyFormData().key_type);
	let siteIdsValue = $state<string[] | null>(createEmptyUserApiKeyFormData().site_ids);
	$effect(() => {
		const { unsubscribe } = form.store.subscribe(() => {
			permissionsValue = form.state.values.permissions;
			siteIdsValue = form.state.values.site_ids;
			keyTypeValue = form.state.values.key_type;
		});
		return unsubscribe;
	});

	// Reset form when modal opens
	function handleOpen() {
		const defaults = getDefaultValues();
		form.reset(defaults);
		generatedKey = null;
		connectAgent = null;
		connectCli = DEFAULT_CLI;
	}

	function handleOnClose() {
		generatedKey = null;
		connectAgent = null;
		connectCli = DEFAULT_CLI;
		onClose();
	}

	async function handleGenerateKey() {
		const formData = form.state.values as UserApiKey;

		// Validate required fields before creating
		if (!formData.name?.trim()) {
			pushError(common_nameRequired());
			return;
		}
		if (formData.site_ids !== null && !formData.site_ids.length) {
			pushError(common_siteRequired());
			return;
		}

		loading = true;
		try {
			const result = await createMutation.mutateAsync(formData);
			generatedKey = result.keyString;
			connectAgent = result.mcpInstall;
		} catch {
			// The API client reports the failure.
		} finally {
			loading = false;
		}
	}

	async function handleRotateKey() {
		const formData = form.state.values as UserApiKey;
		loading = true;
		try {
			const result = await rotateMutation.mutateAsync(formData.id);
			generatedKey = result.keyString;
			connectAgent = result.mcpInstall;
		} catch {
			// The API client reports the failure.
		} finally {
			loading = false;
		}
	}

	async function handleSubmit() {
		await submitForm(form);
	}

	async function handleDelete() {
		if (onDelete && apiKey) {
			deleting = true;
			try {
				await onDelete(apiKey.id);
			} finally {
				deleting = false;
			}
		}
	}

	// Handle site selection changes
	function handleSiteChange(siteIds: string[]) {
		form.setFieldValue('site_ids', siteIds);
	}

	function handleAllSitesChange(allSites: boolean) {
		form.setFieldValue('site_ids', allSites ? null : []);
	}

	let colorHelper = entities.getColorHelper('UserApiKey');

	let actions = $derived<ModalAction[]>([
		...(isEditing && onDelete
			? [
					{
						role: 'danger' as const,
						label: deleting ? common_deleting() : common_delete(),
						onClick: handleDelete,
						disabled: deleting || loading
					}
				]
			: []),
		{
			role: 'cancel',
			label: common_close(),
			onClick: handleOnClose,
			disabled: loading || deleting
		},
		...(isEditing
			? [
					{
						role: 'primary' as const,
						label: loading ? common_saving() : common_save(),
						onClick: handleSubmit,
						disabled: loading || deleting
					}
				]
			: [])
	]);
</script>

{#snippet value(label: string, code: string)}
	<div class="space-y-1">
		<span class="text-sm font-medium text-secondary">{label}</span>
		<CodeContainer language="bash" expandable={false} showLineNumbers={false} {code} />
	</div>
{/snippet}

{#snippet mcpKey()}
	{#if connectAgent && generatedKey}
		<InlineWarning
			title={userApiKeys_mcpCommandOnceTitle()}
			body={userApiKeys_mcpCommandOnceBody()}
		/>
		<section class="space-y-4">
			<ConnectAgentCommand
				commands={mcpCommands(connectAgent, connectCli)}
				hints={{ unix: connectHint, windows: `${mcpWindowsHint(connectCli)} ${connectHint}` }}
				cli={connectCli}
				onCliSwitch={(cli) => (connectCli = cli)}
			/>
			<CollapsibleSection title={userApiKeys_connectWithoutCli()}>
				<p class="text-sm text-secondary">{userApiKeys_connectWithoutCliDesc()}</p>
				{@render value(daemons_config_serverUrl(), connectAgent.url)}
				{@render value(common_key(), generatedKey)}
			</CollapsibleSection>
		</section>
	{/if}
{/snippet}

<GenericModal
	{isOpen}
	{title}
	{name}
	entityId={apiKey?.id}
	{form}
	size="xl"
	onClose={handleOnClose}
	onOpen={handleOpen}
	showCloseButton={true}
	{actions}
>
	{#snippet headerIcon()}
		<ModalHeaderIcon Icon={entities.getIconComponent('UserApiKey')} color={colorHelper.color} />
	{/snippet}

	<form
		onsubmit={(e) => {
			e.preventDefault();
			e.stopPropagation();
			handleSubmit();
		}}
		class="flex min-h-0 flex-1 flex-col"
	>
		<div class="min-h-0 flex-1 overflow-auto p-6">
			<div class="space-y-6">
				<div class="space-y-4">
					<form.Field
						name="name"
						validators={{
							onBlur: ({ value }) => required(value) || max(100)(value)
						}}
					>
						{#snippet children(field)}
							<TextInput
								label={common_name()}
								id="name"
								{field}
								placeholder={userApiKeys_namePlaceholder()}
								helpText={common_apiKeyNameHelp()}
								required
							/>
						{/snippet}
					</form.Field>

					{#if !isEditing && offersMcp}
						<form.Field name="key_type">
							{#snippet children(field)}
								<RadioGroup
									label={common_type()}
									id="key_type"
									{field}
									value={keyTypeValue}
									options={USER_KEY_TYPES.map((type) => ({
										value: type,
										label: apiKeyTypes.getName(type),
										helpText: apiKeyTypes.getDescription(type)
									}))}
								/>
							{/snippet}
						</form.Field>
					{/if}

					<form.Field name="permissions">
						{#snippet children(field)}
							<PermissionSelect
								{field}
								label={common_permissions()}
								helpText={userApiKeys_permissionsHelp()}
								context="api_key"
							/>
						{/snippet}
					</form.Field>

					<form.Field name="site_ids">
						<SiteAccessSelect
							selectedSiteIds={siteIdsValue ?? []}
							onChange={handleSiteChange}
							allSites={siteIdsValue === null}
							onAllSitesChange={handleAllSitesChange}
							permissionLevel={permissionsValue}
							helpText=""
							alwaysShowSelection={true}
							required={false}
						/>
					</form.Field>

					{#if permissionsValue}
						<RoleAccessSummary role={permissionsValue} />
					{/if}

					<form.Field name="tags">
						{#snippet children(field)}
							<TagPickerInline
								entityType="UserApiKey"
								label={common_tags()}
								selectedTagIds={field.state.value || []}
								onChange={(tags) => field.handleChange(tags)}
							/>
						{/snippet}
					</form.Field>

					<form.Field name="expires_at">
						{#snippet children(field)}
							<DateInput
								label={common_expirationDateOptional()}
								id="expires_at"
								{field}
								helpText={common_expirationNeverHelp()}
								min={today}
							/>
						{/snippet}
					</form.Field>

					<form.Field name="is_enabled">
						{#snippet children(field)}
							<Checkbox
								{field}
								label={common_enableApiKey()}
								helpText={userApiKeys_enableHelp()}
								id="enableApiKey"
							/>
						{/snippet}
					</form.Field>
				</div>

				<EmailVerificationNotice body={userApiKeys_verifyEmailToCreate()} />

				<!-- Key generation section -->
				<ApiKeyGenerator
					{generatedKey}
					{isEditing}
					{loading}
					onGenerate={handleGenerateKey}
					onRotate={handleRotateKey}
					result={connectAgent ? mcpKey : undefined}
				/>
			</div>
		</div>

		{#if isEditing && apiKey}
			<EntityMetadataSection entities={[apiKey]} />
		{/if}
	</form>
</GenericModal>
