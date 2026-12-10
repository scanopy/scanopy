/**
 * A scan's routed targets. A scan sweeps its daemon's interfaced subnets; `subnet_ids` on a scan
 * configuration lists only the routed subnets swept on top of them. A routed target inside an
 * interfaced subnet replaces that subnet for the scan (see `replacedDaemonNetworks`).
 */
import { cidrContains } from '#lib/shared/utils/cidr.ts';
import type { Discovery } from '../types/base';

/**
 * For each daemon network that holds a routed target of the same IP family, the targets inside
 * it. The scan sweeps those targets instead of the network. Networks that hold none are absent.
 */
export function replacedDaemonNetworks<T extends { id: string; cidr: string }>(
	daemonNetworks: T[],
	routed: T[]
): Map<string, T[]> {
	const replaced = new Map<string, T[]>();
	for (const network of daemonNetworks) {
		const inside = routed.filter((target) => cidrContains(network.cidr, target.cidr));
		if (inside.length > 0) replaced.set(network.id, inside);
	}
	return replaced;
}

/** The live Unified scan configurations, on `siteId` when given. */
export function liveUnifiedScans(discoveries: Discovery[], siteId?: string): Discovery[] {
	return discoveries.filter(
		(d) =>
			d.run_type.type !== 'Historical' &&
			d.discovery_type.type === 'Unified' &&
			(siteId === undefined || d.site_id === siteId)
	);
}

/** The live Unified scans that sweep `subnetId` as a routed subnet. */
export function scansTargeting(subnetId: string, discoveries: Discovery[]): Discovery[] {
	return liveUnifiedScans(discoveries).filter(
		(d) => d.discovery_type.type === 'Unified' && !!d.discovery_type.subnet_ids?.includes(subnetId)
	);
}

/** `discovery` with `newId` in place of `oldId` among its routed subnets, the others kept in order.
 *  Adds `newId` at the end when `oldId` isn't a target, and never lists it twice. */
export function withTargetReplaced(discovery: Discovery, oldId: string, newId: string): Discovery {
	const discoveryType = discovery.discovery_type;
	if (discoveryType.type !== 'Unified' && discoveryType.type !== 'Network') return discovery;
	const current = discoveryType.subnet_ids ?? [];
	const kept = current.filter((id) => id !== newId);
	const subnetIds = kept.includes(oldId)
		? kept.map((id) => (id === oldId ? newId : id))
		: [...kept, newId];
	return { ...discovery, discovery_type: { ...discoveryType, subnet_ids: subnetIds } };
}

/** `discovery` with `subnetId` added to its routed subnets. */
export function withRoutedTarget(discovery: Discovery, subnetId: string): Discovery {
	const discoveryType = discovery.discovery_type;
	if (discoveryType.type !== 'Unified' && discoveryType.type !== 'Network') return discovery;
	const current = discoveryType.subnet_ids ?? [];
	if (current.includes(subnetId)) return discovery;
	return {
		...discovery,
		discovery_type: { ...discoveryType, subnet_ids: [...current, subnetId] }
	};
}
