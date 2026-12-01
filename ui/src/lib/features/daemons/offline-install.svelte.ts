import { isCloud, useConfigQuery } from '#lib/shared/stores/config-query.ts';
import { offlineCommandsReady } from './components/OfflineInstallChoice.svelte';
import { useDaemonBundleQuery } from './queries';

/**
 * Whether a daemon's install or upgrade commands download from the server's daemon bundle,
 * for a host with no internet access. Never on Scanopy Cloud. Defaults on for an air-gapped
 * (Offline key) server, until the user picks.
 */
export function useOfflineInstall() {
	const configQuery = useConfigQuery();
	const isCloudDeployment = $derived(configQuery.data ? isCloud(configQuery.data) : false);
	const bundleQuery = useDaemonBundleQuery({
		enabled: () => !!configQuery.data && !isCloudDeployment
	});
	let choice = $state<boolean | null>(null);

	const bundle = $derived(isCloudDeployment ? null : bundleQuery.data);
	const publicUrl = $derived(configQuery.data?.public_url ?? '');
	const publicUrlConfigured = $derived(configQuery.data?.public_url_configured ?? false);
	const offline = $derived(
		!isCloudDeployment && (choice ?? configQuery.data?.license_key_type === 'Offline')
	);
	const ready = $derived(offline && offlineCommandsReady(bundle, publicUrlConfigured));

	return {
		/** The server's bundle. `null` on Cloud, `undefined` while it loads. */
		get bundle() {
			return bundle;
		},
		get publicUrl() {
			return publicUrl;
		},
		get publicUrlConfigured() {
			return publicUrlConfigured;
		},
		/** The host has no internet access. */
		get offline() {
			return offline;
		},
		/** Offline commands can be built: ask the server for them. */
		get ready() {
			return ready;
		},
		/** Offline, with no bundle or address: show how to add one, and no commands. */
		get blocked() {
			return offline && !ready;
		},
		setOffline(value: boolean) {
			choice = value;
		}
	};
}
