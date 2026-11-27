import type { components } from '#lib/api/schema';
import {
	hosts_deviceFacts_composeProject,
	hosts_deviceFacts_deployedWith,
	hosts_deviceFacts_swarmService,
	hosts_deviceFacts_swarmStack
} from '#lib/paraglide/messages.js';

type ContainerOrchestration = components['schemas']['ContainerOrchestration'];

type Fact = { label: string; value: string | null | undefined };

/**
 * How the container was deployed, as facts: what deployed it (Compose or Swarm), then
 * the Compose project, or the Swarm stack and service. A Swarm task created outside a stack has no
 * stack, so its service is what names its group. A container with no orchestrator gets no facts.
 */
export function orchestrationFacts(
	orchestration: ContainerOrchestration | null | undefined
): Fact[] {
	switch (orchestration?.type) {
		case 'Swarm':
			return [
				{ label: hosts_deviceFacts_deployedWith(), value: orchestration.type },
				{ label: hosts_deviceFacts_swarmStack(), value: orchestration.stack },
				{ label: hosts_deviceFacts_swarmService(), value: orchestration.service }
			];
		case 'Compose':
			return [
				{ label: hosts_deviceFacts_deployedWith(), value: orchestration.type },
				{ label: hosts_deviceFacts_composeProject(), value: orchestration.project }
			];
		default:
			return [];
	}
}
