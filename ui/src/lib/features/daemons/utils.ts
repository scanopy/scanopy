import { coerce, gt } from 'semver';
import { fieldDefs } from './config';
import type { components } from '#lib/api/schema';
import daemonOsMetadata from '#lib/data/daemon-os.json';
import daemonVersionGates from '#lib/data/daemon-version-gates.json';
import osFamilies from '#lib/data/os-families.json';
import type { Daemon } from './types/base';
import type { FormValue } from '#lib/shared/components/forms/validators.ts';
import { getServerUrl } from '#lib/api/client.ts';
import {
	common_freebsd,
	common_linux,
	common_macos,
	common_windows,
	daemons_minimumOs_linuxAmd64,
	daemons_minimumOs_linuxArm64,
	daemons_minimumOs_macosAppleSilicon,
	daemons_minimumOs_macosIntel,
	daemons_minimumOs_release
} from '#lib/paraglide/messages.js';

/**
 * The daemon to name when asking someone to finish connecting one: the newest that has never
 * connected, on `siteId` when one is given. Every screen that sends a person to fix a daemon
 * instead of creating another asks this, so they all name the same one.
 */
export function awaitingDaemon(daemons: Daemon[], siteId?: string | null): Daemon | null {
	return (
		daemons
			.filter((d) => d.last_seen == null && (!siteId || d.site_id === siteId))
			.sort((a, b) => b.created_at.localeCompare(a.created_at))[0] ?? null
	);
}

/**
 * Whether a daemon is known to predate unified discovery: it has checked in, and the version it
 * reported is below the floor.
 *
 * The server answers `supports_unified_discovery` from the version alone, and a daemon awaiting
 * its first connection has none, so asking that flag directly reads every new daemon as legacy —
 * which is what put a "your discoveries will be consolidated" banner in front of daemons that
 * have never run one. No version yet is not the same as an old version.
 */
export function isPreUnifiedDaemon(daemon: Daemon): boolean {
	return !!daemon.last_seen && daemon.version_status?.supports_unified_discovery === false;
}

/// Derived from the generated schema rather than hand-listed: this was a parallel string union
/// duplicating the backend enum, which is what let the email-install-command call pass a display
/// label where an OS identifier was expected.
export type DaemonOS = components['schemas']['DaemonOs'];

/** Lowercase alphanumerics, every other run of characters collapsed to one `separator`. */
export function slugifySiteName(name: string, separator: '-' | '_' = '-'): string {
	return name
		.toLowerCase()
		.replace(/[^a-z0-9]+/g, separator)
		.replace(new RegExp(`^\\${separator}+|\\${separator}+$`, 'g'), '');
}

export function detectOS(): DaemonOS {
	if (typeof navigator === 'undefined') return 'linux';
	const ua = navigator.userAgent.toLowerCase();
	if (ua.includes('win')) return 'windows';
	if (ua.includes('mac')) return 'macos';
	return 'linux';
}

/**
 * Check if a field value passes all its validators
 */
export function fieldPassesValidation(def: (typeof fieldDefs)[0], value: FormValue): boolean {
	if (!def.validators || def.validators.length === 0) return true;
	for (const validator of def.validators) {
		const error = validator(value);
		if (error) return false;
	}
	return true;
}

/**
 * Build default form values from field definitions
 */
export function buildDefaultValues(
	initialName?: string
): Record<string, string | number | boolean> {
	const defaults: Record<string, string | number | boolean> = {};
	for (const def of fieldDefs) {
		if (def.id === 'name' && initialName) {
			defaults[def.id] = initialName;
		} else {
			defaults[def.id] = def.defaultValue ?? '';
		}
	}
	// What the wizard starts with, not defaults of the daemon's own settings.
	defaults.daemonUrl = 'https://';
	defaults.behindProxy = false;
	return defaults;
}

/**
 * The client-settable advanced daemon settings, keyed by their daemon config-field names. Fed to
 * the install-command builder, which folds them into the emitted command + MSI filename.
 */
export interface AdvancedInstallConfig {
	log_level?: string;
	log_file?: string;
	heartbeat_interval?: number;
	bind_address?: string;
	allow_self_signed_certs?: boolean;
	accept_invalid_scan_certs?: boolean;
	/** The comma-separated list as typed: the daemon splits it. */
	interfaces?: string;
}

