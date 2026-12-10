/**
 * What a new range runs into among the subnets Scanopy already holds, for the create flow's first
 * step: a subnet it duplicates, the assumed ranges it absorbs, the subnets it contains, and the
 * subnets that contain it.
 *
 * The rules are the server's (`SubnetService::check_cidr_change` and `absorb_assumed_ranges`), read
 * from the subnets list the page already has so the flow can say what will happen before anything
 * is sent. The server still decides.
 */
import { cidrContains } from '#lib/shared/utils/cidr.ts';
import { isProvisionalCidr } from '#lib/shared/utils/cidr-source.ts';
import { isContainerSubnet } from './queries';
import type { SubnetResponse } from './types/base';
import type { Daemon } from '#lib/features/daemons/types/base.ts';
import type { Discovery } from '#lib/features/discovery/types/base.ts';
import { scansTargeting } from '#lib/features/discovery/utils/targets.ts';

export interface NewCidrChecks {
	/** A subnet on this site with the same range. The flow edits it instead of creating another. */
	sameHere: SubnetResponse | null;
	/** Subnets on other sites with the same range. Allowed, but worth knowing. */
	sameElsewhere: SubnetResponse[];
	/** Assumed ranges on this site inside the new one, which creating it merges in. */
	assumedInside: SubnetResponse[];
	/** Settled subnets on this site inside the new one, which it will hold as nested ranges. */
	inside: SubnetResponse[];
	/** Settled subnets on this site that hold the new range, smallest first. The first is its
	 *  parent. */
	within: SubnetResponse[];
}

/** Whether a subnet takes part: the seeded organizational rows and container bridges never do. */
function comparable(subnet: SubnetResponse): boolean {
	return !isContainerSubnet(subnet) && subnet.virtualization_service_id == null;
}

export function checkNewCidr(
	cidr: string,
	siteId: string,
	subnets: SubnetResponse[]
): NewCidrChecks {
	const candidates = subnets.filter(comparable);
	const same = candidates.filter((s) => s.cidr === cidr);
	const onSite = candidates.filter((s) => s.site_id === siteId && s.cidr !== cidr);
	const nested = onSite.filter((s) => cidrContains(cidr, s.cidr));
	return {
		sameHere: same.find((s) => s.site_id === siteId && !isProvisionalCidr(s)) ?? null,
		sameElsewhere: same.filter((s) => s.site_id !== siteId),
		assumedInside: [
			...same.filter((s) => s.site_id === siteId && isProvisionalCidr(s)),
			...nested.filter(isProvisionalCidr)
		],
		inside: nested.filter((s) => !isProvisionalCidr(s)),
		within: onSite
			.filter((s) => cidrContains(s.cidr, cidr) && !isProvisionalCidr(s))
			.sort((a, b) => (cidrContains(a.cidr, b.cidr) ? 1 : cidrContains(b.cidr, a.cidr) ? -1 : 0))
	};
}

/**
 * How the scans already reach the settled subnet a new range sits inside, which decides what the
 * create flow asks about scanning the new range. A routed target inside a daemon's interfaced
 * subnet replaces that subnet in the scan (`resolve_scan_targets` on the server).
 */
export type ParentReach =
	/** A daemon has an interface with the parent. `scans` are that daemon's scans. */
	| { type: 'Interfaced'; parent: SubnetResponse; daemon: Daemon; scans: Discovery[] }
	/** Scans sweep the parent as a routed target. `scans` are those scans. */
	| { type: 'Swept'; parent: SubnetResponse; scans: Discovery[] }
	/** No parent, or no scan sweeps it. */
	| { type: 'Unswept'; parent: SubnetResponse | null };

/** How `parent` is reached, among the site's `daemons` and live Unified `scans`. */
export function parentReach(
	parent: SubnetResponse | null,
	daemons: Daemon[],
	scans: Discovery[]
): ParentReach {
	if (!parent) return { type: 'Unswept', parent };
	const lock = parent.cidr_lock;
	const daemon =
		lock?.type === 'DaemonInterface' ? daemons.find((d) => d.id === lock.daemon_id) : undefined;
	if (daemon) {
		return {
			type: 'Interfaced',
			parent,
			daemon,
			scans: scans.filter((d) => d.daemon_id === daemon.id)
		};
	}
	const sweeping = scansTargeting(parent.id, scans);
	return sweeping.length > 0
		? { type: 'Swept', parent, scans: sweeping }
		: { type: 'Unswept', parent };
}
