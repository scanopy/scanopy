import { describe, expect, it } from 'vitest';
import { orchestrationFacts } from '#lib/shared/container-orchestration.ts';

/** The facts a reader shows: every one with a value. */
const shown = (facts: ReturnType<typeof orchestrationFacts>) => facts.filter((f) => f.value);

describe('orchestrationFacts', () => {
	it('names the orchestrator of a Swarm task created outside a stack, and its service', () => {
		const facts = shown(
			orchestrationFacts({ type: 'Swarm', service: 'web', slot: { type: 'Replica', value: 1 } })
		);
		expect(facts.map((f) => f.value)).toEqual(['Swarm', 'web']);
	});

	it('tells a Compose container from a Swarm task with the same group name', () => {
		const compose = shown(orchestrationFacts({ type: 'Compose', project: 'media' }));
		const swarm = shown(
			orchestrationFacts({
				type: 'Swarm',
				stack: 'media',
				service: 'media_web',
				slot: { type: 'Replica', value: 1 }
			})
		);
		expect(compose[0].value).toBe('Compose');
		expect(swarm[0].value).toBe('Swarm');
		expect(compose.map((f) => f.label)).not.toEqual(swarm.map((f) => f.label));
	});

	it('gives a standalone container no orchestration facts', () => {
		expect(orchestrationFacts(null)).toEqual([]);
	});
});