/**
 * The interface names in an `interfaces` value, split as the daemon splits it (`split_interfaces`
 * in the daemon's config): on each comma, with `\,` for a comma inside a name.
 */
export function splitInterfaces(value: string): string[] {
	return (value.match(/(?:\\,|[^,])+/g) ?? [])
		.map((name) => name.replaceAll('\\,', ',').trim())
		.filter(Boolean);
}

/**
 * Collect the advanced daemon settings from the wizard form.
 *
 * Only advanced fields (those with a `section`) are included — everything else the server owns
 * and derives from the daemon record. Values equal to their default are skipped, so the command
 * carries only what the user changed and the whole MSI config fits inside a 255-character
 * filename.
 */
export function buildInstallConfig(
	values: Record<string, string | number | boolean>
): AdvancedInstallConfig {
	const config: Record<string, string | number | boolean> = {};

	for (const def of fieldDefs) {
		if (!def.section || def.docsOnly) continue;

		const value = values[def.id];
		if (value === '' || value === null || value === undefined) continue;
		if (value === def.defaultValue) continue;
		if (!fieldPassesValidation(def, value)) continue;

		config[camelToSnake(def.id)] = value;
	}

	return config as AdvancedInstallConfig;
}

function camelToSnake(id: string): string {
	return id.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`);
}

/**
 * Construct full daemon URL from base URL and port.
 */
export function constructDaemonUrl(baseUrl: string, port: number): string {
	try {
		const parsed = new globalThis.URL(baseUrl);
		const protocol = parsed.protocol;
		const hostname = parsed.hostname;
		const pathname = parsed.pathname === '/' ? '' : parsed.pathname;
		return `${protocol}//${hostname}:${port}${pathname}`;
	} catch {
		return `${baseUrl}:${port}`;
	}
}

/** Whether an address, complete or still being typed, is plain HTTP. */
export function isHttpUrl(url: string): boolean {
	return url.trim().toLowerCase().startsWith('http://');
}

/** The port a ServerPoll daemon listens on unless the user sets another. */
export const DEFAULT_DAEMON_PORT = 60073;

/**
 * Where the server connects and where the daemon listens. The two differ only behind a reverse
 * proxy, whose address is used as entered. Over plain HTTP the proxy has no certificate to check,
 * so it isn't recorded.
 */
export function daemonAddress(
	baseUrl: string,
	port: number,
	behindProxy: boolean
): { url: string; listen_port: number | null } {
	return behindProxy && !isHttpUrl(baseUrl)
		? { url: baseUrl.replace(/\/+$/, ''), listen_port: port }
		: { url: constructDaemonUrl(baseUrl, port), listen_port: null };
}

export function isHttpsUrl(url: string): boolean {
	try {
		return new globalThis.URL(url).protocol === 'https:';
	} catch {
		return false;
	}
}

const WINDOWS_MSI_GITHUB_URL =
	'https://github.com/scanopy/scanopy/releases/latest/download/scanopy-daemon-windows-amd64.msi';

/**
 * Download the Windows daemon MSI, saved under the given (per-daemon) filename.
 *
 * GitHub's release-asset URL redirects to a signed Azure Blob URL that bakes in its own fixed
 * `Content-Disposition`, which browsers always honor over an `<a download>` attribute — so a
 * direct link can never rename the file. Instead this fetches the MSI through our own origin
 * (which proxies it from GitHub) and saves it as a blob under the caller's filename.
 *
 * `bundlePath`, set for a daemon host with no internet access, is the MSI's path in the server's
 * daemon bundle, and the download comes from there.
 *
 * Fails open: if the download fails, falls back to opening the direct link (GitHub's, or the
 * bundle's), where the browser saves it under the fixed name. Returns `true` when the file was
 * saved under `filename` (no rename needed), `false` when it fell back to the direct link (caller
 * should show a rename hint).
 */
export async function downloadDaemonMsi(
	filename: string,
	bundlePath: string | null
): Promise<boolean> {
	const url = new globalThis.URL(bundlePath ?? '/api/install/windows-msi', getServerUrl());
	try {
		const response = await fetch(url.toString());
		if (!response.ok) throw new Error(response.statusText);

		const blob = await response.blob();
		const blobUrl = globalThis.URL.createObjectURL(blob);
		const link = document.createElement('a');
		link.href = blobUrl;
		link.download = filename;
		document.body.appendChild(link);
		link.click();
		document.body.removeChild(link);
		globalThis.URL.revokeObjectURL(blobUrl);
		return true;
	} catch {
		window.open(bundlePath ? url.toString() : WINDOWS_MSI_GITHUB_URL, '_blank');
		return false;
	}
}

