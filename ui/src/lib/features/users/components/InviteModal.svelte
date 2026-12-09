<script lang="ts">
	import { createForm } from '@tanstack/svelte-form';
	import GenericModal from '#lib/shared/components/layout/GenericModal.svelte';
	import ModalHeaderIcon from '#lib/shared/components/layout/ModalHeaderIcon.svelte';
	import { UserPlus, Copy, Check, Calendar, RotateCcw, Send } from '@lucide/svelte';
	import InfoCard from '#lib/shared/components/data/InfoCard.svelte';
	import { pushSuccess, pushError } from '#lib/shared/stores/feedback.ts';
	import { copyText } from '#lib/shared/utils/clipboard.ts';
	import { formatTimestamp } from '#lib/shared/utils/formatting.ts';
	import InlineWarning from '#lib/shared/components/feedback/InlineWarning.svelte';
	import {
		admittedRoles,
		orgHasSites,
		type OrganizationInvite
	} from '#lib/features/organizations/types.ts';
	import {
		formatInviteUrl,
		useCreateInviteMutation,
		useOrganizationQuery
	} from '#lib/features/organizations/queries.ts';
	import type { UserOrgPermissions } from '../types';
	import { email } from '#lib/shared/components/forms/validators.ts';
	import { metadata, entities } from '#lib/shared/stores/metadata.ts';
	import TextInput from '#lib/shared/components/forms/input/TextInput.svelte';
	import { useConfigQuery } from '#lib/shared/stores/config-query.ts';
	import DocsHint from '#lib/shared/components/feedback/DocsHint.svelte';
	import { docsUrl } from '#lib/shared/utils/docs.ts';
	import type { ModalAction } from '#lib/shared/components/layout/modalActions.ts';
	import {
		common_access,
		common_close,
		common_copied,
		common_copyLink,
		common_email,
		common_generating,
		common_sending,
		users_copyFailed,
		users_emailHelp,
		users_emailPlaceholder,
		users_expires,
		users_generateInviteLink,
		users_inviteCopied,
		users_inviteGeneratedSuccess,
		users_inviteInstructions,
		users_inviteLink,
		users_inviteSentSuccess,
		users_inviteUser,
		users_publicUrlUnsetBody,
		users_publicUrlUnsetTitle,
		settings_serverSetup_configLinkText,
		common_publicUrlUnsetDocsHint,
		users_siteAccessHelp,
		users_permissionsLevel,
		users_permissionsLevelHelp,
		users_sendInviteLink,
		users_sensitiveLink,
		users_sensitiveLinkWarning,
		users_verifyEmailToInvite
	} from '#lib/paraglide/messages.js';
	import EmailVerificationNotice from '#lib/features/auth/components/EmailVerificationNotice.svelte';

	// Shared components
	import PermissionSelect from '#lib/shared/components/api-keys/PermissionSelect.svelte';
	import RoleAccessSummary from '#lib/shared/components/api-keys/RoleAccessSummary.svelte';
	import SiteAccessSelect from '#lib/shared/components/api-keys/SiteAccessSelect.svelte';

	let {
		isOpen = $bindable(false),
		onClose,
		name = undefined
	}: { isOpen: boolean; onClose: () => void; name?: string } = $props();

	// Mutation for creating invite
	const createInviteMutation = useCreateInviteMutation();

	const organizationQuery = useOrganizationQuery();
	// A plan without sites takes only the roles that reach every site, so it has no site list.
	let hasSites = $derived(orgHasSites(organizationQuery.data));
	let roles = $derived(admittedRoles(organizationQuery.data));
	// The least privileged role the org admits.
	let defaultRole = $derived((roles.at(-1) ?? 'Viewer') as UserOrgPermissions);

	const configQuery = useConfigQuery();
	let configData = $derived(configQuery.data);

	let enableEmail = $derived(configData?.has_email_service ?? false);
	// Invite links are built from the server's address, so an unset one would send invitees to
	// localhost.
	let urlUnset = $derived(configData?.public_url_mismatched ?? false);

	// Force Svelte to track reactivity
	$effect(() => {
		void $metadata;
	});

	let copied = $state(false);
	let copyTimeoutId = $state<ReturnType<typeof setTimeout> | null>(null);
	let generatingInvite = $derived(createInviteMutation.isPending);
	let invite = $state<OrganizationInvite | null>(null);

	// Track selected site IDs for the invite
	let selectedSiteIds = $state<string[]>([]);

	// Create form
	const form = createForm(() => ({
		defaultValues: {
			permissions: 'Viewer' as UserOrgPermissions,
			email: ''
		},
		onSubmit: async () => {
			// Not used - we handle submission with handleGenerateInvite
		}
	}));

	// Mirrored from the form store: form.state.values is not tracked by $derived.
	let permissionsValue = $state<UserOrgPermissions>('Viewer');
	let emailValue = $state('');
	$effect(() => {
		const { unsubscribe } = form.store.subscribe(() => {
			permissionsValue = form.state.values.permissions;
			emailValue = form.state.values.email;
		});
		return unsubscribe;
	});
	let emailValid = $derived(!emailValue || !email(emailValue));

	let usingEmail = $derived(enableEmail && emailValue && emailValid);
	let ctaText = $derived(usingEmail ? users_sendInviteLink() : users_generateInviteLink());
	let ctaLoadingText = $derived(usingEmail ? common_sending() : common_generating());
	let CtaIcon = $derived(usingEmail ? Send : RotateCcw);

	// Handle site selection changes
	function handleSiteChange(siteIds: string[]) {
		selectedSiteIds = siteIds;
	}

	// Reset form when modal opens
	function handleOpen() {
		form.reset({ permissions: defaultRole, email: '' });
		selectedSiteIds = [];
		invite = null;
	}

	function handleClose() {
		invite = null;
		onClose();
	}

	async function handleGenerateInvite() {
		try {
			// Read values directly from form state to ensure we get current values
			const currentPermissions = form.state.values.permissions;
			const currentEmail = form.state.values.email.trim();

			const result = await createInviteMutation.mutateAsync({
				permissions: currentPermissions,
				site_ids: hasSites ? selectedSiteIds : [],
				email: currentEmail
			});
			invite = result;
			pushSuccess(currentEmail ? users_inviteSentSuccess() : users_inviteGeneratedSuccess());
		} catch {
			// The API client reports the failure.
		}
	}

	const isSecureContext =
		window.isSecureContext ||
		window.location.hostname === 'localhost' ||
		window.location.hostname === '127.0.0.1';

	async function handleCopy() {
		if (!invite) return;

		try {
			await copyText(formatInviteUrl(invite));
			copied = true;
			pushSuccess(users_inviteCopied());

			// Reset copied state after 2 seconds
			if (copyTimeoutId) {
				clearTimeout(copyTimeoutId);
			}
			copyTimeoutId = setTimeout(() => {
				copied = false;
			}, 2000);
		} catch (err) {
			pushError(users_copyFailed());
			console.error('Failed to copy:', err);
		}
	}

	// Cleanup timeout on component destroy
	$effect(() => {
		if (!isOpen && copyTimeoutId) {
			clearTimeout(copyTimeoutId);
			copyTimeoutId = null;
			copied = false;
		}
	});

	let actions = $derived<ModalAction[]>([
		{ role: 'cancel', label: common_close(), onClick: handleClose }
	]);
