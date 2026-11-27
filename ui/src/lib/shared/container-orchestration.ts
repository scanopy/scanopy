import type { components } from '#lib/api/schema';
import {
	hosts_deviceFacts_composeProject,
	hosts_deviceFacts_swarmStack
} from '#lib/paraglide/messages.js';

type ContainerOrchestration = components['schemas']['ContainerOrchestration'];

/**
 * The group the container's orchestrator put it in, as a fact: its Compose project or its Swarm
 * stack. A container with neither gets the Compose project row with no value, which every reader
 * already leaves out.
 */
export function orchestrationGroupFact(orchestration: ContainerOrchestration | null | undefined): {
	label: string;
	value: string | null | undefined;
} {
	switch (orchestration?.type) {
		case 'Swarm':
			return { label: hosts_deviceFacts_swarmStack(), value: orchestration.stack };
		case 'Compose':
			return { label: hosts_deviceFacts_composeProject(), value: orchestration.project };
		default:
			return { label: hosts_deviceFacts_composeProject(), value: undefined };
	}
}
