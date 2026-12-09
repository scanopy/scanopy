<script lang="ts" generics="T extends string">
	import FormField from './FormField.svelte';
	import type { AnyFieldApi } from '@tanstack/svelte-form';

	interface RadioOption {
		value: T;
		label: string;
		helpText?: string;
		/** This option can't be chosen. Its `helpText` says why. */
		disabled?: boolean;
	}

	interface Props {
		label: string;
		field: AnyFieldApi;
		id: string;
		options: RadioOption[];
		required?: boolean;
		disabled?: boolean;
		/** The selected value, when the caller keeps it in its own `$state`. TanStack's
		 *  `field.state.value` is not tracked by Svelte 5, so a value set programmatically
		 *  would not re-render; passing it here makes the caller's state drive `checked`. */
		value?: T;
		/** Called with the chosen value, after the form field is updated. */
		onChange?: (value: T) => void;
		/** `card` frames each option (a standalone choice); `inline` is plain radios in a row, for a
		 *  choice that sits inside another card. */
		variant?: 'card' | 'inline';
	}

	let {
		label,
		field,
		id,
		options,
		required = false,
		disabled = false,
		value,
		onChange,
		variant = 'card'
	}: Props = $props();

	let selected = $derived(value !== undefined ? value : field.state.value);
</script>

<div class:disabled>
	<FormField {label} {field} {id} {required}>
		<div
			class={variant === 'card'
				? 'flex flex-col gap-3 sm:flex-row sm:gap-4'
				: 'flex flex-wrap gap-x-6 gap-y-2'}
		>
			{#each options as option (option.value)}
				<!-- An option that can't be chosen dims as a whole, as a locked feature card does, with
				     its help text still saying why. The group's own disabled state dims everything. -->
				<label
					class="{variant === 'card'
						? 'card-static card flex flex-1 flex-col gap-2 p-3'
						: 'flex flex-col gap-1'} {option.disabled && !disabled
						? 'cursor-not-allowed opacity-60'
						: 'cursor-pointer'}"
				>
					<div class="flex items-center gap-2">
						<input
							type="radio"
							name={id}
							value={option.value}
							checked={selected === option.value}
							disabled={disabled || option.disabled}
							onchange={() => {
								field.handleChange(option.value);
								onChange?.(option.value);
							}}
							class="checkbox-card h-4 w-4 disabled:cursor-not-allowed {option.disabled && !disabled
								? ''
								: 'disabled:opacity-50'}"
						/>
						<span class="text-sm text-primary">{option.label}</span>
					</div>
					{#if option.helpText}
						<p class="text-xs text-tertiary">{option.helpText}</p>
					{/if}
				</label>
			{/each}
		</div>
	</FormField>
</div>

<style>
	.disabled {
		opacity: 0.5;
		cursor: not-allowed;
	}

	.disabled :global(label) {
		cursor: not-allowed;
	}
</style>
