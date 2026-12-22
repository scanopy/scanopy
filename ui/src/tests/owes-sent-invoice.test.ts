import { describe, expect, it } from 'vitest';
import { owesSentInvoice } from '#lib/features/billing/queries.ts';

const invoice = (due_date: string | null) => ({
	open_invoice: {
		number: 'A-0002',
		amount_due_cents: 400000,
		currency: 'usd',
		due_date,
		hosted_invoice_url: 'https://invoice.stripe.com/i/test'
	}
});

// The past-due Billing tab offers Pay invoice when this holds, and Update Payment Method otherwise.
describe('owesSentInvoice', () => {
	it('sends a declined card to a new card, though its charge has an open invoice', () => {
		expect(owesSentInvoice(false, invoice(null))).toBe(false);
	});

	it('sends an org that moved to a card to the invoice it was sent before', () => {
		expect(owesSentInvoice(false, invoice('2027-01-21T14:34:34Z'))).toBe(true);
	});

	it('holds for an invoiced org before its invoice has loaded', () => {
		expect(owesSentInvoice(true, null)).toBe(true);
	});
});
