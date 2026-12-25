/**
 * The type a person gives a service in an editor, shown before the save the way the server will
 * store it. `backend/src/server/services/impl/detected_type.rs` has the rules.
 */
import type { Service } from '#lib/features/services/types/base.ts';
import type { ServiceToSave } from '#lib/features/hosts/types/base.ts';
import { serviceDefinitions } from '#lib/shared/stores/metadata.ts';
import { isDiscoveryManaged } from '#lib/shared/utils/freshness.ts';

/** `Service::default_name`: a generic container goes by its own name, the rest by their type's. */
function defaultName(service: Service, type: string): string {
	const container = service.virtualization_metadata?.details.container_name;
	return (
		(serviceDefinitions.getMetadata(type).is_generic && container) ||
		serviceDefinitions.getName(type)
	);
}

/**
 * Whether the editor offers another type. A type nobody can add isn't software to correct, and a
 * runtime that scans detect owns what it runs. One a person chose can always be changed back.
 */
export function canChangeType(service: Service): boolean {
	const type = serviceDefinitions.getMetadata(service.service_definition);
	const isDetected = isDiscoveryManaged(service.source) && !service.detected_definition;
	return type.can_be_added !== false && !(isDetected && type.manages_virtualization);
}

/** `Service::record_type_choice`, and the name follows the type unless a person set one. */
export function withType(service: Service, type: string): Service {
	const previous = service.service_definition;
	if (type === previous) return service;
	const detected = service.detected_definition ?? previous;
	return {
		...service,
		service_definition: type,
		detected_definition: isDiscoveryManaged(service.source) && type !== detected ? detected : null,
		name:
			service.name === defaultName(service, previous) ? defaultName(service, type) : service.name
	};
}

/**
 * A service as a save sends it. `openedType` is the type its form opened with, and undefined for a
 * new service. A scan can change the type before the save, so only a type that differs is named.
 */
export function serviceToSubmit(service: Service, openedType: string | undefined): ServiceToSave {
	const { service_definition, ...rest } = service;
	return service_definition === openedType ? rest : { ...rest, service_definition };
}
