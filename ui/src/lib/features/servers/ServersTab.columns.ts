import { defineRegistryFields } from '#lib/shared/entity-fields/table.ts';
import type { EntityLookup } from '#lib/shared/entity-fields/index.ts';
import { serverHealths } from '#lib/shared/stores/metadata.ts';
import type { components, operations } from '#lib/api/schema';
import { fieldValueOptions, type FieldValueCount } from '#lib/shared/api/field-values.ts';
import {
	common_airGapped,
	common_nonProduction,
	common_online,
	common_production
} from '#lib/paraglide/messages.js';
import type { ServerSummary } from './queries.ts';

type ServerOrderField = components['schemas']['ServerOrderField'];
type LicenseKeyType = components['schemas']['LicenseKeyType'];
/** The server list endpoint's query params, which the filters are sent and linked as. */
type ServerListParam = keyof NonNullable<operations['list_servers']['parameters']['query']>;

/** What the server columns read from the tab, each as a getter so values stay live. */
export interface ServerColumnsContext {
	lookup: () => EntityLookup;
	keyTypeValues: () => FieldValueCount[] | undefined;
	nonProductionValues: () => FieldValueCount[] | undefined;
	versionValues: () => FieldValueCount[] | undefined;
}

const keyTypeLabel = (type: LicenseKeyType | string) =>
	type === 'Offline' ? common_airGapped() : common_online();

const classLabel = (nonProduction: boolean | null | undefined) =>
	nonProduction == null ? null : nonProduction ? common_nonProduction() : common_production();

/**
 * Columns from the entity field registry; this adds how each one searches, filters and sorts.
 * Every ServerOrderField value must be listed; the server sorts, groups and filters each.
 */
export function serverColumns(ctx: ServerColumnsContext) {
	return defineRegistryFields<ServerSummary, ServerOrderField, ServerListParam>(
		'Server',
		ctx.lookup,
		{
			// Identity field: grouping by it would render a header per server.
			name: {
				searchable: true,
				groupable: false,
				getValue: (server) => server.name ?? server.instance_id ?? '',
				display: { order: 0, primary: true, width: 220 }
			},
			// The status the server derives. The Issues it raises name the same row.
			status: {
				type: 'string',
				filterable: true,
				serverFiltered: true,
				queryParam: 'statuses',
				filterOptions: serverHealths.getItems().map((health) => health.id),
				getFilterValue: (server) => server.health,
				filterLabel: (value) => serverHealths.getName(value),
				getGroupValue: (server) => server.health,
				getValue: (server) => serverHealths.getName(server.health),
				display: {
					order: 1,
					getItems: (server) => {
						const tag = serverHealths.getTag(server.health);
						return [
							{
								id: tag.label,
								label: tag.label,
								color: tag.color,
								title: serverHealths.getDescription(server.health) ?? tag.title,
								icon: serverHealths.getIconComponent(server.health)
							}
						];
					}
				}
			},
			non_production: {
				type: 'string',
				filterable: true,
				serverFiltered: true,
				queryParam: 'non_production',
				filterOptions: fieldValueOptions(ctx.nonProductionValues()),
				filterLabel: (value) => classLabel(value === 'true') ?? value,
				getFilterValue: (server) =>
					server.non_production == null ? null : String(server.non_production),
				getGroupValue: (server) =>
					server.non_production == null ? null : String(server.non_production),
				getValue: (server) => classLabel(server.non_production),
				display: { order: 2 }
			},
			key_type: {
				type: 'string',
				filterable: true,
				serverFiltered: true,
				queryParam: 'key_types',
				filterOptions: fieldValueOptions(ctx.keyTypeValues()),
				filterLabel: keyTypeLabel,
				getFilterValue: (server) => server.key_type,
				getGroupValue: (server) => server.key_type,
				getValue: (server) => keyTypeLabel(server.key_type),
				display: { order: 3 }
			},
			// Sorted in version order on the server, so 0.20.10 follows 0.20.9.
			server_version: {
				filterable: true,
				serverFiltered: true,
				queryParam: 'versions',
				filterOptions: fieldValueOptions(ctx.versionValues()),
				getGroupValue: (server) => server.server_version ?? null,
				getValue: (server) => server.server_version ?? '',
				display: { order: 4 }
			},
			last_seen_at: {
				groupable: false,
				display: { order: 5, recency: true }
			},
			created_at: { type: 'date', display: { hiddenByDefault: true } },
			updated_at: { type: 'date', display: { hiddenByDefault: true } }
		}
	);
}
