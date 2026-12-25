import type { components } from '#lib/api/schema';
import { metaCheckText } from '#lib/i18n/metadata.ts';
import { troubleshootingChecks } from '#lib/shared/stores/metadata.ts';

export type TroubleshootingCheck = components['schemas']['TroubleshootingCheck'];
export type CheckHost = components['schemas']['CheckHost'];
export type CheckError = components['schemas']['CheckError'];
/** What the checks' `{slots}` are filled with. A step with a slot missing here is left out. */
export type CheckSlots = Partial<Record<components['schemas']['CheckSlot'], string>>;

/** The checks for a daemon or a server, in the order the checklists show them. */
export const checksFor = (
	target: components['schemas']['InstallTarget'],
	daemonMode: components['schemas']['DaemonMode'] | null = null
): TroubleshootingCheck[] =>
	troubleshootingChecks
		.getItems()
		.filter(({ metadata }) => metadata.target === target)
		.filter(({ metadata }) => !metadata.daemon_mode || metadata.daemon_mode === daemonMode)
		.map(({ id }) => id as TroubleshootingCheck);

const SLOT = /\{([a-z_]+)\}/g;

/** `text` with its slots filled, or null when one has no value. */
function fill(text: string, slots: CheckSlots): string | null {
	const names = [...text.matchAll(SLOT)].map(([, name]) => name as keyof CheckSlots);
	if (names.some((name) => !slots[name])) return null;
	return text.replace(SLOT, (_, name: keyof CheckSlots) => slots[name] ?? '');
}

/** The steps of `check` that apply on `host`, translated and filled. */
export function checkSteps(check: TroubleshootingCheck, host: CheckHost, slots: CheckSlots = {}) {
	return troubleshootingChecks.getMetadata(check).steps.flatMap((step) => {
		if (!step.on.includes(host)) return [];
		const text = step.text == null ? '' : fill(step.text, slots);
		const command = step.command == null ? '' : fill(step.command, slots);
		if (text === null || command === null) return [];
		return [
			{
				type: step.type,
				text: text && metaCheckText(check, `step_${step.type}`, slots, step.text ?? ''),
				command
			}
		];
	});
}
