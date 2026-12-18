import { Eye, Pencil, Plus, Trash2 } from '@lucide/svelte';
import type { components } from '#lib/api/schema';
import { common_create, common_delete, common_edit, common_view } from '#lib/paraglide/messages.js';
import { permissions, productAreas, resources } from '#lib/shared/stores/metadata.ts';
import type { IconComponent } from '#lib/shared/utils/types.ts';

type Resource = components['schemas']['Resource'];
type DisplayAction = components['schemas']['DisplayAction'];
type UserOrgPermissions = components['schemas']['UserOrgPermissions'];
type DeploymentType = components['schemas']['DeploymentType'];

const ACTION_DISPLAY: Record<DisplayAction, { icon: IconComponent; label: () => string }> = {
	View: { icon: Eye, label: () => common_view() },
	Create: { icon: Plus, label: () => common_create() },
	Edit: { icon: Pencil, label: () => common_edit() },
	Delete: { icon: Trash2, label: () => common_delete() }
};

/** The actions in the fixed order every row shows them. */
export function actionColumns() {
	return (Object.keys(ACTION_DISPLAY) as DisplayAction[]).map((id) => ({
		id,
		icon: ACTION_DISPLAY[id].icon,
		label: ACTION_DISPLAY[id].label()
	}));
}

/** What `role` can do to `resource`. Empty for no access. */
export function roleActions(resource: Resource, role: string): DisplayAction[] {
	return resources.getMetadata(resource).display_actions[role as UserOrgPermissions] ?? [];
}

/**
 * The resources the role comparison lists on `deployment`, ordered by product area: every one that
 * exists there and that some role can act on, so a role sees what it holds nothing on too. A
 * resource no role holds on its own (new sites, shown as Create on Sites) has no row.
 */
export function comparedResources(deployment: DeploymentType): Resource[] {
	const roles = permissions.getItems().map((role) => role.id);
	return productAreas
		.getItems()
		.flatMap((area) => resources.getItems().filter((resource) => resource.category === area.id))
		.filter((resource) => resource.metadata.deployments.includes(deployment))
		.map((resource) => resource.id as Resource)
		.filter((resource) => roles.some((role) => roleActions(resource, role).length > 0));
}
