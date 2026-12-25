import { describe, expect, it } from 'vitest';
import type { Service } from '#lib/features/services/types/base.ts';
import {
	canChangeType,
	serviceToSubmit,
	withType
} from '#lib/features/hosts/components/HostEditModal/Services/service-type.ts';

function service(type: string, extra: Partial<Service> = {}): Service {
	return {
		id: 'a',
		name: type,
		service_definition: type,
		detected_definition: null,
		source: { type: 'Discovery' },
		bindings: [],
		...extra
	} as unknown as Service;
}

const inContainer = (name: string) =>
	({
		virtualization_metadata: { type: 'Docker', details: { container_name: name } }
	}) as unknown as Partial<Service>;

describe('the type a person gives a service', () => {
	it('keeps what scans detect until the person goes back to it', () => {
		const corrected = withType(withType(service('Zabbix'), 'Grafana'), 'AudioBookShelf');
		expect(corrected.service_definition).toBe('AudioBookShelf');
		expect(corrected.detected_definition).toBe('Zabbix');

		expect(withType(corrected, 'Zabbix')).toEqual(service('Zabbix'));
	});

	it('leaves a way back from a runtime, which scans may not retype', () => {
		expect(canChangeType(service('Docker'))).toBe(false);
		expect(canChangeType(withType(service('Zabbix'), 'Docker'))).toBe(true);

		const added = service('Zabbix', { source: { type: 'Manual' } });
		expect(canChangeType(withType(added, 'Docker'))).toBe(true);
	});

	it('records no detected type for a service no scan found', () => {
		for (const type of ['Manual', 'System', 'Unknown'] as const) {
			const added = service('Zabbix', { source: { type } });
			expect(withType(added, 'Grafana').detected_definition).toBeNull();
		}
	});

	it('renames a service only while its name is its default', () => {
		expect(withType(service('Zabbix'), 'Grafana').name).toBe('Grafana');
		expect(withType(service('Zabbix', { name: 'Monitoring' }), 'Grafana').name).toBe('Monitoring');

		const unidentified = service('Docker Container', { name: 'web', ...inContainer('web') });
		const corrected = withType(unidentified, 'Grafana');
		expect(corrected.name).toBe('Grafana');
		expect(withType(corrected, 'Docker Container').name).toBe('web');
	});

	it('is sent only where it changed, or the service is new', () => {
		const renamed = service('Zabbix', { name: 'Renamed' });
		expect(serviceToSubmit(renamed, 'Zabbix')).not.toHaveProperty('service_definition');
		expect(serviceToSubmit(renamed, 'Zabbix').name).toBe('Renamed');
		expect(serviceToSubmit(service('Grafana'), 'Zabbix').service_definition).toBe('Grafana');
		expect(serviceToSubmit(service('Zabbix'), undefined).service_definition).toBe('Zabbix');
	});
});
