import { isCloud, useConfigQuery } from '#lib/shared/stores/config-query.ts';
import { offlineCommandsReady } from './components/OfflineInstallChoice.svelte';
import { useDaemonBundleQuery } from './queries';

/**
 * Whether a daemon's install or upgrade commands download from the server's daemon bundle,
 * for an air-gapped host. Never on Scanopy Cloud. Starts on Online for every server, so picking
 * Air-gapped passes its option's popover and the guide it links.
 */
export function useOfflineInstall() {
	const configQuery = useConfigQuery();
	const isCloudDeployment = $derived(configQuery.data ? isCloud(configQuery.data) : false);
	const bundleQuery = useDaemonBundleQuery({
		enabled: () => !!configQuery.data && !isCloudDeployment
	});
	let choice = $state(false);
	let copiedFolderChoice = $state(false);

	const bundle = $derived(isCloudDeployment ? null : bundleQuery.data);
	const publicUrl = $derived(configQuery.data?.public_url ?? '');
	const publicUrlConfigured = $derived(configQuery.data?.public_url_configured ?? false);
	const offline = $derived(!isCloudDeployment && choice);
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
		/** The host makes no outbound connections and installs from a copied folder. The caller
		 * offers it only for Server Poll. */
		get copiedFolder() {
			return copiedFolderChoice;
		},
		/** Offline, with no bundle or address: show how to add one, and no commands. */
		get blocked() {
			return offline && !ready;
		},
		setOffline(value: boolean) {
			choice = value;
		},
		setCopiedFolder(value: boolean) {
			copiedFolderChoice = value;
		}
	};
}
