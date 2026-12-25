<!--
	One field a person can set, such as a device fact or a port's name: the value with its source, and a pencil that opens the field
	under the row. The same pattern as the host's name (`IdentitySection`): the discovered value
	stays in view, and what a person types is shown in its place, tagged as an override, as they
	type.

	Always rendered, empty or not, so a device no scan identified still offers somewhere to type
	what it is. What the save sends is decided in `device-labels.ts`.
-->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import { untrack } from 'svelte';
	import type { AnyFieldApi } from '@tanstack/svelte-form';
	import { Pencil } from '@lucide/svelte';
	import TextInput from '#lib/shared/components/forms/input/TextInput.svelte';
	import RichSelect from '#lib/shared/components/forms/selection/RichSelect.svelte';
	import Tag from '#lib/shared/components/data/Tag.svelte';
	import { max } from '#lib/shared/components/forms/validators.ts';
	import { attributeSourceTag } from '#lib/shared/utils/attribute-source.ts';
	import type { EntityDisplayComponent } from '#lib/shared/components/forms/selection/types.ts';
	import { hosts_deviceFacts_edit } from '#lib/paraglide/messages.js';

	interface SelectOptions {
		options: string[];
		// eslint-disable-next-line @typescript-eslint/no-explicit-any
		displayComponent: EntityDisplayComponent<string, any>;
		nameOf: (value: string) => string;
	}

	interface RowProps {
		label: string;
		/** Changes when the editor loads another entity, which closes the row and resets it. */
		resetKey: string | undefined;
		/** The stored value as the facts card draws it. `—` when there is none. */
		display: Snippet;
		/** The stored value's source tag. */
		source: Snippet;
	}

	/** The row edits a form field, and shows what a person typed in place of the stored value. */
	interface FieldProps {
		// eslint-disable-next-line @typescript-eslint/no-explicit-any
		form: { Field: any };
		/** The form field this row edits. */
		name: string;
		/** Free text, or one value picked from `select`. */
		type: 'text' | 'select';
		/** The values a `select` row picks from, how each is drawn, and its name. */
		select?: SelectOptions;
		/** The value the form opened with, which the shown value is compared against. */
		initial: string;
		value?: undefined;
		onChange?: undefined;
	}

	/** The parent holds the value, and `display` and `source` describe the current one. */
	interface ControlledProps {
		value: string;
		onChange: (value: string) => void;
		type: 'select';
		select: SelectOptions;
		form?: undefined;
		name?: undefined;
		initial?: undefined;
	}

	type Props = RowProps & (FieldProps | ControlledProps);

	let {
		form,
		name,
		label,
		type,
		select,
		initial = '',
		resetKey,
		value,
		onChange,
		display,
		source
	}: Props = $props();

	// TanStack field state is not tracked by `$derived`, so the shown value follows the input.
	let live = $state(untrack(() => initial));
	let editing = $state(false);

	// Reset only when the key's value changes. Tracking the key through a `$derived` also tracked
	// whatever the parent read to produce it, so a parent that restages its entity on every
	// keystroke (an interface edited in the host form) closed the row after one character.
	let lastKey = untrack(() => resetKey);
	$effect(() => {
		if (resetKey === lastKey) return;
		lastKey = resetKey;
		editing = false;
		live = untrack(() => initial);
	});

	let changed = $derived(value === undefined && live !== initial);
	let liveText = $derived(type === 'select' && select ? select.nameOf(live) : live.trim());
</script>

<div class="space-y-2">
	<div class="flex flex-wrap items-center gap-x-4 gap-y-1">
		<span class="w-40 shrink-0 text-sm text-secondary">{label}</span>
		<span class="min-w-0 flex-1 text-sm wrap-break-word text-primary">
			{#if changed}
				{#if liveText}{liveText}{:else}<span class="text-secondary">—</span>{/if}
			{:else}
				{@render display()}
			{/if}
		</span>
		<span class="shrink-0">
			{#if changed}
				<Tag {...attributeSourceTag('Manual')} />
			{:else}
				{@render source()}
			{/if}
		</span>
		<button
			type="button"
			class="shrink-0 rounded-sm p-1 text-secondary transition-colors hover:bg-white/10 hover:text-primary"
			aria-label={hosts_deviceFacts_edit({ field: label })}
			title={hosts_deviceFacts_edit({ field: label })}
			aria-expanded={editing}
			onclick={() => (editing = !editing)}
		>
			<Pencil class="h-4 w-4" />
		</button>
	</div>

	{#if editing && value !== undefined && select}
		<RichSelect
			selectedValue={value}
			options={select.options}
			showSearch
			displayComponent={select.displayComponent}
			onSelect={(picked) => onChange?.(picked)}
		/>
	{:else if editing && form && name}
		<div
			oninput={(event) => {
				if (event.target instanceof HTMLInputElement) live = event.target.value;
			}}
		>
			<form.Field
				{name}
				validators={type === 'text'
					? { onBlur: ({ value }: { value: string }) => max(200)(value) }
					: undefined}
			>
				{#snippet children(field: AnyFieldApi)}
					{#if type === 'select' && select}
						<RichSelect
							selectedValue={live}
							options={select.options}
							showSearch
							displayComponent={select.displayComponent}
							onSelect={(value) => {
								field.handleChange(value);
								live = value;
							}}
						/>
					{:else}
						<TextInput label="" ariaLabel={label} id={name} {field} />
					{/if}
				{/snippet}
			</form.Field>
		</div>
	{/if}
</div>
