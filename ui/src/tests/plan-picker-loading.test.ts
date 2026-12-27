import { describe, expect, it } from 'vitest';
import type { Component, ComponentProps } from 'svelte';
import { render } from 'svelte/server';
import { QueryClient, QueryClientProvider } from '@tanstack/svelte-query';
import BillingPlanForm from '#lib/features/billing/BillingPlanForm.svelte';
import { purchasablePlans } from '#lib/features/billing/fixture-plans.ts';
import { planPickerHelpers } from '#lib/features/billing/plan-features.ts';

type Server = Parameters<typeof BillingPlanForm>[0];
type FormProps = ComponentProps<typeof BillingPlanForm>;

/** The form reads queries, so it renders inside a provider, as in the app. */
const FormWithQueries = ((server: Server, props: FormProps) =>
	QueryClientProvider(server, {
		client: new QueryClient(),
		children: ((inner: Server) => BillingPlanForm(inner, props)) as never
	})) as unknown as Component<FormProps>;

/** For each button that picks a plan, whether it is disabled. */
function planButtonsDisabled(isOrgLoaded: boolean): boolean[] {
	const { body } = render(FormWithQueries, {
		props: {
			plans: purchasablePlans,
			...planPickerHelpers,
			showHosting: true,
			initialHosting: 'self_hosted',
			isOrgLoaded,
			onPlanSelect: () => {}
		}
	});
	const buttons = body.match(/<button[^>]*class="btn-primary w-full text-sm[^>]*>/g) ?? [];
	return buttons.map((tag) => /\sdisabled(=""|\s|>)/.test(tag));
}

describe('the plan picker', () => {
	// What a pick bills depends on the org: a self-hosted plan can start a trial.
	it('lets no plan be picked until the org has loaded', () => {
		const waiting = planButtonsDisabled(false);
		expect(waiting.length).toBeGreaterThan(0);
		expect(waiting).not.toContain(false);
		expect(planButtonsDisabled(true)).not.toContain(true);
	});
});
