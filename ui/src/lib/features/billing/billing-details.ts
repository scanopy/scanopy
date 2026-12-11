import type { StripeAddressElement, StripeElements, StripeTaxIdElement } from '@stripe/stripe-js';
import type { components } from '#lib/api/schema';
import {
	billing_invoice_addressIncomplete,
	billing_taxIdRequired
} from '#lib/paraglide/messages.js';

type CardBillingDetails = components['schemas']['CardBillingDetails'];

/** The Address and Tax ID Elements a payment form collects the payer's details with. */
export interface BillingDetailsElements {
	address: StripeAddressElement;
	taxId: StripeTaxIdElement;
}

/**
 * Create both elements in `elements`. Sharing the group with the Payment Element lets the
 * Payment Element skip the address fields it would otherwise ask for, and lets the Tax ID
 * Element read the country from the address: on `visibility: 'auto'` Stripe shows it only
 * for countries where it collects a tax ID.
 */
export function createBillingDetailsElements(
	elements: StripeElements,
	orgName: string | undefined
): BillingDetailsElements {
	return {
		address: elements.create('address', {
			mode: 'billing',
			display: { name: 'organization' },
			// The name given at signup is usually the paying entity; it stays editable.
			defaultValues: orgName ? { name: orgName } : undefined
		}),
		taxId: elements.create('taxId', {
			visibility: 'auto',
			fields: { businessName: 'never' },
			// Required wherever it shows: `visibility` already hides it where no tax ID applies.
			validation: { taxId: { required: 'always' } }
		})
	};
}

/**
 * The payer's details, or the message to show when they are incomplete. A tax ID is required
 * wherever Stripe shows the field for the billing country, and left out where it doesn't.
 */
export async function readBillingDetails(
	fields: BillingDetailsElements
): Promise<{ details: CardBillingDetails } | { error: string }> {
	const address = await fields.address.getValue();
	if (!address.complete) return { error: billing_invoice_addressIncomplete() };
	const taxId = await fields.taxId.getValue();
	// The element is optional by default, so an empty field reports itself complete.
	if (taxId.visible && (taxId.empty || !taxId.complete)) return { error: billing_taxIdRequired() };
	return {
		details: {
			name: address.value.name,
			address: {
				line1: address.value.address.line1,
				line2: address.value.address.line2 || null,
				city: address.value.address.city,
				state: address.value.address.state || null,
				postal_code: address.value.address.postal_code,
				country: address.value.address.country
			},
			tax_id: taxId.visible
				? { tax_id_type: taxId.value.externalTaxIdType, value: taxId.value.taxId }
				: null
		}
	};
}
