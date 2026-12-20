<script lang="ts">
	import type { Snippet } from 'svelte';
	import { minimumOsLines, osLabel, type DaemonOS } from '../utils';
	import type { components } from '#lib/api/schema';
	import OsIcon from './OsIcon.svelte';
	import SegmentedControl from '#lib/shared/components/forms/SegmentedControl.svelte';
	import OptionDocsPopover from './OptionDocsPopover.svelte';
	import {
		common_binary,
		common_docker,
		common_exe,
		common_msi,
		daemons_docsMacvlan,
		daemons_docsMacvlanLinkText,
		common_operatingSystem,
		settings_serverSetup_methodLabel
	} from '#lib/paraglide/messages.js';

	type LinuxMethod = 'binary' | 'docker';
	type WindowsMethod = 'exe' | 'msi';

	interface Props {
		selectedOS: DaemonOS;
		onOsSelect: (os: DaemonOS) => void;
		linuxMethod?: LinuxMethod;
		onLinuxMethodChange?: (method: LinuxMethod) => void;
		windowsMethod?: WindowsMethod;
		onWindowsMethodChange?: (method: WindowsMethod) => void;
		afterLabel?: Snippet;
		afterButtons?: Snippet;
		/** More install choices, rendered in the row beside the install-method toggle. */
		controls?: Snippet;
		children?: Snippet;
		/** Show the OS buttons. The create-daemon flow picks the OS in its first step and shows only
		 *  the install-method toggles at install time. */
		showOs?: boolean;
		/** Show the Linux and Windows install-method toggles. */
		showMethods?: boolean;
		/** Grey out the OS buttons, e.g. once credentials were created for the chosen OS. */
		osDisabled?: boolean;
		/** The OSes offered, in order. The server setup offers only those the server runs on. */
		osOptions?: DaemonOS[];
		/** Show, in each OS button, the oldest release of that OS this install runs on. */
		minimumOsTarget?: components['schemas']['InstallTarget'];
	}

	let {
		selectedOS,
		onOsSelect,
		linuxMethod = 'binary',
		onLinuxMethodChange,
		windowsMethod = 'exe',
		onWindowsMethodChange,
		afterLabel,
		afterButtons,
		controls,
		children,
		showOs = true,
		showMethods = true,
		osDisabled = false,
		osOptions: osOrder = ['linux', 'macos', 'windows', 'freebsd'],
		minimumOsTarget
	}: Props = $props();

	let osOptions = $derived(
		osOrder.map((id) => ({
			id,
			label: osLabel(id),
			minimum: minimumOsTarget ? minimumOsLines(id, minimumOsTarget) : []
		}))
	);

	let linuxMethodOptions = $derived([
		{ value: 'binary', label: common_binary() },
		{ value: 'docker', label: common_docker(), popover: dockerPopover }
	]);

	let windowsMethodOptions = $derived([
		{ value: 'exe', label: common_exe() },
		{ value: 'msi', label: common_msi() }
	]);

	let linuxMethodShown = $derived(showMethods && selectedOS === 'linux');
	let windowsMethodShown = $derived(
		showMethods && selectedOS === 'windows' && onWindowsMethodChange !== undefined
	);
</script>

{#if showOs}
	<!-- OS Selector: Desktop layout -->
	<div role="group" aria-label={common_operatingSystem()} class="hidden sm:block">
		<div class="flex items-baseline justify-between">
			<span class="text-sm font-medium text-secondary">{common_operatingSystem()}</span>
			{@render afterLabel?.()}
		</div>
		<div class="mt-2 flex items-center justify-between gap-2">
			<!-- Floor cards sit in a 2x2 grid until the row fits them all, so none wraps alone. -->
			<div
				class="gap-2 {minimumOsTarget
					? 'grid grid-cols-2 lg:flex lg:items-stretch'
					: 'flex flex-wrap items-center'}"
			>
				{#each osOptions as option (option.id)}
					<!-- With floors, each button is a card: the OS, then the oldest release it runs on. -->
					<button
						type="button"
						class="btn-secondary {option.minimum.length
							? 'min-w-44 flex-col items-start justify-start gap-1 text-left'
							: 'flex items-center gap-1.5'} {selectedOS === option.id
							? 'ring-primary ring-2'
							: ''}"
						aria-pressed={selectedOS === option.id}
						disabled={osDisabled}
						onclick={() => onOsSelect(option.id)}
					>
						<span class="flex items-center gap-1.5">
							<OsIcon os={option.id} class="h-4 w-4 shrink-0" />
							{option.label}
						</span>
						{#if option.minimum.length}
							<span class="text-xs font-normal text-tertiary">
								{#each option.minimum as line (line)}
									<span class="block whitespace-nowrap">{line}</span>
								{/each}
							</span>
						{/if}
					</button>
				{/each}
			</div>
			{@render afterButtons?.()}
		</div>
	</div>

	<!-- OS Selector: Mobile layout -->
	<div role="group" aria-label={common_operatingSystem()} class="sm:hidden">
		<span class="mb-1 block text-sm font-medium text-secondary">{common_operatingSystem()}</span>
		<div class="flex items-stretch gap-2">
			<select
				class="input-field flex-1"
				value={selectedOS}
				disabled={osDisabled}
				onchange={(e) => onOsSelect(e.currentTarget.value as DaemonOS)}
			>
				{#each osOptions as option (option.id)}
					<option value={option.id}
						>{option.minimum.length
							? `${option.label} (${option.minimum.join('; ')})`
							: option.label}</option
					>
				{/each}
			</select>
			{@render afterButtons?.()}
		</div>
		{#if afterLabel}
			<div class="mt-1">
				{@render afterLabel()}
			</div>
		{/if}
	</div>
{:else if afterLabel || afterButtons}
	<!-- OS chosen elsewhere: keep the caller's hint and buttons on their own row. -->
	<div class="flex items-center justify-between gap-2">
		<div>
			{@render afterLabel?.()}
		</div>
		{@render afterButtons?.()}
	</div>
{/if}

{#snippet dockerPopover()}
	<OptionDocsPopover
		text={daemons_docsMacvlan()}
		href="https://scanopy.net/docs/guides/networking/macvlan-setup/"
		linkText={daemons_docsMacvlanLinkText()}
	/>
{/snippet}

<!-- Install choices in one row, each under its own header. The Windows exe/msi toggle shows only
     when the caller wires it up, since not every caller has distinct content for each method. -->
{#if linuxMethodShown || windowsMethodShown || controls}
	<div class="flex flex-wrap gap-6">
		{#if linuxMethodShown || windowsMethodShown}
			<div class="space-y-2">
				<p class="text-sm font-medium text-primary">{settings_serverSetup_methodLabel()}</p>
				{#if linuxMethodShown}
					<SegmentedControl
						options={linuxMethodOptions}
						selected={linuxMethod}
						onchange={(value) => onLinuxMethodChange?.(value as LinuxMethod)}
						size="md"
					/>
				{:else}
					<SegmentedControl
						options={windowsMethodOptions}
						selected={windowsMethod}
						onchange={(value) => onWindowsMethodChange?.(value as WindowsMethod)}
						size="md"
					/>
				{/if}
			</div>
		{/if}
		{@render controls?.()}
	</div>
{/if}

{@render children?.()}
