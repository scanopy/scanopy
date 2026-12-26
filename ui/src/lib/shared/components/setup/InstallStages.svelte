<script lang="ts">
	import { CircleCheck, CircleX, Circle, Clock, Loader2 } from '@lucide/svelte';
	import type { components } from '#lib/api/schema';
	import DocsHint from '#lib/shared/components/feedback/DocsHint.svelte';
	import InlineDanger from '#lib/shared/components/feedback/InlineDanger.svelte';
	import { installFailures, installStages, networkProblems } from '#lib/shared/stores/metadata.ts';
	import {
		common_docs,
		installStages_failedAt,
		installStages_stalled,
		installStages_stalledHint,
		support_reportBug
	} from '#lib/paraglide/messages.js';
	import ReportBugModal from '#lib/shared/components/layout/ReportBugModal.svelte';
	import type { DaemonOS } from '#lib/features/daemons/utils.ts';
	import { installStalled } from './connection-status';
	import type { CliSource } from './setup-method';

	type InstallReport = components['schemas']['InstallReport'];
	type InstallTarget = components['schemas']['InstallTarget'];
	type InstallStage = components['schemas']['InstallStage'];

	/**
	 * The stages an install passes through, marked from its latest report: every stage before the
	 * reported one passed, the reported one passed or failed, and the next one is under way. A failed
	 * stage shows its coded cause and fix.
	 */
	interface Props {
		target: InstallTarget;
		report: InstallReport | null | undefined;
		/** The host's OS, where it's known, for the commands a bug report shows. */
		os?: DaemonOS | null;
		/** Where the install got the CLI from, where it's known, for the same commands. */
		cli?: CliSource | null;
		/** The first stage shown: a download runs no host checks, so it starts at its first step. */
		from?: InstallStage;
		/** The last stage shown: a download lists the stages up to its own. */
		through?: InstallStage;
	}

	let { target, report, os = null, cli = null, from, through }: Props = $props();

	let stages = $derived.by(() => {
		const all = installStages.getItems().filter((stage) => stage.metadata.targets.includes(target));
		const first = from
			? Math.max(
					all.findIndex((stage) => stage.id === from),
					0
				)
			: 0;
		const last = through ? all.findIndex((stage) => stage.id === through) : -1;
		return all.slice(first, last === -1 ? all.length : last + 1);
	});
	let reportedIndex = $derived(
		report ? stages.findIndex((stage) => stage.id === report.stage) : -1
	);
	let failure = $derived(report?.outcome.type === 'failed' ? report.outcome.failure : null);
	// A network failure names its problem, whose fix is more specific than the failure's own.
	let problem = $derived(failure && 'problem' in failure ? failure.problem : null);
	// The stage under way gets no report for its stall time: the install stopped reporting (its
	// terminal closed, or it hangs), so the stage shows as stalled rather than running.
	let now = $state(Date.now());
	$effect(() => {
		const timer = setInterval(() => (now = Date.now()), 10_000);
		return () => clearInterval(timer);
	});
	let stalled = $derived(installStalled(report, now));
	let reportingBug = $state(false);

	type StageState = 'passed' | 'failed' | 'running' | 'stalled' | 'pending';
	function stateOf(index: number): StageState {
		if (index < reportedIndex) return 'passed';
		if (index === reportedIndex && report?.outcome.type === 'running')
			return stalled ? 'stalled' : 'running';
		if (index === reportedIndex) return failure ? 'failed' : 'passed';
		if (report?.outcome.type === 'running') return 'pending';
		if (index === reportedIndex + 1 && !failure) return stalled ? 'stalled' : 'running';
		return 'pending';
	}
</script>

<ol class="space-y-2">
	{#each stages as stage, index (stage.id)}
		{@const state = stateOf(index)}
		<li class="flex items-center gap-2 text-sm">
			{#if state === 'passed'}
				<CircleCheck class="h-4 w-4 shrink-0 text-success" />
			{:else if state === 'failed'}
				<CircleX class="h-4 w-4 shrink-0 text-danger" />
			{:else if state === 'running'}
				<Loader2 class="h-4 w-4 shrink-0 animate-spin text-secondary" />
			{:else if state === 'stalled'}
				<Clock class="h-4 w-4 shrink-0 text-warning" />
			{:else}
				<Circle class="h-4 w-4 shrink-0 text-tertiary" />
			{/if}
			<span class={state === 'pending' ? 'text-tertiary' : 'text-primary'}>
				{installStages.getName(stage.id)}
			</span>
			{#if state === 'stalled'}
				<span class="text-xs text-warning">{installStages_stalled()}</span>
			{/if}
		</li>
	{/each}
</ol>

{#if failure}
	<div class="mt-4">
		<InlineDanger
			title={installStages_failedAt({ failure: installFailures.getName(failure.type) })}
			body={problem
				? `${networkProblems.getName(problem)}. ${networkProblems.getDescription(problem)}`
				: installFailures.getDescription(failure.type)}
		>
			{#if installFailures.getMetadata(failure.type).docs_urls[target]}
				<DocsHint
					text="%link%"
					href={installFailures.getMetadata(failure.type).docs_urls[target] ?? ''}
					linkText={common_docs()}
				/>
			{/if}
			{#if installFailures.getMetadata(failure.type).bug && report}
				<button type="button" class="btn-secondary mt-2" onclick={() => (reportingBug = true)}>
					{support_reportBug()}
				</button>
			{/if}
		</InlineDanger>
	</div>
{/if}

{#if stalled}
	<p class="mt-3 text-sm text-secondary">{installStages_stalledHint()}</p>
{/if}

{#if report}
	<ReportBugModal
		context={{ type: 'Install', target, report, os, cli }}
		isOpen={reportingBug}
		onClose={() => (reportingBug = false)}
	/>
{/if}
