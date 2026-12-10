<script lang="ts">
	import { Bug, Mail } from '@lucide/svelte';
	import GenericModal from './GenericModal.svelte';
	import CodeContainer from '#lib/shared/components/data/CodeContainer.svelte';
	import { useDaemonsQuery } from '#lib/features/daemons/queries.ts';
	import {
		bugReportLogCommand,
		copyLogCommand,
		type DaemonOS
	} from '#lib/features/daemons/utils.ts';
	import type { ServerInstallMethod, ServerOs } from '#lib/features/billing/queries.ts';
	import { useDiscoveriesByIds } from '#lib/features/discovery/queries.ts';
	import type { DiscoveryUpdatePayload } from '#lib/features/discovery/types/api.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import { BUG_REPORT_URL, BUG_REPORT_EMAIL } from '#lib/features/support/support.ts';
	import { VERSION } from '#lib/version.ts';
	import { billingPlans } from '#lib/shared/stores/metadata.ts';
	import {
		common_unknown,
		support_reportBug,
		support_reportBugCopyDaemonHint,
		support_reportBugCopyRunHint,
		support_reportBugEmail,
		support_reportBugEmailBody,
		support_reportBugEmailSubject,
		support_reportBugLogCopied,
		support_reportBugLogSaved,
		support_reportBugLogStep,
		support_reportBugOpenGithub,
		support_reportBugOpenStep,
		support_reportBugPasteHint,
		support_reportBugServerCopyHint,
		support_reportBugServerEmailBody,
		support_reportBugServerEmailSubject,
		support_reportBugServerLogStep
	} from '#lib/paraglide/messages.js';

	let {
		daemonId,
		runId = null,
		payload = null,
		log: logSource = null,
		server = null,
		isOpen = false,
		onClose
	}: {
		/** The daemon whose log the report attaches. */
		daemonId: string | null | undefined;
		/** The run to report, by id, for a link that carries only the id. */
		runId?: string | null;
		/** The run to report, for a view that already holds it. Read in place of `runId`. */
		payload?: DiscoveryUpdatePayload | null;
		/**
		 * The command that prints the log, for a caller that knows more than the daemons list: the
		 * install checklist knows Docker and a custom log path before the daemon connects. Read in
		 * place of the daemon and run.
		 */
		log?: { os: DaemonOS; print: string } | null;
		/** A report about a self-hosted server rather than a daemon: its email names the server. */
		server?: { os: ServerOs; method: ServerInstallMethod } | null;
		isOpen?: boolean;
		onClose: () => void;
	} = $props();

	const daemonsQuery = useDaemonsQuery();
	const organizationQuery = useOrganizationQuery();
	let daemon = $derived((daemonsQuery.data ?? []).find((d) => d.id === daemonId) ?? null);

	const runsQuery = useDiscoveriesByIds(() => (isOpen && !payload && runId ? [runId] : []));
	let run = $derived.by(() => {
		if (payload) return payload;
		const found = (runsQuery.data ?? []).find((d) => d.id === runId);
		return found?.run_type.type === 'Historical' ? found.run_type.results : null;
	});

	const logMessages = {
		copied: support_reportBugLogCopied(),
		saved: (path: string) => support_reportBugLogSaved({ path })
	};
	let log = $derived(
		logSource
			? { command: copyLogCommand(logSource.os, logSource.print, logMessages), runScoped: false }
			: bugReportLogCommand(daemon, run, logMessages)
	);

	// Plans with email support can send the report to us directly instead of opening a public issue.
	let emailSupport = $derived.by(() => {
		const planType = organizationQuery.data?.plan?.type;
		return planType ? billingPlans.getMetadata(planType).features.email_support : false;
	});

	let mailto = $derived.by(() => {
		if (server) {
			const subject = support_reportBugServerEmailSubject();
			const body = support_reportBugServerEmailBody({ os: server.os, method: server.method });
			return `mailto:${BUG_REPORT_EMAIL}?subject=${encodeURIComponent(subject)}&body=${encodeURIComponent(body)}`;
		}
		const daemonName = daemon?.name ?? common_unknown();
		const subject = support_reportBugEmailSubject({ daemon: daemonName });
		const body = support_reportBugEmailBody({
			serverVersion: VERSION,
			daemon: daemonName,
			daemonVersion: run?.daemon_version ?? daemon?.version ?? common_unknown(),
			run: run?.session_id ?? common_unknown()
		});
		return `mailto:${BUG_REPORT_EMAIL}?subject=${encodeURIComponent(subject)}&body=${encodeURIComponent(body)}`;
	});
</script>

<GenericModal title={support_reportBug()} {isOpen} {onClose} size="lg">
	<div class="space-y-6 p-6">
		<section class="space-y-2">
			<h3 class="text-sm font-medium text-primary">
				1. {server ? support_reportBugServerLogStep() : support_reportBugLogStep()}
			</h3>
			<p class="text-xs text-tertiary">
				{server
					? support_reportBugServerCopyHint()
					: log.runScoped
						? support_reportBugCopyRunHint()
						: support_reportBugCopyDaemonHint()}
			</p>
			<CodeContainer code={log.command} language="bash" expandable={false} />
		</section>

		<section class="space-y-2">
			<h3 class="text-sm font-medium text-primary">2. {support_reportBugOpenStep()}</h3>
			<p class="text-xs text-tertiary">{support_reportBugPasteHint()}</p>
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
