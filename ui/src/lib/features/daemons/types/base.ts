import type { components } from '#lib/api/schema';
import { shellOf, type CliSource } from '#lib/shared/components/setup/setup-method.ts';

// Re-export generated types
// DaemonResponse includes computed version_status from the API
export type Daemon = components['schemas']['DaemonResponse'];
export type DaemonBase = components['schemas']['DaemonBase'];
export type DaemonMode = components['schemas']['DaemonMode'];

// Version-related types
export type DaemonVersionStatus = components['schemas']['DaemonVersionStatus'];
export type VersionHealthStatus = components['schemas']['VersionHealthStatus'];
export type DeprecationWarning = components['schemas']['DeprecationWarning'];
export type DeprecationSeverity = components['schemas']['DeprecationSeverity'];

// Provisioning types (for ServerPoll mode)
export type ProvisionDaemonRequest = components['schemas']['ProvisionDaemonRequest'];
export type ProvisionDaemonResponse = components['schemas']['ProvisionDaemonResponse'];

// Install-command builder types
export type InstallArtifacts = components['schemas']['InstallArtifacts'];
export type InstallCommandType = components['schemas']['InstallCommandType'];

// Upgrade-command builder types
export type UpgradeArtifacts = components['schemas']['UpgradeArtifacts'];
export type UpgradeStep = components['schemas']['UpgradeStep'];

/** The OS install methods whose content is a ready-to-paste command string. */
export type OsInstallMethod = 'linux' | 'macos' | 'windows' | 'freebsd';

/** The binary install command for an OS. */
export function osInstallCommand(artifacts: InstallArtifacts, os: OsInstallMethod): string {
	return artifacts[os];
}

/**
 * Stand-in the server emits for the daemon api key (it never mints, so it doesn't know the
 * plaintext). The frontend substitutes the key it holds from the provision response. Must match
 * `API_KEY_PLACEHOLDER` in backend/src/server/daemons/impl/install_artifacts.rs.
 */
export const API_KEY_PLACEHOLDER = '<API_KEY>';

export interface InstallStepCommand {
	command: string;
	cli: CliSource;
	/** The command also comes with the CLI from the other source. */
	canSwitch: boolean;
}

/**
 * The install command the create wizard shows for an OS and Linux install method, or null until
 * it can show the real one. Only the server's command is ever shown: before the install-command
 * response and the minted key both exist there is nothing to display, never a stand-in built
 * from form values.
 */
export function installStepCommand(
	artifacts: InstallArtifacts | null | undefined,
	apiKey: string | null,
	os: OsInstallMethod,
	linuxMethod: 'binary' | 'docker',
	picked: CliSource
): InstallStepCommand | null {
	if (!artifacts || !apiKey) return null;
	const filled = fillInstallArtifactsKey(artifacts, apiKey);
	const isDocker = os === 'linux' && linuxMethod === 'docker';
	const canSwitch = filled.npm != null && !isDocker;
	const cli = canSwitch ? picked : 'script';
	const script = isDocker ? filled.docker.command : osInstallCommand(filled, os);
	const command = cli === 'npm' ? filled.npm?.[shellOf(os)] : script;
	return command ? { command, cli, canSwitch } : null;
}

/** Fill the api-key placeholder in every install method that carries a command. */
export function fillInstallArtifactsKey(
	artifacts: InstallArtifacts,
	apiKey: string
): InstallArtifacts {
	const sub = (s: string) => s.replaceAll(API_KEY_PLACEHOLDER, apiKey);
	return {
		...artifacts,
		linux: sub(artifacts.linux),
		macos: sub(artifacts.macos),
		windows: sub(artifacts.windows),
		freebsd: sub(artifacts.freebsd),
		docker: {
			...artifacts.docker,
			compose: artifacts.docker.compose ? sub(artifacts.docker.compose) : artifacts.docker.compose,
			command: artifacts.docker.command ? sub(artifacts.docker.command) : artifacts.docker.command
		},
		copied_folder: artifacts.copied_folder && {
			...artifacts.copied_folder,
			unix: sub(artifacts.copied_folder.unix),
			windows: sub(artifacts.copied_folder.windows)
		},
		npm: artifacts.npm && {
			unix: sub(artifacts.npm.unix),
			windows: sub(artifacts.npm.windows)
		}
	};
}
