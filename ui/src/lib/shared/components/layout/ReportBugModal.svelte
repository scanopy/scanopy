<script lang="ts">
	import { Bug } from '@lucide/svelte';
	import GenericModal from './GenericModal.svelte';
	import CodeContainer from '#lib/shared/components/data/CodeContainer.svelte';
	import { useDaemonsQuery } from '#lib/features/daemons/queries.ts';
	import { bugReportLogCommand } from '#lib/features/daemons/utils.ts';
	import { useDiscoveriesByIds } from '#lib/features/discovery/queries.ts';
	import type { DiscoveryUpdatePayload } from '#lib/features/discovery/types/api.ts';
	import { BUG_REPORT_URL } from '#lib/features/support/support.ts';
	import {
		discovery_daemonLogsHint,
		support_reportBug,
		support_reportBugAttach,
		support_reportBugDaemonLogHint,
		support_reportBugLogStep,
		support_reportBugOpenGithub,
		support_reportBugOpenStep
	} from '#lib/paraglide/messages.js';

	let {
		daemonId,
		runId = null,
		payload = null,
		isOpen = false,
		onClose
	}: {
		/** The daemon whose log the report attaches. */
		daemonId: string | null | undefined;
		/** The run to report, by id, for a link that carries only the id. */
		runId?: string | null;
		/** The run to report, for a view that already holds it. Read in place of `runId`. */
		payload?: DiscoveryUpdatePayload | null;
		isOpen?: boolean;
		onClose: () => void;
	} = $props();

	const daemonsQuery = useDaemonsQuery();
	let daemon = $derived((daemonsQuery.data ?? []).find((d) => d.id === daemonId) ?? null);

	const runsQuery = useDiscoveriesByIds(() => (isOpen && !payload && runId ? [runId] : []));
	let run = $derived.by(() => {
		if (payload) return payload;
		const found = (runsQuery.data ?? []).find((d) => d.id === runId);
		return found?.run_type.type === 'Historical' ? found.run_type.results : null;
	});

	let log = $derived(bugReportLogCommand(daemon, run));
</script>

<GenericModal title={support_reportBug()} {isOpen} {onClose} size="lg">
	<div class="space-y-6 p-6">
		<section class="space-y-2">
			<h3 class="text-sm font-medium text-primary">1. {support_reportBugLogStep()}</h3>
			<p class="text-xs text-tertiary">
				{log.runScoped ? discovery_daemonLogsHint() : support_reportBugDaemonLogHint()}
				{support_reportBugAttach()}
			</p>
			<CodeContainer code={log.command} language="bash" expandable={false} />
		</section>

		<section class="space-y-2">
			<h3 class="text-sm font-medium text-primary">2. {support_reportBugOpenStep()}</h3>
			<a
				href={BUG_REPORT_URL}
				target="_blank"
				rel="noopener noreferrer"
				class="btn-primary inline-flex items-center gap-2"
			>
				<Bug class="h-4 w-4" />
				{support_reportBugOpenGithub()}
			</a>
		</section>
	</div>
</GenericModal>
