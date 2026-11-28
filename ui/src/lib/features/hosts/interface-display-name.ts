import { hosts_unnamedInterface } from '#lib/paraglide/messages.js';
import type { Interface } from './types/base';
import { entityDisplayText } from '#lib/shared/entity-fields/index.ts';

/**
 * What to call an interface. The only function on the frontend that answers that question.
 *
 * `display_name` is `Interface::display_name` resolved on the server — `if_alias`, else
 * `if_descr`, else the MAC it was identified by (a PROFINET DCP identify has neither name field,
 * only a MAC), else the literal "Interface". Reading it here rather than walking those rungs in
 * TypeScript is the whole point: the ladder is backend logic, and a second copy of it would be
 * free to disagree with the first — which is exactly how this interface used to render as the
 * literal string "Interface null" (`if_descr || \`Interface ${if_index}\`` interpolating two
 * absent fields, one of three separate reimplementations that all disagreed with each other and
 * with the backend).
 *
 * Set on every interface the server reads from storage, nested under a host or from `/interfaces`.
 * An interface built or edited on the client has no server name yet. It is named by Interface's
 * published `display_fields`, the server's own order, so it reads the way it will once saved.
 */
export function interfaceDisplayName(iface: Partial<Interface>): string {
	return (
		iface.display_name?.trim() ||
		entityDisplayText('Interface', iface).trim() ||
		hosts_unnamedInterface()
	);
}
