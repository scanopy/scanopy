import { describe, expect, it } from 'vitest';
import { actionColumns, comparedResources, roleActions } from '#lib/features/users/role-access.ts';
import { permissions, productAreas, resources } from '#lib/shared/stores/metadata.ts';

type Resource = Parameters<typeof roleActions>[0];
type DeploymentType = Parameters<typeof comparedResources>[0];

const DEPLOYMENTS: DeploymentType[] = ['cloud', 'commercial', 'community'];

describe('role access', () => {
	it('lists each resource of the deployment that some role can act on, in area order', () => {
		const order = productAreas.getItems().map((area) => area.id);
		const roles = permissions.getItems().map((role) => role.id);
		for (const deployment of DEPLOYMENTS) {
			const rows = comparedResources(deployment);
			expect(new Set(rows).size).toBe(rows.length);
			for (const resource of resources.getItems()) {
				const id = resource.id as Resource;
				const listed =
					resource.metadata.deployments.includes(deployment) &&
					roles.some((role) => roleActions(id, role).length > 0);
				expect(rows.includes(id)).toBe(listed);
			}
			const ranks = rows.map((id) => order.indexOf(resources.getCategory(id) as string));
			expect(ranks).toEqual([...ranks].sort((a, b) => a - b));
		}
	});

	it('names at least one deployment for every resource', () => {
		for (const resource of resources.getItems()) {
			expect(resource.metadata.deployments.length).toBeGreaterThan(0);
		}
	});

	it('shows Create on Sites rather than a row for new sites', () => {
		for (const deployment of DEPLOYMENTS) {
			expect(comparedResources(deployment)).not.toContain('NewSite');
		}
		expect(roleActions('Site', 'Admin')).toContain('Create');
		expect(roleActions('Site', 'Member')).not.toContain('Create');
	});

	it('reads a site-keyed row for Owner from the site role it maps to, which Admin holds too', () => {
		const siteKeyed = resources.getItems().filter((r) => r.metadata.per_site);
		expect(siteKeyed.length).toBeGreaterThan(0);
		for (const resource of siteKeyed) {
			const id = resource.id as Resource;
			expect(roleActions(id, 'Owner')).toEqual(roleActions(id, 'Admin'));
		}
	});

	it('has an icon for every action a role can hold', () => {
		const known = actionColumns().map((action) => action.id);
		for (const role of permissions.getItems()) {
			for (const resource of comparedResources('cloud')) {
				expect(roleActions(resource, role.id).every((action) => known.includes(action))).toBe(true);
			}
		}
	});
});
