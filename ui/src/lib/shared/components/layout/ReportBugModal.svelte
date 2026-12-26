<script lang="ts">
	import { Bug, Mail } from '@lucide/svelte';
	import GenericModal from './GenericModal.svelte';
	import CodeContainer from '#lib/shared/components/data/CodeContainer.svelte';
	import { useDaemonsQuery } from '#lib/features/daemons/queries.ts';
	import { useDiscoveriesByIds } from '#lib/features/discovery/queries.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import { BUG_REPORT_URL, BUG_REPORT_EMAIL } from '#lib/features/support/support.ts';
	import { billingPlans } from '#lib/shared/stores/metadata.ts';
	import { bugReportDetails, type BugReportContext } from './bug-report-context.ts';
	import {
		support_reportBug,
		support_reportBugDiagnoseEitherHint,
		support_reportBugDiagnoseHint,
		support_reportBugDiagnoseStep,
		support_reportBugEmail,
		support_reportBugLogCopied,
		support_reportBugLogSaved,
		support_reportBugOpenGithub,
		support_reportBugOpenStep
	} from '#lib/paraglide/messages.js';

	let {
		context,
		isOpen = false,
		onClose
	}: {
		/** What the report attaches: a daemon's or the server's log, or an error the page hit. */
		context: BugReportContext;
		isOpen?: boolean;
		onClose: () => void;
	} = $props();

	let daemonContext = $derived(context.type === 'Daemon' ? context : null);
	const daemonsQuery = useDaemonsQuery({ enabled: () => daemonContext != null });
	const organizationQuery = useOrganizationQuery();
	let daemon = $derived(
		(daemonsQuery.data ?? []).find((d) => d.id === daemonContext?.daemonId) ?? null
	);

	const runsQuery = useDiscoveriesByIds(() =>
		isOpen && daemonContext && !daemonContext.payload && daemonContext.runId
			? [daemonContext.runId]
			: []
	);
	let run = $derived.by(() => {
		if (daemonContext?.payload) return daemonContext.payload;
		const found = (runsQuery.data ?? []).find((d) => d.id === daemonContext?.runId);
		return found?.run_type.type === 'Historical' ? found.run_type.results : null;
	});

	const logMessages = {
		copied: support_reportBugLogCopied(),
		saved: (path: string) => support_reportBugLogSaved({ path })
	};
	let details = $derived(bugReportDetails(context, { daemon, run }, logMessages));

	// Plans with email support can send the report to us directly instead of opening a public issue.
	let emailSupport = $derived.by(() => {
		const planType = organizationQuery.data?.plan?.type;
		return planType ? billingPlans.getMetadata(planType).features.email_support : false;
	});

	let mailto = $derived(
		`mailto:${BUG_REPORT_EMAIL}?subject=${encodeURIComponent(details.mailSubject)}&body=${encodeURIComponent(details.mailBody)}`
	);
</script>

<GenericModal title={support_reportBug()} {isOpen} {onClose} size="lg">
	<div class="space-y-6 p-6">
		<section class="space-y-2">
			<h3 class="text-sm font-medium text-primary">1. {details.stepTitle}</h3>
			<p class="text-xs text-tertiary">{details.hint}</p>
			<CodeContainer code={details.code} language={details.language} expandable={false} />
		</section>

		{#if details.attachCommands}
			<section class="space-y-2">
				<h3 class="text-sm font-medium text-primary">2. {support_reportBugDiagnoseStep()}</h3>
				<p class="text-xs text-tertiary">
					{details.attachCommands.commands.length > 1
						? support_reportBugDiagnoseEitherHint()
						: support_reportBugDiagnoseHint()}
				</p>
				{#each details.attachCommands.commands as command (command)}
					<CodeContainer
						code={command}
						language={details.attachCommands.shell === 'windows' ? 'powershell' : 'bash'}
						expandable={false}
					/>
				{/each}
			</section>
		{/if}

		<section class="space-y-2">
			<h3 class="text-sm font-medium text-primary">
				{details.attachCommands ? 3 : 2}. {support_reportBugOpenStep()}
			</h3>
			<p class="text-xs text-tertiary">{details.pasteHint}</p>
			<div class="flex flex-wrap gap-2">
				{#if emailSupport}
					<a href={mailto} class="btn-primary inline-flex items-center gap-2">
						<Mail class="h-4 w-4" />
						{support_reportBugEmail()}
					</a>
				{/if}
				<a
					href={BUG_REPORT_URL}
					target="_blank"
					rel="noopener noreferrer"
					class={`${emailSupport ? 'btn-secondary' : 'btn-primary'} inline-flex items-center gap-2`}
				>
					<Bug class="h-4 w-4" />
					{support_reportBugOpenGithub()}
				</a>
			</div>
		</section>
	</div>
</GenericModal>