type OsFamily = components['schemas']['OsFamily'];

function isOsFamily(value: string): value is OsFamily {
	return osFamilies.some((family) => family.id === value);
}

/**
 * The credential-path OS family for a daemon OS, from the backend's `From<DaemonOs> for OsFamily`
 * (`daemon-os.json`): Windows paths for a Windows daemon, Unix paths for every other.
 */
export function osFamilyOf(os: DaemonOS): OsFamily {
	const family = daemonOsMetadata.find((entry) => entry.id === os)?.metadata.os_family;
	return family && isOsFamily(family) ? family : 'Unix';
}

/** A daemon OS's display name ("macOS", "FreeBSD"), the one label every surface uses. */
export function osLabel(os: DaemonOS): string {
	switch (os) {
		case 'linux':
			return common_linux();
		case 'macos':
			return common_macos();
		case 'windows':
			return common_windows();
		case 'freebsd':
			return common_freebsd();
	}
}

type InstallTarget = components['schemas']['InstallTarget'];
export type MinimumOsVersion = components['schemas']['MinimumOsVersion'];

/** The floors `DaemonOs::minimum_version` states for `os` and `target` in `daemon-os.json`. */
export function minimumOsVersions(os: DaemonOS, target: InstallTarget): MinimumOsVersion[] {
	const metadata = daemonOsMetadata.find((entry) => entry.id === os)?.metadata as
		{ minimum_versions?: MinimumOsVersion[] } | undefined;
	return (metadata?.minimum_versions ?? []).filter((floor) => floor.target === target);
}

/**
 * The oldest release of `os` a `target` install runs on, one line per architecture (one per
 * edition on Windows), short enough for the OS button. Empty when no build is published.
 */
export function minimumOsLines(os: DaemonOS, target: InstallTarget): string[] {
	return minimumOsVersions(os, target).flatMap((floor) => {
		const version = floor.short;
		switch (os) {
			case 'linux':
				return floor.arch === 'amd64'
					? [daemons_minimumOs_linuxAmd64({ version })]
					: [daemons_minimumOs_linuxArm64({ version })];
			case 'macos':
				return floor.arch === 'amd64'
					? [daemons_minimumOs_macosIntel({ version })]
					: [daemons_minimumOs_macosAppleSilicon({ version })];
			case 'windows':
				return [floor.windows_client, floor.windows_server]
					.filter((release) => release != null)
					.map((release) => daemons_minimumOs_release({ release }));
			case 'freebsd':
				return [daemons_minimumOs_release({ release: version })];
		}
	});
}

/** Every OS a daemon can report. Fixture ids are `DaemonOs` names, emitted from that enum, so
 *  each is a valid `DaemonOS` by construction. */
export const daemonOsIds: DaemonOS[] = daemonOsMetadata.map((entry) => entry.id as DaemonOS);

/**
 * Whether a daemon at `daemonVersion` is at or below the release `lastWithout`, the last one
 * without some capability (the server's `last_without_*` gates).
 *
 * `coerce` tolerates partial/odd version strings; a missing daemon version or a missing gate means
 * there is nothing to gate on (returns false).
 */
export function daemonVersionAtOrBelow(
	lastWithout: string | undefined | null,
	daemonVersion: string | undefined | null
): boolean {
	if (!lastWithout || !daemonVersion) return false;
	const dv = coerce(daemonVersion);
	return dv ? !gt(dv, lastWithout) : false;
}

/**
 * The command that prints one run's log lines on its daemon's host, from the daemon OS's
 * `log_command` in `daemon-os.json` with the run's session id swapped in.
 */
export function runLogCommand(os: DaemonOS, sessionId: string): string | null {
	const metadata = daemonOsMetadata.find((entry) => entry.id === os)?.metadata;
	if (!metadata) return null;
	return metadata.log_command.replaceAll(metadata.log_command_session_placeholder, sessionId);
}

/**
 * The command that prints one run's log lines, when the daemon tagged its lines with the session
 * (newer than `last_without_session_log_lines`) and has said which OS it runs on. `null`
 * otherwise, since the command would print nothing.
 */
