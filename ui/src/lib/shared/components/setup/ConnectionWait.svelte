<script lang="ts">
	import type { Snippet } from 'svelte';
	import { Loader2 } from '@lucide/svelte';
	import type { components } from '#lib/api/schema';
	import { CONNECTION_WAIT_MS, troubleAt, type ConnectionStatus } from './connection-status';

	type InstallReport = components['schemas']['InstallReport'];

	/**
	 * The waiting, connected and trouble views of an install flow. While `waiting` and
	 * `progressing`, it calls `onTimeout` when the install's reports say to stop waiting: at once on
	 * a failed stage, after a stage stalls, or after `durationMs` with no report at all. The caller
	 * owns the status: it moves to `waiting` when the user ran the command, to `connected` on
	 * arrival, and to `trouble` from `onTimeout`. Progress is the caller's install stages, so the
	 * view shows a spinner only while no report has arrived.
	 */
	interface Props {
		status: ConnectionStatus;
		/** Whether the wait runs. A caller that checks something first holds it until that passes. */
		progressing?: boolean;
		durationMs?: number;
		/** The install's latest report, which decides when the wait ends. */
		report?: InstallReport | null;
		onTimeout?: () => void;
		waiting: Snippet;
		connected: Snippet;
		trouble: Snippet;
	}

	let {
		status,
		progressing = true,
		durationMs = CONNECTION_WAIT_MS,
		report = null,
		onTimeout,
		waiting,
		connected,
		trouble
	}: Props = $props();

	let startedAt = $state(0);
	// The wait counts from when it starts running, so a flow that holds it first gets the full time.
	$effect(() => {
		if (status === 'waiting' && progressing) startedAt = Date.now();
	});
	$effect(() => {
		if (status !== 'waiting' || !progressing || startedAt === 0) return;
		const delay = Math.max(0, troubleAt(report, startedAt, durationMs) - Date.now());
		const timer = setTimeout(() => onTimeout?.(), delay);
		return () => clearTimeout(timer);
	});
</script>

{#if status === 'waiting'}
	<div class="flex flex-col items-center gap-4 py-8 text-center">
		{#if !report}
			<Loader2 class="h-6 w-6 animate-spin text-secondary" />
		{/if}
		{@render waiting()}
	</div>
{:else if status === 'connected'}
	<div class="flex flex-col items-center gap-4 py-8 text-center">
		{@render connected()}
	</div>
{:else if status === 'trouble'}
	<div class="flex flex-col gap-4 py-4">
		{@render trouble()}
	</div>
{/if}
