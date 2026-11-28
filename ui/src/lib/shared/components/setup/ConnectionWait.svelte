<script lang="ts">
	import type { Snippet } from 'svelte';
	import AnimatedProgressBar from '#lib/shared/components/data/AnimatedProgressBar.svelte';
	import ProgressTrack from '#lib/shared/components/data/ProgressTrack.svelte';
	import { CONNECTION_WAIT_MS, type ConnectionStatus } from './connection-status';

	/**
	 * The waiting, connected and trouble views of an install flow. While `waiting` and
	 * `progressing`, a bar fills over `durationMs` and then calls `onTimeout`. The caller owns the
	 * status: it moves to `waiting` when the user ran the command, to `connected` on arrival, and
	 * to `trouble` from `onTimeout`.
	 */
	interface Props {
		status: ConnectionStatus;
		/** Whether the bar runs. A caller that checks something first holds it until that passes. */
		progressing?: boolean;
		durationMs?: number;
		onTimeout?: () => void;
		/** Under the bar while waiting, or in its place when `progressing` is false. */
		waiting: Snippet;
		connected: Snippet;
		trouble: Snippet;
	}

	let {
		status,
		progressing = true,
		durationMs = CONNECTION_WAIT_MS,
		onTimeout,
		waiting,
		connected,
		trouble
	}: Props = $props();

	let progress = $state(0);
	$effect(() => {
		if (status !== 'waiting' || !progressing) return;
		const startedAt = Date.now();
		progress = 0;
		const interval = setInterval(() => {
			progress = Math.min(100, ((Date.now() - startedAt) / durationMs) * 100);
			if (progress >= 100) {
				clearInterval(interval);
				onTimeout?.();
			}
		}, 500);
		return () => clearInterval(interval);
	});
</script>

{#if status === 'waiting'}
	<div class="flex flex-col items-center gap-4 py-8 text-center">
		{#if progressing}
			<div class="flex w-full max-w-xs items-center gap-2">
				<ProgressTrack class="flex-1">
					<AnimatedProgressBar {progress} />
				</ProgressTrack>
				<span class="text-xs text-secondary tabular-nums">{Math.round(progress)}%</span>
			</div>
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
