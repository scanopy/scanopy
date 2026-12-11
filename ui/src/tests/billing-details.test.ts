import { describe, expect, it } from 'vitest';
import type { StripeAddressElement, StripeTaxIdElement } from '@stripe/stripe-js';
import {
	readBillingDetails,
	type BillingDetailsElements
} from '#lib/features/billing/billing-details.ts';
import { billing_taxIdRequired } from '#lib/paraglide/messages.js';

const address = {
	complete: true,
	value: {
		name: 'Acme',
		address: {
			line1: '1 Rue de Rivoli',
			line2: null,
			city: 'Paris',
			state: '',
			postal_code: '75001',
			country: 'FR'
		}
	}
};

function elements(taxId: {
	visible: boolean;
	empty: boolean;
	complete: boolean;
	value?: { taxId: string; externalTaxIdType: string };
}): BillingDetailsElements {
	return {
		address: { getValue: async () => address } as unknown as StripeAddressElement,
		taxId: {
			getValue: async () => ({ value: { taxId: '', externalTaxIdType: '' }, ...taxId })
		} as unknown as StripeTaxIdElement
	};
}

describe('readBillingDetails', () => {
	it('requires a tax ID the field shows, even when Stripe reports the empty field complete', async () => {
		const read = await readBillingDetails(elements({ visible: true, empty: true, complete: true }));
		expect(read).toEqual({ error: billing_taxIdRequired() });
	});

	it('sends the tax ID when the field shows one', async () => {
		const read = await readBillingDetails(
			elements({
				visible: true,
				empty: false,
				complete: true,
				value: { taxId: 'FR32123456789', externalTaxIdType: 'eu_vat' }
			})
		);
		expect('details' in read && read.details.tax_id).toEqual({
			tax_id_type: 'eu_vat',
			value: 'FR32123456789'
		});
	});

	it('leaves the tax ID out where Stripe hides the field', async () => {
		const read = await readBillingDetails(
			elements({ visible: false, empty: true, complete: true })
		);
		expect('details' in read && read.details.tax_id).toBeNull();
	});
});