export function sessionLogCommand(
	os: DaemonOS | null | undefined,
	sessionId: string,
	daemonVersion: string | null | undefined
): string | null {
	if (!os || !daemonVersion) return null;
	if (daemonVersionAtOrBelow(daemonVersionGates.last_without_session_log_lines, daemonVersion)) {
		return null;
	}
	return runLogCommand(os, sessionId);
}

/**
 * Where a daemon writes its log: `logFilePath` when one is set (a directory gets the daemon's
 * file name), else the OS's default directory.
 */
export function daemonLogPath(os: DaemonOS, daemonName: string, logFilePath = ''): string {
	const name = daemonName || 'scanopy-daemon';
	if (logFilePath && logFilePath !== 'none') {
		const endsWithSeparator = logFilePath.endsWith('/') || logFilePath.endsWith('\\');
		if (endsWithSeparator || !logFilePath.includes('.')) {
			return `${logFilePath}${endsWithSeparator ? '' : '/'}${name}.log`;
		}
		return logFilePath;
	}
	switch (os) {
		case 'macos':
			return `~/Library/Logs/scanopy/${name}.log`;
		case 'windows':
			return `%ProgramData%\\scanopy\\${name}.log`;
		default:
			return `/var/log/scanopy/${name}.log`;
	}
}

/** The command that prints the end of a daemon's log on its host. */
export function daemonLogCommand(
	os: DaemonOS,
	opts: { daemonName: string; logFilePath?: string; docker?: boolean }
): string {
	if (opts.docker) return `docker logs ${opts.daemonName || 'scanopy-daemon'} --tail 50`;
	const path = daemonLogPath(os, opts.daemonName, opts.logFilePath);
	// PowerShell expands `$env:ProgramData`, not cmd's `%ProgramData%` that the shown path uses.
	return os === 'windows'
		? `Get-Content "${path.replace('%ProgramData%', '$env:ProgramData')}" -Tail 50`
		: `tail -50 ${path}`;
}

/** What the bug report's log command prints once it has run. */
export interface LogCopyMessages {
	/** Printed when the log reached the clipboard. */
	copied: string;
	/** Printed when the host has no clipboard, naming the file the log is saved in. */
	saved: (path: string) => string;
}

/**
 * Wraps a command that prints a log so it saves the output to a file in the user's home, copies
 * it to the clipboard, and prints `messages.copied`. A host with no clipboard (a server with no
 * desktop, or a remote session) keeps the file and prints `messages.saved` with its path.
 */
export function copyLogCommand(os: DaemonOS, command: string, messages: LogCopyMessages): string {
	if (os === 'windows') {
		const file = '$HOME\\scanopy-bug-report.log';
		const quote = (text: string) => `'${text.replaceAll("'", "''")}'`;
		return (
			`${command} | Out-File -Encoding utf8 "${file}"; ` +
			`try { Get-Content "${file}" -Raw | Set-Clipboard -ErrorAction Stop; Write-Host ${quote(messages.copied)} } ` +
			`catch { Write-Host ${quote(messages.saved(file))} }`
		);
	}
	const file = '~/scanopy-bug-report.log';
	const quote = (text: string) => `'${text.replaceAll("'", "'\\''")}'`;
	const target = file.replace('~', '"$HOME"');
	return (
		`${command} > ${target}; ` +
		`if { pbcopy < ${target} || wl-copy < ${target} || xclip -selection clipboard < ${target}; } 2>/dev/null; ` +
		`then echo ${quote(messages.copied)}; else echo ${quote(messages.saved(file))}; fi`
	);
}

/**
 * The command a bug report's log comes from: the run's own lines when the daemon can print them
 * ({@link sessionLogCommand}), else the end of the daemon's log, wrapped by {@link copyLogCommand}
 * so it lands on the clipboard. A daemon that hasn't said its OS is taken to run Linux, as the
 * troubleshooting checklist does.
 */
export function bugReportLogCommand(
	daemon: { os?: DaemonOS | null; name: string } | null | undefined,
	run: { session_id: string; daemon_version?: string | null } | null | undefined,
	messages: LogCopyMessages
): { command: string; runScoped: boolean } {
	const os = daemon?.os ?? 'linux';
	const scoped = run ? sessionLogCommand(daemon?.os, run.session_id, run.daemon_version) : null;
	const print = scoped ?? daemonLogCommand(os, { daemonName: daemon?.name ?? '' });
	return { command: copyLogCommand(os, print, messages), runScoped: scoped != null };
}