</script>

<GenericModal
	{isOpen}
	title={users_inviteUser()}
	{name}
	size="xl"
	onClose={handleClose}
	onOpen={handleOpen}
	showCloseButton={true}
	{actions}
>
	{#snippet headerIcon()}
		<ModalHeaderIcon Icon={UserPlus} color={entities.getColorHelper('User').color} />
	{/snippet}

	<div class="flex min-h-0 flex-1 flex-col">
		<div class="flex-1 overflow-auto p-6">
			<div class="space-y-6">
				<p class="text-sm text-secondary">
					{users_inviteInstructions()}
				</p>

				{#if urlUnset}
					<InlineWarning
						title={users_publicUrlUnsetTitle()}
						body={users_publicUrlUnsetBody({ url: configData?.public_url ?? '' })}
					>
						<DocsHint
							text={common_publicUrlUnsetDocsHint()}
							href={docsUrl('/docs/reference/server-configuration/')}
							linkText={settings_serverSetup_configLinkText()}
						/>
					</InlineWarning>
				{/if}

				{#if invite}
					<InlineWarning
						title={users_sensitiveLink()}
						body={users_sensitiveLinkWarning({ permissions: permissionsValue })}
					/>
				{/if}

				<InfoCard title={common_access()}>
					<form.Field name="permissions">
						{#snippet children(field)}
							<PermissionSelect
								{field}
								label={users_permissionsLevel()}
								helpText={users_permissionsLevelHelp()}
								disabled={!!invite}
								permissionFilter={(role) => roles.includes(role)}
							/>
						{/snippet}
					</form.Field>

					{#if hasSites}
						<SiteAccessSelect
							{selectedSiteIds}
							onChange={handleSiteChange}
							permissionLevel={permissionsValue}
							helpText={users_siteAccessHelp()}
						/>
					{/if}

					<RoleAccessSummary role={permissionsValue} />

					{#if enableEmail}
						<form.Field name="email" validators={{ onBlur: ({ value }) => email(value) }}>
							{#snippet children(field)}
								<TextInput
									label={common_email()}
									id="email"
									placeholder={users_emailPlaceholder()}
									helpText={users_emailHelp()}
									{field}
								/>
							{/snippet}
						</form.Field>
					{/if}

					<!-- Generate Invite Button (shown when no invite exists) -->
					{#if !invite}
						<EmailVerificationNotice body={users_verifyEmailToInvite()} />
						<button
							onclick={handleGenerateInvite}
							type="button"
							disabled={generatingInvite || !emailValid || urlUnset}
							class="btn-primary w-full"
						>
							<CtaIcon class="mr-2 h-4 w-4" />
							{generatingInvite ? ctaLoadingText : ctaText}
						</button>
					{/if}
				</InfoCard>

				{#if invite}
					<InfoCard title={users_inviteLink()}>
						<div class="rounded-md border border-(--color-border) p-3">
							<code class="block text-sm break-all text-primary">{formatInviteUrl(invite)}</code>
						</div>

						{#if isSecureContext}
							<button
								onclick={handleCopy}
								type="button"
								class="btn-primary w-full"
								disabled={copied}
							>
								{#if copied}
									<Check class="mr-2 h-4 w-4" />
									{common_copied()}
								{:else}
									<Copy class="mr-2 h-4 w-4" />
									{common_copyLink()}
								{/if}
							</button>
						{/if}

						<div class="flex items-center gap-2">
							<Calendar class="h-4 w-4 shrink-0 text-secondary" />
							<p class="text-sm text-secondary">
								{users_expires({ timestamp: formatTimestamp(invite.expires_at) })}
							</p>
						</div>
					</InfoCard>
				{/if}
			</div>
		</div>
	</div>
</GenericModal>
